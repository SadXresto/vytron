//! Gaming intelligence.
//!
//! VYTRON detects installed games, compares the machine against honest hardware
//! tiers, and proposes settings. It **cannot** know a game's real requirements
//! without a per-game database, so every report states that its suggestions are
//! generic guidance derived from this machine's hardware — not measured FPS.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use vytron_common::fmt;
use vytron_common::model::*;
use vytron_common::{Result, VytronError};
use vytron_database::{Database, StoredProfile};

/// A detected game.
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub raw: RawGame,
}

impl Game {
    pub fn name(&self) -> &str {
        &self.raw.name
    }

    pub fn id(&self) -> &str {
        &self.raw.id
    }

    /// Install size: Steam reports it; other sources do not.
    pub fn size_label(&self) -> String {
        self.raw
            .size_bytes
            .map(fmt::bytes)
            .unwrap_or_else(|| "not reported".to_string())
    }
}

/// Overall compatibility tier for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Comfortable,
    Capable,
    Limited,
    BelowMinimum,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Capable => "Capable",
            Self::Limited => "Limited",
            Self::BelowMinimum => "Below typical requirements",
        }
    }

    pub fn colour_hint(self) -> &'static str {
        // Used by the UI for accent colouring.
        match self {
            Self::Comfortable => "green",
            Self::Capable => "blue",
            Self::Limited => "amber",
            Self::BelowMinimum => "red",
        }
    }
}

/// One compatibility finding for a hardware area.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub area: &'static str,
    pub severity: Severity,
    pub text: String,
}

/// A suggested game setting.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub setting: String,
    pub value: String,
    pub reason: String,
}

/// Compatibility assessment for one game on this machine.
#[derive(Debug, Clone, PartialEq)]
pub struct CompatibilityReport {
    pub tier: Tier,
    pub headline: String,
    pub findings: Vec<Finding>,
    pub suggestions: Vec<Suggestion>,
    /// Measured components that hold this machine back, strongest first.
    /// Every entry is derived from a number VYTRON actually read.
    pub bottlenecks: Vec<&'static str>,
    pub disclaimer: String,
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / 1024.0 / 1024.0 / 1024.0
}

/// Analyse the machine against a game.
///
/// The analysis is deliberately coarse: RAM, thread count, GPU presence and
/// storage type. That is the level of detail VYTRON can measure reliably.
pub fn analyze(hardware: &HardwareSnapshot, game: &Game) -> CompatibilityReport {
    let mut findings = Vec::new();
    let mut suggestions = Vec::new();
    let mut bottlenecks: Vec<&'static str> = Vec::new();
    let ram = gib(hardware.memory.total_bytes);
    let threads = hardware.cpu.logical_cores.unwrap_or(0);
    // Physical cores matter more than threads for game engines, but some
    // platforms only report logical processors; fall back honestly.
    let cores = hardware
        .cpu
        .physical_cores
        .or(hardware.cpu.logical_cores)
        .unwrap_or(0);

    // ---- memory -----------------------------------------------------------
    if ram < 4.0 {
        bottlenecks.push("Memory");
        findings.push(Finding {
            area: "Memory",
            severity: Severity::Critical,
            text: format!(
                "{} of RAM is below what most 3D titles need. Expect stutter or failure to launch.",
                fmt::bytes(hardware.memory.total_bytes)
            ),
        });
        suggestions.push(Suggestion {
            setting: "Texture quality".into(),
            value: "Lowest".into(),
            reason: "Textures are the largest consumer of video and system memory.".into(),
        });
        suggestions.push(Suggestion {
            setting: "Background applications".into(),
            value: "Close everything else".into(),
            reason: "Every open browser tab competes for the same memory.".into(),
        });
    } else if ram < 8.0 {
        bottlenecks.push("Memory headroom");
        findings.push(Finding {
            area: "Memory",
            severity: Severity::Warning,
            text: format!(
                "{} installed: enough for older or 2D titles, tight for current 3D games.",
                fmt::bytes(hardware.memory.total_bytes)
            ),
        });
        suggestions.push(Suggestion {
            setting: "Texture quality".into(),
            value: "Medium".into(),
            reason: "Keeps the working set inside available RAM.".into(),
        });
    } else {
        findings.push(Finding {
            area: "Memory",
            severity: Severity::Info,
            text: format!(
                "{} installed, which is adequate for current titles.",
                fmt::bytes(hardware.memory.total_bytes)
            ),
        });
    }

    // ---- processor --------------------------------------------------------
    if threads <= 2 {
        bottlenecks.push("Processor");
        findings.push(Finding {
            area: "Processor",
            severity: Severity::Warning,
            text: format!(
                "{} — only {threads} thread(s). Physics, AI and asset streaming will be slow.",
                hardware.cpu.model
            ),
        });
        suggestions.push(Suggestion {
            setting: "Draw distance / view distance".into(),
            value: "Low".into(),
            reason: "Fewer threads mean slower per-frame scene preparation.".into(),
        });
        suggestions.push(Suggestion {
            setting: "Physics quality".into(),
            value: "Low".into(),
            reason: "Physics runs on the CPU.".into(),
        });
    } else if threads <= 4 {
        bottlenecks.push("Processor headroom");
        findings.push(Finding {
            area: "Processor",
            severity: Severity::Notice,
            text: format!(
                "{} with {cores} cores / {threads} threads — fine for older titles.",
                hardware.cpu.model
            ),
        });
    } else {
        findings.push(Finding {
            area: "Processor",
            severity: Severity::Info,
            text: format!(
                "{} with {cores} cores / {threads} threads.",
                hardware.cpu.model
            ),
        });
    }

    // ---- graphics ---------------------------------------------------------
    match hardware.gpus.first() {
        Some(gpu) => {
            findings.push(Finding {
                area: "Graphics",
                severity: Severity::Info,
                text: format!(
                    "{}{}",
                    gpu.name,
                    gpu.vram_bytes
                        .map(|v| format!(" ({} VRAM)", fmt::bytes(v)))
                        .unwrap_or_default()
                ),
            });
            if let Some(vram) = gpu.vram_bytes {
                if vram < 2 * 1024 * 1024 * 1024 {
                    bottlenecks.push("VRAM");
                    findings.push(Finding {
                        area: "Graphics",
                        severity: Severity::Warning,
                        text: format!(
                            "{} of VRAM limits texture resolution in modern titles.",
                            fmt::bytes(vram)
                        ),
                    });
                    suggestions.push(Suggestion {
                        setting: "Texture quality".into(),
                        value: "Low".into(),
                        reason: "Keeps textures within available VRAM.".into(),
                    });
                }
            }
        }
        None => {
            bottlenecks.push("Graphics");
            findings.push(Finding {
                area: "Graphics",
                severity: Severity::Critical,
                text: "No graphics adapter was reported, so gaming capability cannot be assessed."
                    .into(),
            });
        }
    }

    // ---- storage ----------------------------------------------------------
    if let Some(disk) = hardware.system_disk() {
        if disk.media.is_mechanical() {
            bottlenecks.push("Mechanical storage");
            findings.push(Finding {
                area: "Storage",
                severity: Severity::Notice,
                text: "The game disk is mechanical: level loading will be noticeably slower than on an SSD.".into(),
            });
            suggestions.push(Suggestion {
                setting: "Install the game on an SSD".into(),
                value: "If one is available".into(),
                reason: "Asset streaming is limited by random-read latency on a mechanical disk."
                    .into(),
            });
        }
        if disk.free_bytes < 20 * 1024 * 1024 * 1024 {
            bottlenecks.push("Free disk space");
            findings.push(Finding {
                area: "Storage",
                severity: Severity::Warning,
                text: format!(
                    "Only {} free on the system volume.",
                    fmt::bytes(disk.free_bytes)
                ),
            });
        }
    }

    let tier = match (
        ram < 4.0,
        threads <= 2,
        hardware.gpus.is_empty(),
        ram < 8.0,
        threads <= 4,
        hardware
            .system_disk()
            .is_some_and(|d| d.media.is_mechanical()),
    ) {
        (true, _, _, _, _, _) => Tier::BelowMinimum,
        (_, true, _, _, _, _) => Tier::BelowMinimum,
        (_, _, true, _, _, _) => Tier::BelowMinimum,
        (false, false, false, true, _, _) => Tier::Limited,
        (_, _, _, _, true, _) => Tier::Limited,
        (_, _, _, _, _, true) => Tier::Capable,
        _ => Tier::Comfortable,
    };

    let headline = match bottlenecks.first() {
        Some(limit) => format!(
            "{} on {} — {} · limited by {}",
            game.name(),
            hardware.cpu.model,
            tier.label(),
            limit
        ),
        None => format!(
            "{} on {} — {}",
            game.name(),
            hardware.cpu.model,
            tier.label()
        ),
    };

    CompatibilityReport {
        tier,
        headline,
        findings,
        suggestions,
        bottlenecks,
        disclaimer: "Suggestions are generic guidance derived from the hardware VYTRON measured. \
                      They are not per-game requirements and no FPS improvement is claimed. \
                      Change settings one at a time and measure the result yourself."
            .to_string(),
    }
}

/// A saved set of settings for a game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameProfile {
    pub game_id: String,
    pub game_name: String,
    pub settings: BTreeMap<String, String>,
    pub notes: String,
    pub created_at: i64,
    /// Groups profiles by the machine they were made on.
    pub fingerprint: String,
}

impl GameProfile {
    pub fn from_report(
        hardware: &HardwareSnapshot,
        game: &Game,
        report: &CompatibilityReport,
    ) -> Self {
        let mut settings = BTreeMap::new();
        for suggestion in &report.suggestions {
            settings.insert(suggestion.setting.clone(), suggestion.value.clone());
        }
        Self {
            game_id: game.id().to_string(),
            game_name: game.name().to_string(),
            settings,
            notes: format!(
                "Suggested for {} ({}).",
                report.tier.label(),
                report.disclaimer.chars().take(80).collect::<String>()
            ),
            created_at: vytron_common::time::unix_now(),
            fingerprint: hardware.fingerprint(),
        }
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| VytronError::Internal(format!("serialising profile: {e}")))
    }
}

/// Save a profile locally.
pub fn save_profile(db: &Database, profile: &GameProfile) -> Result<i64> {
    let payload = profile.to_json()?;
    db.save_profile(&profile.game_id, &profile.game_name, &payload)
}

/// Load saved profiles, newest first.
pub fn profiles(db: &Database, limit: usize) -> Result<Vec<(StoredProfile, Option<GameProfile>)>> {
    Ok(db
        .list_profiles(limit)?
        .into_iter()
        .map(|stored| {
            let parsed = serde_json::from_str::<GameProfile>(&stored.payload).ok();
            (stored, parsed)
        })
        .collect())
}

/// Detect installed games and wrap them.
pub fn detect() -> Vec<Game> {
    vytron_hardware::detect_games()
        .into_iter()
        .map(|raw| Game { raw })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hardware(ram_gib: u64, threads: u32, gpu: bool, media: MediaKind) -> HardwareSnapshot {
        HardwareSnapshot {
            cpu: CpuInfo {
                model: "Intel Core i3-380M".into(),
                logical_cores: Some(threads),
                physical_cores: Some(threads / 2),
                ..Default::default()
            },
            memory: MemoryInfo {
                total_bytes: ram_gib * 1024 * 1024 * 1024,
                ..Default::default()
            },
            os: OsInfo {
                name: "Linux".into(),
                arch: "x86_64".into(),
                is_64_bit: true,
                ..Default::default()
            },
            disks: vec![DiskInfo {
                name: "sda1".into(),
                device: "/dev/sda1".into(),
                mount_point: Some("/".into()),
                fs_type: Some("ext4".into()),
                total_bytes: 200 * 1024 * 1024 * 1024,
                free_bytes: 100 * 1024 * 1024 * 1024,
                media,
                removable: false,
                is_system: true,
            }],
            gpus: if gpu {
                vec![GpuInfo {
                    name: "Test GPU".into(),
                    vendor: None,
                    driver: None,
                    vram_bytes: None,
                    bus_id: None,
                }]
            } else {
                Vec::new()
            },
            ..Default::default()
        }
    }

    fn game() -> Game {
        Game {
            raw: RawGame {
                id: "steam:440".into(),
                name: "Team Fortress 2".into(),
                source: GameSource::Steam,
                install_dir: None,
                executable: None,
                size_bytes: Some(26 * 1024 * 1024 * 1024),
            },
        }
    }

    #[test]
    fn low_memory_machine_is_below_minimum() {
        let report = analyze(&hardware(2, 2, true, MediaKind::Hdd), &game());
        assert_eq!(report.tier, Tier::BelowMinimum);
        assert!(report
            .suggestions
            .iter()
            .any(|s| s.setting == "Texture quality"));
    }

    #[test]
    fn capable_machine_gets_a_capable_tier() {
        let report = analyze(&hardware(16, 8, true, MediaKind::Ssd), &game());
        assert_eq!(report.tier, Tier::Comfortable);
        assert!(report.findings.iter().any(|f| f.area == "Processor"));
    }

    #[test]
    fn mechanical_storage_limits_the_tier() {
        let report = analyze(&hardware(16, 8, true, MediaKind::Hdd), &game());
        assert_eq!(report.tier, Tier::Capable);
        assert!(report.findings.iter().any(|f| f.area == "Storage"));
    }

    #[test]
    fn missing_gpu_is_stated_not_guessed() {
        let report = analyze(&hardware(8, 4, false, MediaKind::Ssd), &game());
        assert_eq!(report.tier, Tier::BelowMinimum);
        assert!(report
            .findings
            .iter()
            .any(|f| f.text.contains("No graphics adapter")));
    }

    #[test]
    fn bottlenecks_name_only_measured_components() {
        let report = analyze(&hardware(2, 2, true, MediaKind::Hdd), &game());
        assert!(report.bottlenecks.contains(&"Memory"));
        assert!(report.bottlenecks.contains(&"Processor"));
        assert!(report.bottlenecks.contains(&"Mechanical storage"));
        assert!(report.headline.contains("limited by Memory"));
    }

    #[test]
    fn healthy_machines_report_no_bottleneck() {
        let report = analyze(&hardware(16, 8, true, MediaKind::Ssd), &game());
        assert!(report.bottlenecks.is_empty());
        assert!(!report.headline.contains("limited by"));
    }

    #[test]
    fn small_vram_is_reported_without_inventing_a_game_requirement() {
        let mut hw = hardware(16, 8, true, MediaKind::Ssd);
        hw.gpus[0].vram_bytes = Some(1024 * 1024 * 1024);
        let report = analyze(&hw, &game());
        assert!(report.bottlenecks.contains(&"VRAM"));
        assert!(report.findings.iter().any(|f| f.text.contains("VRAM")));
        assert!(!report.disclaimer.to_lowercase().contains("fps gain"));
    }

    #[test]
    fn disclaimer_refuses_fps_claims() {
        let report = analyze(&hardware(8, 4, true, MediaKind::Ssd), &game());
        let text = report.disclaimer.to_lowercase();
        assert!(text.contains("no fps"));
    }

    #[test]
    fn profiles_roundtrip_through_database() {
        let db = Database::open_in_memory().unwrap();
        // A constrained machine produces concrete suggestions to store.
        let hw = hardware(2, 2, true, MediaKind::Hdd);
        let g = game();
        let report = analyze(&hw, &g);
        let profile = GameProfile::from_report(&hw, &g, &report);
        let id = save_profile(&db, &profile).unwrap();
        assert!(id > 0);
        let loaded = profiles(&db, 10).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].1.as_ref().unwrap().game_name, "Team Fortress 2");
        assert!(!loaded[0].1.as_ref().unwrap().settings.is_empty());
    }

    #[test]
    fn comfortable_machines_get_no_unnecessary_suggestions() {
        let hw = hardware(16, 8, true, MediaKind::Ssd);
        let g = game();
        let report = analyze(&hw, &g);
        let profile = GameProfile::from_report(&hw, &g, &report);
        assert!(profile.settings.is_empty());
    }

    #[test]
    fn size_label_is_honest_when_unknown() {
        let mut g = game();
        g.raw.size_bytes = None;
        assert_eq!(g.size_label(), "not reported");
    }
}
