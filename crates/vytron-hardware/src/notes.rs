//! Rule-based hardware limitation analysis.
//!
//! Every rule below is derived from a real measurement in the snapshot. Where a
//! judgement is a heuristic (for example "an SSD is the best upgrade"), the text
//! says so explicitly — VYTRON never promises a percentage improvement.

use vytron_common::fmt;
use vytron_common::model::*;

/// Overall verdict shown on the Overview page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Comfortable,
    Workable,
    Constrained,
    Legacy,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Workable => "Workable",
            Self::Constrained => "Constrained",
            Self::Legacy => "Legacy hardware",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Comfortable => {
                "This machine meets the needs of everyday work without compromises."
            }
            Self::Workable => "Everyday tasks are fine; heavier workloads will show their limits.",
            Self::Constrained => {
                "Expect limits with modern browsers, games and heavy applications."
            }
            Self::Legacy => {
                "Very limited hardware. Lightweight applications are strongly recommended."
            }
        }
    }
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / 1024.0 / 1024.0 / 1024.0
}

/// Analyse a snapshot and return factual, ordered findings.
pub fn analyze(snapshot: &HardwareSnapshot) -> Vec<Limitation> {
    let mut notes = Vec::new();

    // ---- Memory -----------------------------------------------------------
    let ram = gib(snapshot.memory.total_bytes);
    if ram > 0.0 {
        if ram <= 1.0 {
            notes.push(Limitation::new(
                Severity::Critical,
                "Extremely low memory",
                format!(
                    "{} of RAM cannot hold a modern browser and the OS together. Use lightweight \
                     applications and expect swapping.",
                    fmt::bytes(snapshot.memory.total_bytes)
                ),
            ));
        } else if ram < 4.0 {
            notes.push(Limitation::new(
                Severity::Warning,
                "Low memory",
                format!(
                    "{} installed. Modern browsers routinely need 2–4 GiB; keep tabs and \
                     background applications to a minimum.",
                    fmt::bytes(snapshot.memory.total_bytes)
                ),
            ));
        } else if ram < 8.0 {
            notes.push(Limitation::new(
                Severity::Notice,
                "Moderate memory",
                format!(
                    "{} installed. Comfortable for everyday work; gaming and virtual machines \
                     will be limited.",
                    fmt::bytes(snapshot.memory.total_bytes)
                ),
            ));
        }
        if snapshot.memory.swap_total_bytes == 0 && ram < 8.0 {
            notes.push(Limitation::new(
                Severity::Notice,
                "No swap or page file",
                "With no swap space, running out of memory means applications are killed instead \
                 of slowed down. Consider enabling a small swap file."
                    .to_string(),
            ));
        }
    }

    // ---- Processor --------------------------------------------------------
    if let Some(logical) = snapshot.cpu.logical_cores {
        if logical == 1 {
            notes.push(Limitation::new(
                Severity::Warning,
                "Single logical processor",
                "Only one thread is available, so any background task directly competes with the \
                 application you are using."
                    .to_string(),
            ));
        } else if logical == 2 {
            notes.push(Limitation::new(
                Severity::Notice,
                "Dual-thread processor",
                "Two threads are enough for one application at a time. Close unused background \
                 applications before heavier work."
                    .to_string(),
            ));
        }
    }
    if let Some(base) = snapshot.cpu.base_clock_mhz {
        if base > 0 && base < 1600 {
            notes.push(Limitation::new(
                Severity::Info,
                "Low clock speed",
                format!(
                    "{} baseline clock. Single-thread performance is the main constraint for \
                     interactive applications.",
                    fmt::mhz(base)
                ),
            ));
        }
    }

    // ---- Storage ----------------------------------------------------------
    if snapshot.disks.is_empty() {
        notes.push(Limitation::new(
            Severity::Warning,
            "No storage data",
            "VYTRON could not read any mounted volume on this system, so storage analysis is \
             unavailable."
                .to_string(),
        ));
    }
    if let Some(system_disk) = snapshot.system_disk() {
        if system_disk.media.is_mechanical() {
            notes.push(Limitation::new(
                Severity::Warning,
                "System disk is mechanical",
                "Applications start slowly on a hard disk because of random-access latency. \
                     Replacing it with an SSD is usually the most noticeable upgrade on this class \
                     of hardware."
                    .to_string(),
            ));
        }
        let free_fraction = system_disk.free_fraction();
        if free_fraction < 0.05 {
            notes.push(Limitation::new(
                Severity::Critical,
                "System disk almost full",
                format!(
                    "Only {} free on {}. Below ~5% free space, updates and temporary files can \
                     fail.",
                    fmt::bytes(system_disk.free_bytes),
                    system_disk
                        .mount_point
                        .clone()
                        .unwrap_or_else(|| system_disk.name.clone())
                ),
            ));
        } else if free_fraction < 0.10 {
            notes.push(Limitation::new(
                Severity::Warning,
                "Low free space on system disk",
                format!(
                    "{} free on the system volume. Aim for at least 10–15% free space.",
                    fmt::bytes(system_disk.free_bytes)
                ),
            ));
        }
    }

    // ---- Graphics ---------------------------------------------------------
    if snapshot.gpus.is_empty() {
        notes.push(Limitation::new(
            Severity::Info,
            "No graphics adapter reported",
            "The operating system did not report a GPU. Gaming capability cannot be assessed on \
             this machine."
                .to_string(),
        ));
    }

    // ---- Operating system -------------------------------------------------
    if !snapshot.os.is_64_bit {
        notes.push(Limitation::new(
            Severity::Warning,
            "32-bit operating system",
            "A 32-bit OS cannot address more than ~3.5 GiB of RAM, even if more is installed."
                .to_string(),
        ));
    }
    if snapshot.os.name.is_empty() {
        notes.push(Limitation::new(
            Severity::Info,
            "OS version not reported",
            "The operating system did not expose its name; other findings are unaffected."
                .to_string(),
        ));
    }

    notes.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.title.cmp(&b.title)));
    notes
}

/// Coarse verdict used for the dashboard headline.
pub fn verdict(snapshot: &HardwareSnapshot) -> Verdict {
    let ram = gib(snapshot.memory.total_bytes);
    let cores = snapshot.cpu.logical_cores.unwrap_or(0);
    let mechanical = snapshot
        .system_disk()
        .is_some_and(|d| d.media.is_mechanical());
    let low_space = snapshot
        .system_disk()
        .is_some_and(|d| d.free_fraction() < 0.10);

    if ram <= 1.0 || cores == 1 {
        Verdict::Legacy
    } else if ram < 4.0 || cores <= 2 || mechanical || low_space {
        Verdict::Constrained
    } else if ram < 8.0 {
        Verdict::Workable
    } else {
        Verdict::Comfortable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(
        ram_gib: u64,
        cores: u32,
        media: MediaKind,
        free_fraction: f32,
    ) -> HardwareSnapshot {
        let total = 100u64 * 1024 * 1024 * 1024;
        HardwareSnapshot {
            cpu: CpuInfo {
                model: "Test CPU".into(),
                logical_cores: Some(cores),
                physical_cores: Some(cores / 2 + 1),
                base_clock_mhz: Some(2400),
                ..Default::default()
            },
            memory: MemoryInfo {
                total_bytes: ram_gib * 1024 * 1024 * 1024,
                available_bytes: ram_gib * 1024 * 1024 * 1024 / 2,
                used_bytes: ram_gib * 1024 * 1024 * 1024 / 2,
                swap_total_bytes: 2 * 1024 * 1024 * 1024,
                ..Default::default()
            },
            os: OsInfo {
                name: "Test OS".into(),
                version: "1".into(),
                arch: "x86_64".into(),
                is_64_bit: true,
                ..Default::default()
            },
            disks: vec![DiskInfo {
                name: "sda1".into(),
                device: "/dev/sda1".into(),
                mount_point: Some("/".into()),
                fs_type: Some("ext4".into()),
                total_bytes: total,
                free_bytes: (total as f32 * free_fraction) as u64,
                media,
                removable: false,
                is_system: true,
            }],
            gpus: vec![GpuInfo {
                name: "Test GPU".into(),
                vendor: Some("Test".into()),
                driver: None,
                vram_bytes: None,
                bus_id: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn flags_very_low_memory_as_critical() {
        let notes = analyze(&snapshot(1, 2, MediaKind::Ssd, 0.5));
        assert!(notes
            .iter()
            .any(|n| n.title == "Extremely low memory" && n.severity == Severity::Critical));
    }

    #[test]
    fn flags_mechanical_system_disk() {
        let notes = analyze(&snapshot(4, 4, MediaKind::Hdd, 0.5));
        assert!(notes.iter().any(|n| n.title == "System disk is mechanical"));
    }

    #[test]
    fn flags_low_free_space() {
        let notes = analyze(&snapshot(8, 8, MediaKind::Ssd, 0.03));
        assert!(notes.iter().any(|n| n.title == "System disk almost full"));
    }

    #[test]
    fn healthy_machine_produces_no_warnings() {
        let notes = analyze(&snapshot(16, 8, MediaKind::Ssd, 0.5));
        assert!(!notes.iter().any(|n| n.severity >= Severity::Warning));
    }

    #[test]
    fn verdict_reflects_hardware_class() {
        assert_eq!(
            verdict(&snapshot(1, 1, MediaKind::Hdd, 0.5)),
            Verdict::Legacy
        );
        assert_eq!(
            verdict(&snapshot(2, 2, MediaKind::Ssd, 0.5)),
            Verdict::Constrained
        );
        assert_eq!(
            verdict(&snapshot(4, 4, MediaKind::Hdd, 0.5)),
            Verdict::Constrained
        );
        assert_eq!(
            verdict(&snapshot(6, 4, MediaKind::Ssd, 0.5)),
            Verdict::Workable
        );
        assert_eq!(
            verdict(&snapshot(16, 8, MediaKind::Ssd, 0.5)),
            Verdict::Comfortable
        );
    }

    #[test]
    fn missing_gpu_is_reported_not_invented() {
        let mut snap = snapshot(8, 4, MediaKind::Ssd, 0.5);
        snap.gpus.clear();
        let notes = analyze(&snap);
        assert!(notes
            .iter()
            .any(|n| n.title == "No graphics adapter reported"));
    }

    #[test]
    fn findings_are_sorted_by_severity() {
        let notes = analyze(&snapshot(2, 1, MediaKind::Hdd, 0.03));
        let severities: Vec<Severity> = notes.iter().map(|n| n.severity).collect();
        let mut sorted = severities.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(severities, sorted);
    }
}
