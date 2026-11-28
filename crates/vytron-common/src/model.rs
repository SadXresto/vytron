//! Domain types shared by every VYTRON crate.
//!
//! These types are deliberately plain data: no I/O happens here, which keeps
//! them easy to test and serialise. Platform crates fill them from real
//! operating-system data sources (see `vytron-linux` / `vytron-windows`).
//!
//! Every optional field means *"the platform did not report this"*. VYTRON never
//! substitutes a placeholder value for missing hardware data.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How important a hardware finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Notice,
    Warning,
    Critical,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Notice => "NOTICE",
            Self::Warning => "WARNING",
            Self::Critical => "CRITICAL",
        }
    }
}

/// A factual observation about the machine's limitations.
///
/// Produced by rule-based analysis of real measurements — never invented.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limitation {
    pub severity: Severity,
    pub title: String,
    pub detail: String,
}

impl Limitation {
    pub fn new(severity: Severity, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            severity,
            title: title.into(),
            detail: detail.into(),
        }
    }
}

/// Processor information.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub model: String,
    pub vendor: Option<String>,
    /// `x86_64`, `aarch64`, …
    pub architecture: String,
    pub physical_cores: Option<u32>,
    pub logical_cores: Option<u32>,
    pub base_clock_mhz: Option<u64>,
    pub max_clock_mhz: Option<u64>,
    pub current_clock_mhz: Option<u64>,
    pub l2_cache_kb: Option<u64>,
    pub l3_cache_kb: Option<u64>,
    pub virtualization: Option<bool>,
}

impl CpuInfo {
    /// `6 cores / 12 threads` or a partial form when the platform under-reports.
    pub fn core_summary(&self) -> String {
        match (self.physical_cores, self.logical_cores) {
            (Some(p), Some(l)) if p != l => format!("{p} cores / {l} threads"),
            (Some(p), _) => format!("{p} cores"),
            (None, Some(l)) => format!("{l} logical processors"),
            _ => "unknown".to_string(),
        }
    }
}

/// Physical memory, in bytes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    /// Cached/buffered memory, where the platform exposes it.
    pub cached_bytes: Option<u64>,
}

impl MemoryInfo {
    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes as f64 / self.total_bytes as f64) as f32
        }
    }
}

/// Operating system identity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OsInfo {
    pub name: String,
    pub version: String,
    pub kernel: Option<String>,
    pub hostname: Option<String>,
    pub arch: String,
    pub desktop: Option<String>,
    pub is_64_bit: bool,
}

impl OsInfo {
    pub fn label(&self) -> String {
        if self.version.is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.name, self.version)
        }
    }
}

/// Physical nature of a storage device, when it can be determined reliably.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Ssd,
    Hdd,
    Nvme,
    Removable,
    Optical,
    Network,
    Virtual,
    Unknown,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ssd => "SSD",
            Self::Hdd => "HDD",
            Self::Nvme => "NVMe",
            Self::Removable => "Removable",
            Self::Optical => "Optical",
            Self::Network => "Network",
            Self::Virtual => "Virtual",
            Self::Unknown => "Unknown",
        }
    }

    /// Mechanical disks are the single largest perceived-speed limitation on
    /// old hardware, so the UI highlights them.
    pub fn is_mechanical(self) -> bool {
        matches!(self, Self::Hdd)
    }
}

/// A mounted volume (or a fixed drive on Windows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub name: String,
    pub device: String,
    pub mount_point: Option<String>,
    pub fs_type: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub media: MediaKind,
    pub removable: bool,
    pub is_system: bool,
}

impl DiskInfo {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes() as f64 / self.total_bytes as f64) as f32
        }
    }

    pub fn free_fraction(&self) -> f32 {
        1.0 - self.used_fraction()
    }
}

/// Graphics adapter. VYTRON only lists adapters the OS actually reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: Option<String>,
    pub driver: Option<String>,
    pub vram_bytes: Option<u64>,
    pub bus_id: Option<String>,
}

/// What the current platform/privilege level actually supports.
///
/// The UI disables (and explains) anything that is not available instead of
/// showing buttons that cannot work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub gpu_detection: bool,
    pub smart_health: bool,
    pub startup_management: bool,
    pub game_detection: bool,
    pub process_memory: bool,
    /// Deep storage scans may touch protected paths without elevation.
    pub elevation_required_for_deep_scan: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            gpu_detection: false,
            smart_health: false,
            startup_management: false,
            game_detection: false,
            process_memory: false,
            elevation_required_for_deep_scan: true,
        }
    }
}

/// Everything VYTRON knows about the machine at one point in time.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HardwareSnapshot {
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub os: OsInfo,
    pub disks: Vec<DiskInfo>,
    pub gpus: Vec<GpuInfo>,
    pub capabilities: Capabilities,
    pub captured_at: i64,
    pub limitations: Vec<Limitation>,
    /// Non-fatal problems encountered while detecting (shown in the UI as
    /// "partial data" notices rather than hidden).
    pub warnings: Vec<String>,
}

impl HardwareSnapshot {
    /// Stable, non-identifying fingerprint of the machine's main components.
    /// Used to group benchmark runs; contains no serial numbers or usernames.
    pub fn fingerprint(&self) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |text: &str| {
            for byte in text.as_bytes() {
                hash ^= *byte as u64;
                hash = hash.wrapping_mul(0x1000_0000_01b3);
            }
        };
        feed(&self.cpu.model);
        feed(&self.cpu.architecture);
        feed(&self.os.name);
        feed(&self.os.arch);
        feed(&self.memory.total_bytes.to_string());
        feed(
            self.gpus
                .first()
                .map(|g| g.name.as_str())
                .unwrap_or("no-gpu"),
        );
        format!("{hash:016x}")
    }

    pub fn total_storage_bytes(&self) -> u64 {
        self.disks.iter().map(|d| d.total_bytes).sum()
    }

    pub fn total_free_bytes(&self) -> u64 {
        self.disks.iter().map(|d| d.free_bytes).sum()
    }

    /// The disk the OS is installed on, if it can be identified.
    pub fn system_disk(&self) -> Option<&DiskInfo> {
        self.disks
            .iter()
            .find(|d| d.is_system)
            .or_else(|| self.disks.first())
    }

    pub fn gpu_summary(&self) -> String {
        match self.gpus.len() {
            0 => "Not reported by this platform".to_string(),
            1 => self.gpus[0].name.clone(),
            n => format!("{} (+{} more)", self.gpus[0].name, n - 1),
        }
    }
}

/// Live memory counters.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryUsage {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

impl MemoryUsage {
    pub fn used_fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes as f64 / self.total_bytes as f64) as f32
        }
    }
}

/// One running process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// Share of total CPU capacity (all cores = 100%), when sampled.
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub user: Option<String>,
    pub exe: Option<String>,
    /// Kernel thread (no user-space image).
    pub is_kernel: bool,
    /// Process VYTRON refuses to act on under any circumstances.
    pub is_critical: bool,
}

/// Platform sampling interface implemented by `vytron-linux` and `vytron-windows`.
pub trait PlatformMonitor: Send {
    /// Human readable backend name, shown in Settings → Diagnostics.
    fn platform_label(&self) -> &'static str;
    /// CPU utilisation across all cores, `0..=100`. `None` on the first sample
    /// (there is no previous counter to compare against) or if unsupported.
    fn cpu_usage_percent(&mut self) -> Option<f32>;
    fn memory_usage(&mut self) -> Option<MemoryUsage>;
    fn processes(&mut self) -> Vec<ProcessInfo>;
    fn uptime_secs(&self) -> Option<u64>;
    /// 1/5/15 minute load average, where the OS provides it.
    fn load_average(&self) -> Option<[f32; 3]> {
        None
    }
}

/// Where a startup entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupSource {
    /// `~/.config/autostart/*.desktop` (manageable).
    UserAutostart,
    /// `/etc/xdg/autostart/*.desktop` (system-wide, read-only).
    SystemAutostart,
    /// systemd user units (read-only: needs session manager interaction).
    SystemdUser,
    /// systemd system units (read-only: needs root).
    SystemdSystem,
    /// `HKCU\…\CurrentVersion\Run` (manageable on Windows).
    WindowsUserRun,
    /// `HKLM\…\CurrentVersion\Run` (read-only: needs admin).
    WindowsMachineRun,
    /// Start Menu `Startup` folder (read-only in this release).
    WindowsStartupFolder,
}

impl StartupSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserAutostart => "User autostart",
            Self::SystemAutostart => "System autostart",
            Self::SystemdUser => "systemd (user)",
            Self::SystemdSystem => "systemd (system)",
            Self::WindowsUserRun => "Registry Run (current user)",
            Self::WindowsMachineRun => "Registry Run (all users)",
            Self::WindowsStartupFolder => "Startup folder",
        }
    }

    /// Whether VYTRON can toggle this entry safely and reversibly.
    pub fn is_manageable(self) -> bool {
        matches!(self, Self::UserAutostart | Self::WindowsUserRun)
    }
}

/// A startup item as reported by the platform, before analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawStartupEntry {
    /// Stable identifier, prefixed by source so ids never collide.
    pub id: String,
    pub name: String,
    pub command: String,
    pub source: StartupSource,
    pub enabled: bool,
    pub path: Option<PathBuf>,
    /// Optional extra context, e.g. a systemd unit's `WantedBy`.
    pub detail: Option<String>,
}

/// Raw game installation discovered by a platform backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGame {
    pub id: String,
    pub name: String,
    pub source: GameSource,
    pub install_dir: Option<PathBuf>,
    pub executable: Option<PathBuf>,
    pub size_bytes: Option<u64>,
}

/// Where a game installation was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameSource {
    Steam,
    Epic,
    Gog,
    DesktopEntry,
    StartMenu,
}

impl GameSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Epic => "Epic Games",
            Self::Gog => "GOG",
            Self::DesktopEntry => "Desktop entry",
            Self::StartMenu => "Start Menu",
        }
    }
}

/// Storage device health, only ever populated from reliable sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HealthStatus {
    /// Vendor-reported healthy status (requires reliable data).
    Good,
    /// Usable but flagged.
    Warning(String),
    /// No reliable data source available — VYTRON says so instead of guessing.
    Unavailable(String),
}

impl HealthStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Good => "Healthy".to_string(),
            Self::Warning(reason) => format!("Check: {reason}"),
            Self::Unavailable(reason) => format!("Unavailable: {reason}"),
        }
    }
}

/// Health record for one physical device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskHealth {
    pub device: String,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub temperature_c: Option<f32>,
    pub status: HealthStatus,
    /// Which interface produced the data, e.g. `sysfs` or `SMART`.
    pub source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> HardwareSnapshot {
        HardwareSnapshot {
            cpu: CpuInfo {
                model: "Intel Core i5-2520M".into(),
                architecture: "x86_64".into(),
                physical_cores: Some(2),
                logical_cores: Some(4),
                ..Default::default()
            },
            memory: MemoryInfo {
                total_bytes: 4 * 1024 * 1024 * 1024,
                ..Default::default()
            },
            os: OsInfo {
                name: "Linux".into(),
                arch: "x86_64".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn fingerprint_is_stable_and_changes_with_hardware() {
        let a = sample_snapshot();
        let mut b = sample_snapshot();
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.memory.total_bytes *= 2;
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn fingerprint_has_no_identity_data() {
        let snap = sample_snapshot();
        let fp = snap.fingerprint();
        assert_eq!(fp.len(), 16);
        assert!(fp.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn cpu_summary_handles_partial_data() {
        let cpu = CpuInfo {
            physical_cores: Some(6),
            logical_cores: Some(12),
            ..Default::default()
        };
        assert_eq!(cpu.core_summary(), "6 cores / 12 threads");
        let cpu = CpuInfo {
            logical_cores: Some(8),
            ..Default::default()
        };
        assert_eq!(cpu.core_summary(), "8 logical processors");
        assert_eq!(CpuInfo::default().core_summary(), "unknown");
    }

    #[test]
    fn disk_fractions_are_bounded() {
        let disk = DiskInfo {
            name: "root".into(),
            device: "/dev/sda1".into(),
            mount_point: Some("/".into()),
            fs_type: Some("ext4".into()),
            total_bytes: 100,
            free_bytes: 25,
            media: MediaKind::Ssd,
            removable: false,
            is_system: true,
        };
        assert_eq!(disk.used_bytes(), 75);
        assert!((disk.used_fraction() - 0.75).abs() < f32::EPSILON);
        assert!((disk.free_fraction() - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn only_reversible_sources_are_manageable() {
        assert!(StartupSource::UserAutostart.is_manageable());
        assert!(StartupSource::WindowsUserRun.is_manageable());
        assert!(!StartupSource::WindowsMachineRun.is_manageable());
        assert!(!StartupSource::SystemdSystem.is_manageable());
    }

    #[test]
    fn zero_total_memory_does_not_divide_by_zero() {
        assert_eq!(MemoryInfo::default().used_fraction(), 0.0);
        assert_eq!(MemoryUsage::default().used_fraction(), 0.0);
    }
}
