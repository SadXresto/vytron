//! Hardware detection for Windows.

use std::path::PathBuf;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use vytron_common::model::*;
use vytron_common::time;
use vytron_common::{Result, VytronError};

use crate::wide;

// `GetDriveTypeW` returns one of these documented values.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

fn registry_string(root: &RegKey, path: &str, value: &str) -> Option<String> {
    let key = root.open_subkey_with_flags(path, KEY_READ).ok()?;
    key.get_value::<String, _>(value)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

/// Detect the machine.
pub fn detect() -> Result<HardwareSnapshot> {
    let mut warnings = Vec::new();
    let cpu = cpu_info(&mut warnings);
    let memory = memory_info(&mut warnings);
    if memory.total_bytes == 0 {
        return Err(VytronError::Unsupported(
            "Windows did not report installed memory.".to_string(),
        ));
    }
    let os = os_info();
    let disks = disk_info(&mut warnings);
    let gpus = crate::gpu::adapters();
    let capabilities = Capabilities {
        gpu_detection: !gpus.is_empty(),
        smart_health: false,
        startup_management: true,
        game_detection: true,
        process_memory: true,
        elevation_required_for_deep_scan: true,
    };
    Ok(HardwareSnapshot {
        cpu,
        memory,
        os,
        disks,
        gpus,
        capabilities,
        captured_at: time::unix_now(),
        limitations: Vec::new(),
        warnings,
    })
}

fn cpu_info(warnings: &mut Vec<String>) -> CpuInfo {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let model = registry_string(
        &hklm,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .map(|s| s.trim().to_string());
    let base_mhz = hklm
        .open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", KEY_READ)
        .ok()
        .and_then(|key| key.get_value::<u32, _>("~MHz").ok())
        .map(u64::from);
    if model.is_none() {
        warnings.push("The processor model is not exposed in the registry.".to_string());
    }
    let model = model.unwrap_or_else(|| "Unknown processor".to_string());
    let vendor = if model.to_lowercase().contains("intel") {
        Some("GenuineIntel".to_string())
    } else if model.to_lowercase().contains("amd") {
        Some("AuthenticAMD".to_string())
    } else {
        None
    };
    let logical = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .ok();
    CpuInfo {
        model,
        vendor,
        architecture: std::env::consts::ARCH.to_string(),
        // Win32 exposes logical processors directly; physical core topology
        // would require GetLogicalProcessorInformationEx and is left unset
        // rather than guessed.
        physical_cores: None,
        logical_cores: logical,
        base_clock_mhz: base_mhz,
        max_clock_mhz: None,
        current_clock_mhz: None,
        l2_cache_kb: None,
        l3_cache_kb: None,
        virtualization: None,
    }
}

fn memory_info(warnings: &mut Vec<String>) -> MemoryInfo {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a correctly sized MEMORYSTATUSEX with dwLength set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok();
    if !ok {
        warnings.push("GlobalMemoryStatusEx failed; memory data is unavailable.".to_string());
        return MemoryInfo::default();
    }
    let total = status.ullTotalPhys;
    let available = status.ullAvailPhys;
    let swap_total = status.ullTotalPageFile.saturating_sub(total);
    let swap_free = status.ullAvailPageFile.saturating_sub(available);
    MemoryInfo {
        total_bytes: total,
        available_bytes: available,
        used_bytes: total.saturating_sub(available),
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_total.saturating_sub(swap_free.min(swap_total)),
        cached_bytes: None,
    }
}

fn os_info() -> OsInfo {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key_path = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let name =
        registry_string(&hklm, key_path, "ProductName").unwrap_or_else(|| "Windows".to_string());
    let display = registry_string(&hklm, key_path, "DisplayVersion")
        .or_else(|| registry_string(&hklm, key_path, "ReleaseId"))
        .unwrap_or_default();
    let build = registry_string(&hklm, key_path, "CurrentBuild").unwrap_or_default();
    let version = if display.is_empty() {
        build.clone()
    } else if build.is_empty() {
        display
    } else {
        format!("{display} (build {build})")
    };
    let hostname = std::env::var("COMPUTERNAME").ok();
    OsInfo {
        name,
        version,
        kernel: if build.is_empty() { None } else { Some(build) },
        hostname,
        arch: std::env::consts::ARCH.to_string(),
        desktop: Some("Windows shell".to_string()),
        is_64_bit: std::mem::size_of::<usize>() == 8,
    }
}

fn disk_info(warnings: &mut Vec<String>) -> Vec<DiskInfo> {
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let mut disks = Vec::new();
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let wide_root = wide(&root);
        // SAFETY: the string is NUL-terminated and lives for the call.
        let drive_type = unsafe { GetDriveTypeW(PCWSTR(wide_root.as_ptr())) };
        let media = if drive_type == DRIVE_FIXED {
            // Bus type + seek-penalty IOCTLs distinguish NVMe/SSD/HDD; when a
            // driver refuses to answer, the media stays `Unknown`.
            crate::storage::media_for_drive(letter as char).unwrap_or(MediaKind::Unknown)
        } else if drive_type == DRIVE_REMOVABLE {
            MediaKind::Removable
        } else if drive_type == DRIVE_REMOTE {
            MediaKind::Network
        } else if drive_type == DRIVE_CDROM {
            MediaKind::Optical
        } else if drive_type == DRIVE_RAMDISK {
            MediaKind::Virtual
        } else {
            continue; // DRIVE_NO_ROOT_DIR / unknown
        };

        let mut total: u64 = 0;
        let mut free: u64 = 0;
        // SAFETY: pointers refer to local u64 values.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide_root.as_ptr()),
                None,
                Some(&mut total),
                Some(&mut free),
            )
        };
        if ok.is_err() || total == 0 {
            continue;
        }
        let is_system = root
            .to_uppercase()
            .starts_with(&system_drive.to_uppercase());
        let fs_type = crate::storage::filesystem_name(&root);
        disks.push(DiskInfo {
            name: format!("{}:", letter as char),
            device: root.clone(),
            mount_point: Some(root),
            fs_type,
            total_bytes: total,
            free_bytes: free,
            media,
            removable: media == MediaKind::Removable,
            is_system,
        });
    }
    if disks.is_empty() {
        warnings.push("No fixed drives were reported by GetDiskFreeSpaceExW.".to_string());
    }
    disks.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
    disks
}

/// Windows does not expose SMART attributes to unprivileged user-mode code.
pub fn storage_health() -> Vec<DiskHealth> {
    Vec::new()
}

/// Path to the Steam installation, if present.
pub fn steam_install_path() -> Option<PathBuf> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    registry_string(&hkcu, r"Software\Valve\Steam", "SteamPath")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| {
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            registry_string(&hklm, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
        })
}
