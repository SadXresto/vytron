//! Hardware detection for Linux.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use vytron_common::model::*;
use vytron_common::time;
use vytron_common::{Result, VytronError};

/// Read a small sysfs/procfs file, returning `None` when absent or unreadable.
fn read_text(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_u64(path: impl AsRef<Path>) -> Option<u64> {
    read_text(path)?.parse().ok()
}

fn parse_kb(value: &str) -> Option<u64> {
    // meminfo values look like `7964072 kB`.
    let mut parts = value.split_whitespace();
    let number: u64 = parts.next()?.parse().ok()?;
    match parts.next() {
        Some("kB") => Some(number * 1024),
        Some(_) => None,
        None => Some(number),
    }
}

/// Parse a sysfs cache size such as `32K`, `512K`, `8192K`.
fn parse_cache_kb(value: &str) -> Option<u64> {
    let value = value.trim();
    let (digits, suffix) = value.split_at(
        value.len().min(
            value
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(value.len()),
        ),
    );
    let number: u64 = digits.parse().ok()?;
    match suffix {
        "K" | "kB" | "KB" => Some(number),
        "M" | "MB" => Some(number * 1024),
        "" => Some(number / 1024),
        _ => None,
    }
}

/// Detect the machine. Individual failures become `warnings`; only a total
/// inability to read kernel interfaces yields `Err`.
pub fn detect() -> Result<HardwareSnapshot> {
    if !Path::new("/proc").is_dir() {
        return Err(VytronError::Unsupported(
            "This system does not expose /proc, so VYTRON cannot read hardware data.".to_string(),
        ));
    }

    let mut warnings = Vec::new();
    let cpu = cpu_info(&mut warnings);
    let memory = memory_info(&mut warnings);
    if memory.total_bytes == 0 {
        return Err(VytronError::Parse(
            "Could not read installed memory from /proc/meminfo.".to_string(),
        ));
    }
    let os = os_info();
    let disks = disk_info(&mut warnings);
    let gpus = gpu_info();
    let capabilities = Capabilities {
        gpu_detection: !gpus.is_empty(),
        smart_health: false, // SMART needs root; never claim availability blindly
        startup_management: true,
        game_detection: true,
        process_memory: true,
        elevation_required_for_deep_scan: false,
    };

    Ok(HardwareSnapshot {
        cpu,
        memory,
        os,
        disks,
        gpus,
        capabilities,
        captured_at: time::unix_now(),
        limitations: Vec::new(), // filled in by vytron-hardware
        warnings,
    })
}

fn cpu_info(warnings: &mut Vec<String>) -> CpuInfo {
    let mut model = String::new();
    let mut vendor = None;
    let mut logical_cores = 0u32;
    let mut core_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cores_per_socket: BTreeSet<String> = BTreeSet::new();
    let mut virtualization = None;

    if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "processor" => logical_cores += 1,
                "model name" if model.is_empty() => model = value.to_string(),
                "vendor_id" if vendor.is_none() => vendor = Some(value.to_string()),
                "cpu cores" => {
                    cores_per_socket.insert(value.to_string());
                }
                "physical id" | "core id" => { /* handled below */ }
                "flags" | "Features" if virtualization.is_none() => {
                    virtualization =
                        Some(value.split_whitespace().any(|f| f == "vmx" || f == "svm"));
                }
                _ => {}
            }
        }
        // Second pass for (physical id, core id) pairs, which are the reliable
        // way to count physical cores on x86.
        let mut physical_id = String::new();
        let mut core_id = String::new();
        for line in text.lines().chain(std::iter::once("processor : end")) {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            match key.trim() {
                "physical id" => physical_id = value.trim().to_string(),
                "core id" => core_id = value.trim().to_string(),
                "processor" => {
                    if !physical_id.is_empty() || !core_id.is_empty() {
                        core_pairs.insert((physical_id.clone(), core_id.clone()));
                    }
                    physical_id.clear();
                    core_id.clear();
                }
                _ => {}
            }
        }
    } else {
        warnings.push("Could not read /proc/cpuinfo; processor details are missing.".to_string());
    }

    if model.is_empty() {
        // ARM boards report "Hardware"/"Model" instead.
        if let Some(hw) = read_text("/proc/device-tree/model") {
            model = hw.replace('\0', "");
        }
    }
    if model.is_empty() {
        model = "Unknown processor".to_string();
        warnings.push("The processor model name is not reported by this kernel.".to_string());
    }

    let physical_cores = if !core_pairs.is_empty() {
        Some(core_pairs.len() as u32)
    } else if !cores_per_socket.is_empty() {
        let per_socket: u32 = cores_per_socket
            .iter()
            .filter_map(|v| v.parse().ok())
            .max()
            .unwrap_or(0);
        if per_socket > 0 {
            let sockets = read_text("/proc/cpuinfo")
                .map(|t| {
                    t.lines()
                        .filter(|l| l.starts_with("physical id"))
                        .count()
                        .max(1)
                })
                .unwrap_or(1);
            Some(per_socket * sockets as u32)
        } else {
            None
        }
    } else {
        None
    };

    let base_clock_mhz = read_u64("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
        .map(|khz| khz / 1000)
        .or_else(|| {
            // Fall back to the nominal frequency reported by cpuinfo.
            read_text("/proc/cpuinfo").and_then(|text| {
                text.lines()
                    .find_map(|l| l.strip_prefix("cpu MHz").and_then(|v| v.split(':').nth(1)))
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .map(|mhz| mhz.round() as u64)
            })
        });

    let max_clock_mhz =
        read_u64("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").map(|khz| khz / 1000);
    let current_clock_mhz =
        read_u64("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").map(|khz| khz / 1000);

    let (l2_cache_kb, l3_cache_kb) = cache_sizes();

    CpuInfo {
        model,
        vendor,
        architecture: std::env::consts::ARCH.to_string(),
        physical_cores,
        logical_cores: if logical_cores > 0 {
            Some(logical_cores)
        } else {
            None
        },
        base_clock_mhz,
        max_clock_mhz,
        current_clock_mhz,
        l2_cache_kb,
        l3_cache_kb,
        virtualization,
    }
}

fn cache_sizes() -> (Option<u64>, Option<u64>) {
    let mut l2 = None;
    let mut l3 = None;
    let base = Path::new("/sys/devices/system/cpu/cpu0/cache");
    let Ok(entries) = std::fs::read_dir(base) else {
        return (None, None);
    };
    let mut found: BTreeMap<u32, u64> = BTreeMap::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(level) = read_u64(dir.join("level")) else {
            continue;
        };
        let Some(size) = read_text(dir.join("size")).and_then(|s| parse_cache_kb(&s)) else {
            continue;
        };
        // Multiple caches can share a level (L1 data/instruction); report the
        // largest per level, which matches what vendors quote.
        let slot = found.entry(level as u32).or_insert(0);
        if size > *slot {
            *slot = size;
        }
    }
    if let Some(size) = found.get(&2) {
        l2 = Some(*size);
    }
    if let Some(size) = found.get(&3) {
        l3 = Some(*size);
    }
    (l2, l3)
}

fn memory_info(warnings: &mut Vec<String>) -> MemoryInfo {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        warnings.push("Could not read /proc/meminfo.".to_string());
        return MemoryInfo::default();
    };
    let mut fields: HashMap<String, u64> = HashMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if let Some(bytes) = parse_kb(value.trim()) {
                fields.insert(key.trim().to_string(), bytes);
            }
        }
    }
    let total = fields.get("MemTotal").copied().unwrap_or(0);
    let cached = fields.get("Cached").copied();
    let buffers = fields.get("Buffers").copied().unwrap_or(0);
    let available = fields.get("MemAvailable").copied().unwrap_or_else(|| {
        fields.get("MemFree").copied().unwrap_or(0) + buffers + cached.unwrap_or(0)
    });
    let swap_total = fields.get("SwapTotal").copied().unwrap_or(0);
    let swap_free = fields.get("SwapFree").copied().unwrap_or(0);
    MemoryInfo {
        total_bytes: total,
        available_bytes: available.min(total),
        used_bytes: total.saturating_sub(available),
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_total.saturating_sub(swap_free),
        cached_bytes: cached,
    }
}

fn parse_os_release() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((key, value)) = line.split_once('=') {
                    let value = value.trim().trim_matches('"').to_string();
                    map.entry(key.to_string()).or_insert(value);
                }
            }
            break;
        }
    }
    map
}

fn os_info() -> OsInfo {
    let release = parse_os_release();
    let name = release
        .get("NAME")
        .cloned()
        .or_else(|| release.get("PRETTY_NAME").cloned())
        .unwrap_or_else(|| "Linux".to_string());
    let version = release
        .get("VERSION_ID")
        .cloned()
        .or_else(|| release.get("VERSION").cloned())
        .unwrap_or_default();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("DESKTOP_SESSION")
                .ok()
                .filter(|s| !s.is_empty())
        });
    OsInfo {
        name,
        version,
        kernel: read_text("/proc/sys/kernel/osrelease"),
        hostname: read_text("/proc/sys/kernel/hostname"),
        arch: std::env::consts::ARCH.to_string(),
        desktop,
        is_64_bit: std::mem::size_of::<usize>() == 8,
    }
}

/// Unescape octal sequences used by `/proc/mounts` (`\040` = space).
fn unescape_mount(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let oct = &value[i + 1..i + 4];
            if let Ok(code) = u8::from_str_radix(oct, 8) {
                out.push(code);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn statvfs(path: &Path) -> Option<(u64, u64)> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `buf` is a valid, properly sized statvfs struct, and `c_path` is a
    // NUL-terminated C string that outlives the call.
    unsafe {
        let mut buf: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c_path.as_ptr(), &mut buf) != 0 {
            return None;
        }
        let block = buf.f_frsize.max(1) as u64;
        Some((buf.f_blocks as u64 * block, buf.f_bavail as u64 * block))
    }
}

const REAL_FILESYSTEMS: &[&str] = &[
    "ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk",
    "zfs", "jfs", "reiserfs", "hfsplus", "iso9660", "udf",
];

fn block_device_info(device: &str) -> (MediaKind, bool) {
    let name = Path::new(device)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return (MediaKind::Unknown, false);
    }
    let sys = PathBuf::from("/sys/class/block").join(&name);
    let removable = read_text(sys.join("removable")).as_deref() == Some("1");

    // Device-mapper/LVM volumes expose their real disk under `slaves/`.
    let effective = if sys.join("slaves").is_dir() {
        std::fs::read_dir(sys.join("slaves"))
            .ok()
            .and_then(|mut d| d.next())
            .and_then(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .unwrap_or(name.clone())
    } else {
        name.clone()
    };

    if effective.starts_with("nvme") {
        return (
            if removable {
                MediaKind::Removable
            } else {
                MediaKind::Nvme
            },
            removable,
        );
    }
    if effective.starts_with("sr") || effective.starts_with("cdrom") {
        return (MediaKind::Optical, removable);
    }
    if effective.starts_with("loop")
        || effective.starts_with("zram")
        || effective.starts_with("ram")
    {
        return (MediaKind::Virtual, removable);
    }
    let rotational = read_text(
        PathBuf::from("/sys/class/block")
            .join(&effective)
            .join("queue/rotational"),
    );
    match (rotational.as_deref(), removable) {
        (_, true) => (MediaKind::Removable, true),
        (Some("0"), _) => (MediaKind::Ssd, false),
        (Some("1"), _) => (MediaKind::Hdd, false),
        _ => (MediaKind::Unknown, false),
    }
}

fn disk_info(warnings: &mut Vec<String>) -> Vec<DiskInfo> {
    let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
        warnings.push("Could not read /proc/mounts; storage information is limited.".to_string());
        return Vec::new();
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut disks = Vec::new();
    for line in mounts.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 3 {
            continue;
        }
        let device = unescape_mount(fields[0]);
        let mount_point = unescape_mount(fields[1]);
        let fs_type = fields[2].to_string();
        if !REAL_FILESYSTEMS.contains(&fs_type.as_str()) {
            continue;
        }
        if fs_type == "iso9660" || fs_type == "udf" {
            // Optical media is listed but never scanned.
        }
        let Some((total, free)) = statvfs(Path::new(&mount_point)) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        if !seen.insert(device.clone()) {
            continue;
        }
        let (media, removable) = block_device_info(&device);
        let is_system = mount_point == "/";
        let name = Path::new(&device)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| device.clone());
        disks.push(DiskInfo {
            name,
            device,
            mount_point: Some(mount_point),
            fs_type: Some(fs_type),
            total_bytes: total,
            free_bytes: free,
            media,
            removable,
            is_system,
        });
    }
    disks.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then(a.device.cmp(&b.device))
    });
    // Make sure exactly one disk is flagged as the system disk (the `/` mount).
    if !disks.iter().any(|d| d.is_system) {
        if let Some(first) = disks.first_mut() {
            first.is_system = true;
        }
    }
    disks
}

fn pci_vendor_name(vendor_id: u16) -> Option<&'static str> {
    match vendor_id {
        0x1002 => Some("AMD / ATI"),
        0x1010 => Some("Silicon Graphics"),
        0x10de => Some("NVIDIA"),
        0x102b => Some("Matrox"),
        0x1039 => Some("SiS"),
        0x106b => Some("Apple"),
        0x1234 => Some("QEMU / Bochs"),
        0x1414 => Some("Microsoft"),
        0x15ad => Some("VMware"),
        0x1af4 => Some("Red Hat / virtio"),
        0x1b36 => Some("Red Hat / QXL"),
        0x5333 => Some("S3 Graphics"),
        0x8086 => Some("Intel"),
        0x80ee => Some("Oracle VirtualBox"),
        _ => None,
    }
}

/// Best-effort model name from the optional `pci.ids` database.
fn lookup_pci_model(vendor_id: u16, device_id: u16) -> Option<String> {
    let mut found_vendor = false;
    for path in ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"] {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if !line.starts_with('\t') {
                // Vendor line: "1002  Advanced Micro Devices, Inc. [AMD/ATI]"
                let vendor = line.split_whitespace().next().unwrap_or_default();
                found_vendor = u16::from_str_radix(vendor, 16).ok() == Some(vendor_id);
                continue;
            }
            if found_vendor && line.starts_with('\t') && !line.starts_with("\t\t") {
                let mut parts = line.trim().splitn(2, char::is_whitespace);
                let device = parts.next().unwrap_or_default();
                let name = parts.next().unwrap_or_default().trim();
                if u16::from_str_radix(device, 16).ok() == Some(device_id) && !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn gpu_info() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return gpus;
    };
    let mut cards: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            // Only primary connectors: card0, card1 — not card0-HDMI-A-1.
            if name.starts_with("card")
                && name.len() > 4
                && name[4..].chars().all(|c| c.is_ascii_digit())
            {
                Some(e.path())
            } else {
                None
            }
        })
        .collect();
    cards.sort();

    for card in cards {
        let device = card.join("device");
        let Ok(uevent) = std::fs::read_to_string(device.join("uevent")) else {
            continue;
        };
        let mut driver = None;
        let mut pci_id = None;
        for line in uevent.lines() {
            if let Some(v) = line.strip_prefix("DRIVER=") {
                driver = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("PCI_ID=") {
                pci_id = Some(v.trim().to_string());
            }
        }
        let mut vendor_id = None;
        let mut device_id = None;
        if let Some(id) = &pci_id {
            if let Some((v, d)) = id.split_once(':') {
                vendor_id = u16::from_str_radix(v, 16).ok();
                device_id = u16::from_str_radix(d, 16).ok();
            }
        }
        let vendor = vendor_id.and_then(pci_vendor_name).map(|s| s.to_string());
        let model = vendor_id
            .zip(device_id)
            .and_then(|(v, d)| lookup_pci_model(v, d));
        let name = match (model, &vendor, &pci_id) {
            (Some(model), Some(vendor), _) => format!("{vendor} {model}"),
            (Some(model), None, _) => model,
            (None, Some(vendor), Some(id)) => format!("{vendor} GPU ({id})"),
            (None, Some(vendor), None) => format!("{vendor} GPU"),
            _ => format!(
                "{} adapter",
                driver.clone().unwrap_or_else(|| "Display".to_string())
            ),
        };
        let vram_bytes = read_u64(device.join("mem_info_vram_total"))
            .or_else(|| read_u64(device.join("mem_info_vis_vram_total")));
        gpus.push(GpuInfo {
            name,
            vendor,
            driver,
            vram_bytes,
            bus_id: pci_id,
        });
    }
    gpus
}

/// Model/serial/firmware for each physical block device.
///
/// SMART attributes are not exposed to unprivileged processes, so the status is
/// reported as unavailable rather than inferred.
pub fn storage_health() -> Vec<DiskHealth> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/block") else {
        return out;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| {
            !n.starts_with("loop")
                && !n.starts_with("ram")
                && !n.starts_with("zram")
                && !n.starts_with("dm-")
        })
        .collect();
    names.sort();

    for name in names {
        let base = PathBuf::from("/sys/class/block").join(&name);
        // Skip partitions: they have a `partition` marker file.
        if base.join("partition").exists() {
            continue;
        }
        let device_dir = base.join("device");
        let model = read_text(device_dir.join("model"));
        let serial = read_text(device_dir.join("serial"));
        let firmware = read_text(device_dir.join("firmware_rev"))
            .or_else(|| read_text(device_dir.join("rev")));
        if model.is_none() && serial.is_none() && firmware.is_none() {
            continue;
        }
        let is_read_only_text = |s: &str| s.chars().all(|c| c.is_ascii_graphic() || c == ' ');
        let model = model.filter(|m| is_read_only_text(m));
        let temperature_c =
            read_u64(device_dir.join("hwmon/hwmon0/temp1_input")).map(|t| t as f32 / 1000.0);
        out.push(DiskHealth {
            device: name,
            model,
            serial,
            firmware,
            temperature_c,
            status: HealthStatus::Unavailable(
                "SMART attribute data requires root (smartctl / udisks).".to_string(),
            ),
            source: "sysfs".to_string(),
        });
    }
    out
}
