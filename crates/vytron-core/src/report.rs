//! Local diagnostic reports (TXT and JSON).
//!
//! Reports are written **only** when the user asks for one, into VYTRON's own
//! export folder. Nothing is uploaded, emailed or shared automatically; if the
//! user wants to share a report, they choose to do so themselves.

use serde::{Deserialize, Serialize};

use vytron_common::fmt;
use vytron_common::model::*;
use vytron_common::time;
use vytron_common::{
    log_info, Result, VytronError, APP_NAME, APP_ORG, APP_VERSION, REPORT_FORMAT_VERSION,
};

use crate::Vytron;

/// Output format for an exported report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Json,
}

impl ReportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Json => "json",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSection {
    pub name: String,
    pub version: String,
    pub organisation: String,
    pub platform_backend: String,
    pub report_format_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSection {
    pub cpu_percent: Option<f32>,
    pub memory: Option<MemoryUsage>,
    pub uptime_secs: Option<u64>,
    pub load_average: Option<[f32; 3]>,
    pub sampled_at: i64,
    pub top_processes: Vec<ProcessSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSummary {
    pub name: String,
    pub pid: u32,
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupSummary {
    pub name: String,
    pub source: String,
    pub enabled: bool,
    pub category: String,
    pub impact: String,
    pub manageable: bool,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSummary {
    pub name: String,
    pub source: String,
    pub install_size: String,
    pub tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkSummary {
    pub captured_at: i64,
    pub duration_ms: u64,
    pub samples: Vec<BenchSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchSample {
    pub kind: String,
    pub score: f64,
    pub unit: String,
    pub unsupported: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeSummary {
    pub created_at: i64,
    pub action: String,
    pub target: String,
    pub detail: String,
    pub rolled_back: bool,
}

/// The complete diagnostic document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub format_version: u32,
    pub generated_at: i64,
    pub app: AppSection,
    pub hardware: HardwareSnapshot,
    pub live: LiveSection,
    pub startup: Vec<StartupSummary>,
    pub games: Vec<GameSummary>,
    pub storage_findings: Vec<Limitation>,
    pub benchmarks: Vec<BenchmarkSummary>,
    pub changes: Vec<ChangeSummary>,
    pub detection_warnings: Vec<String>,
    pub notes: Vec<String>,
}

impl DiagnosticReport {
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| VytronError::Internal(format!("serialising report: {e}")))
    }

    /// Plain-text report, readable in a terminal or a text editor.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut w = LineWriter { out: &mut out };
        let divider = "=".repeat(64);
        w.line(divider.clone());
        w.line(format!("{}  —  system diagnostic report", self.app.name));
        w.line(format!("{} ({})", self.app.organisation, self.app.version));
        w.line(divider.clone());
        w.line(format!(
            "Generated: {}",
            time::format_unix(self.generated_at)
        ));
        w.line(format!("Backend:   {}", self.app.platform_backend));
        w.blank();

        w.line("SYSTEM");
        w.line("------");
        w.line(format!(
            "Hostname:  {}",
            self.hardware
                .os
                .hostname
                .clone()
                .unwrap_or_else(|| "not reported".into())
        ));
        w.line(format!("Operating system: {}", self.hardware.os.label()));
        w.line(format!(
            "Kernel/build:     {}",
            self.hardware
                .os
                .kernel
                .clone()
                .unwrap_or_else(|| "not reported".into())
        ));
        w.line(format!("Architecture:     {}", self.hardware.os.arch));
        w.blank();

        w.line("PROCESSOR");
        w.line("---------");
        w.line(format!("Model:    {}", self.hardware.cpu.model));
        w.line(format!("Cores:    {}", self.hardware.cpu.core_summary()));
        w.line(format!(
            "Clock:    {}",
            match (
                self.hardware.cpu.base_clock_mhz,
                self.hardware.cpu.max_clock_mhz
            ) {
                (Some(base), Some(max)) if max != base => {
                    format!("{} base, {} max", fmt::mhz(base), fmt::mhz(max))
                }
                (Some(base), _) => fmt::mhz(base),
                (None, Some(max)) => format!("up to {}", fmt::mhz(max)),
                _ => "not reported".to_string(),
            }
        ));
        if let Some(l3) = self.hardware.cpu.l3_cache_kb {
            w.line(format!("L3 cache: {} KiB", l3));
        }
        w.blank();

        w.line("MEMORY");
        w.line("------");
        w.line(format!(
            "Installed: {}",
            fmt::bytes(self.hardware.memory.total_bytes)
        ));
        w.line(format!(
            "Available: {}",
            fmt::bytes(self.hardware.memory.available_bytes)
        ));
        w.line(format!(
            "Swap/page file: {} ({} used)",
            fmt::bytes(self.hardware.memory.swap_total_bytes),
            fmt::bytes(self.hardware.memory.swap_used_bytes)
        ));
        w.blank();

        w.line("GRAPHICS");
        w.line("--------");
        if self.hardware.gpus.is_empty() {
            w.line("No graphics adapter reported.");
        }
        for gpu in &self.hardware.gpus {
            w.line(format!(
                "{}{}{}",
                gpu.name,
                gpu.driver
                    .as_ref()
                    .map(|d| format!(" — driver {d}"))
                    .unwrap_or_default(),
                gpu.vram_bytes
                    .map(|v| format!(" — {} VRAM", fmt::bytes(v)))
                    .unwrap_or_default()
            ));
        }
        w.blank();

        w.line("STORAGE");
        w.line("-------");
        for disk in &self.hardware.disks {
            w.line(format!(
                "{:<10} {:>10} total {:>10} free  {}  {}  {}",
                disk.device,
                fmt::bytes(disk.total_bytes),
                fmt::bytes(disk.free_bytes),
                disk.media.label(),
                disk.fs_type.clone().unwrap_or_else(|| "?".into()),
                disk.mount_point.clone().unwrap_or_default()
            ));
        }
        if self.hardware.disks.is_empty() {
            w.line("No volumes reported.");
        }
        w.blank();

        w.line("CURRENT UTILISATION");
        w.line("-------------------");
        w.line(format!(
            "CPU:    {}",
            self.live
                .cpu_percent
                .map(fmt::percent)
                .unwrap_or_else(|| "not sampled".into())
        ));
        if let Some(memory) = &self.live.memory {
            w.line(format!(
                "Memory: {} of {} ({})",
                fmt::bytes(memory.used_bytes),
                fmt::bytes(memory.total_bytes),
                fmt::percent(memory.used_fraction() * 100.0)
            ));
        }
        w.line(format!(
            "Uptime: {}",
            self.live
                .uptime_secs
                .map(time::format_duration)
                .unwrap_or_else(|| "not reported".into())
        ));
        if !self.live.top_processes.is_empty() {
            w.blank();
            w.line("Top processes");
            w.line("-------------");
            for process in &self.live.top_processes {
                w.line(format!(
                    "{:<28} pid {:<7} cpu {:>6}  mem {:>10}",
                    fmt::truncate(&process.name, 28),
                    process.pid,
                    process
                        .cpu_percent
                        .map(fmt::percent)
                        .unwrap_or_else(|| "-".into()),
                    process
                        .memory_bytes
                        .map(fmt::bytes)
                        .unwrap_or_else(|| "-".into())
                ));
            }
        }
        w.blank();

        w.line("STARTUP ENTRIES");
        w.line("---------------");
        if self.startup.is_empty() {
            w.line("No startup entries detected.");
        }
        for entry in &self.startup {
            w.line(format!(
                "[{}] {:<30} {} ({}, {} impact)",
                if entry.enabled { "on " } else { "off" },
                fmt::truncate(&entry.name, 30),
                entry.source,
                entry.category,
                entry.impact
            ));
        }
        w.blank();

        w.line("GAMES");
        w.line("-----");
        if self.games.is_empty() {
            w.line("No games detected.");
        }
        for game in &self.games {
            w.line(format!(
                "{:<36} {:<14} {} ({})",
                fmt::truncate(&game.name, 36),
                game.source,
                game.install_size,
                game.tier
            ));
        }
        w.blank();

        w.line("BENCHMARKS");
        w.line("----------");
        if self.benchmarks.is_empty() {
            w.line("No benchmark runs recorded.");
        }
        for run in &self.benchmarks {
            w.line(format!(
                "{} — {} ms total",
                time::format_unix(run.captured_at),
                run.duration_ms
            ));
            for sample in &run.samples {
                match &sample.unsupported {
                    Some(reason) => w.line(format!("  {:<38} unsupported: {reason}", sample.kind)),
                    None => w.line(format!(
                        "  {:<38} {:>10.2} {}",
                        sample.kind, sample.score, sample.unit
                    )),
                }
            }
        }
        w.blank();

        w.line("FINDINGS");
        w.line("--------");
        if self.hardware.limitations.is_empty() {
            w.line("No hardware limitations detected.");
        }
        for finding in &self.hardware.limitations {
            w.line(format!("[{}] {}", finding.severity.label(), finding.title));
            for wrapped in wrap(&finding.detail, 72) {
                w.line(format!("        {wrapped}"));
            }
        }
        if !self.storage_findings.is_empty() {
            w.blank();
            w.line("Storage findings");
            for finding in &self.storage_findings {
                w.line(format!("[{}] {}", finding.severity.label(), finding.title));
            }
        }
        if !self.detection_warnings.is_empty() {
            w.blank();
            w.line("Detection warnings");
            for warning in &self.detection_warnings {
                w.line(format!("  - {warning}"));
            }
        }
        w.blank();

        w.line("CHANGES MADE BY VYTRON");
        w.line("----------------------");
        if self.changes.is_empty() {
            w.line("None. VYTRON has not modified this system.");
        }
        for change in &self.changes {
            w.line(format!(
                "{} {} {} — {}{}",
                time::format_unix(change.created_at),
                change.action,
                change.target,
                change.detail,
                if change.rolled_back {
                    " (rolled back)"
                } else {
                    ""
                }
            ));
        }
        w.blank();

        w.line("NOTES");
        w.line("-----");
        for note in &self.notes {
            for wrapped in wrap(note, 72) {
                w.line(wrapped);
            }
        }
        w.line(String::new());
        w.line(format!(
            "Report generated locally by {APP_NAME} {}. No data was uploaded.",
            self.app.version
        ));
        out
    }
}

/// Small helper so `to_text` stays readable.
struct LineWriter<'a> {
    out: &'a mut String,
}

impl LineWriter<'_> {
    fn blank(&mut self) {
        self.out.push('\n');
    }

    fn line(&mut self, text: impl AsRef<str>) {
        self.out.push_str(text.as_ref());
        self.out.push('\n');
    }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.len() + 1 + word.len() > width {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        } else {
            current.push(' ');
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Build a report from the current application state.
pub fn build(state: &Vytron) -> DiagnosticReport {
    let live = state.monitor.live();
    let top_processes = live
        .user_processes()
        .take(8)
        .map(|process| ProcessSummary {
            name: process.name.clone(),
            pid: process.pid,
            cpu_percent: process.cpu_percent,
            memory_bytes: process.memory_bytes,
        })
        .collect();

    let startup = state
        .startup_entries
        .iter()
        .map(|entry| StartupSummary {
            name: entry.raw.name.clone(),
            source: entry.raw.source.label().to_string(),
            enabled: entry.raw.enabled,
            category: entry.category.label().to_string(),
            impact: entry.impact.label().to_string(),
            manageable: entry.manageable(),
            command: entry.raw.command.clone(),
        })
        .collect();

    let games = state
        .games
        .iter()
        .map(|game| {
            let report = vytron_gaming::analyze(&state.hardware, game);
            GameSummary {
                name: game.name().to_string(),
                source: game.raw.source.label().to_string(),
                install_size: game.size_label(),
                tier: report.tier.label().to_string(),
            }
        })
        .collect();

    let benchmarks = state
        .benchmarks
        .iter()
        .take(5)
        .map(|run| BenchmarkSummary {
            captured_at: run.started_at,
            duration_ms: run.duration_ms,
            samples: run
                .samples
                .iter()
                .map(|sample| BenchSample {
                    kind: sample.kind.label().to_string(),
                    score: sample.score,
                    unit: sample.unit.clone(),
                    unsupported: sample.unsupported.clone(),
                })
                .collect(),
        })
        .collect();

    let changes = state
        .changes
        .iter()
        .take(50)
        .map(|change| ChangeSummary {
            created_at: change.created_at,
            action: change.action.clone(),
            target: change.target.clone(),
            detail: change.detail.clone(),
            rolled_back: change.rolled_back,
        })
        .collect();

    DiagnosticReport {
        format_version: REPORT_FORMAT_VERSION,
        generated_at: time::unix_now(),
        app: AppSection {
            name: APP_NAME.to_string(),
            version: APP_VERSION.to_string(),
            organisation: APP_ORG.to_string(),
            platform_backend: state.platform.to_string(),
            report_format_version: REPORT_FORMAT_VERSION,
        },
        hardware: state.hardware.clone(),
        live: LiveSection {
            cpu_percent: live.cpu_percent,
            memory: live.memory.clone(),
            uptime_secs: live.uptime_secs,
            load_average: live.load,
            sampled_at: live.sampled_at,
            top_processes,
        },
        startup,
        games,
        storage_findings: vytron_storage::insights(&state.hardware.disks),
        benchmarks,
        changes,
        detection_warnings: state.hardware.warnings.clone(),
        notes: vec![
            "The report contains hardware and software information about this computer only."
                .to_string(),
            "It contains no personal files, document names, browsing history or account details."
                .to_string(),
            "VYTRON never uploads reports. Sharing one is entirely your decision.".to_string(),
            "Impact estimates and compatibility tiers are heuristics, not measurements."
                .to_string(),
        ],
    }
}

/// Write a report into the export folder and return its path.
pub fn export(state: &Vytron, format: ReportFormat) -> Result<std::path::PathBuf> {
    let report = build(state);
    let exports = state.data_dir.join("exports");
    std::fs::create_dir_all(&exports)
        .map_err(|e| VytronError::io("creating the export folder", e))?;
    let stamp = report.generated_at;
    let path = exports.join(format!("vytron-report-{stamp}.{}", format.extension()));
    let contents = match format {
        ReportFormat::Text => report.to_text(),
        ReportFormat::Json => report.to_json()?,
    };
    std::fs::write(&path, contents)
        .map_err(|e| VytronError::io(format!("writing {}", path.display()), e))?;
    log_info!("report exported to {}", path.display());
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_long_text() {
        let wrapped = wrap("one two three four five six", 10);
        assert!(wrapped.iter().all(|line| line.len() <= 10));
        assert_eq!(wrapped.join(" "), "one two three four five six");
    }

    #[test]
    fn empty_text_wraps_to_nothing() {
        assert!(wrap("", 20).is_empty());
    }
}
