//! VYTRON application core.
//!
//! Owns the live application state: settings, the detected hardware snapshot,
//! the monitoring engine, the startup-entry analysis, detected games and the
//! local journal. The UI layer is a thin renderer over this state — all logic
//! that touches the system lives here or in the module crates.

#![forbid(unsafe_code)]

pub mod report;
pub mod settings;

use std::path::{Path, PathBuf};

use vytron_benchmark::{BenchmarkRun, Comparison};
use vytron_common::model::*;
use vytron_common::{log_info, log_warn, Result, VytronError};
use vytron_database::{ChangeRecord, Database};
use vytron_gaming::{CompatibilityReport, Game, GameProfile};
use vytron_hardware::Verdict;
use vytron_monitor::{LiveSnapshot, Monitor};
use vytron_optimizer::StartupEntry;
use vytron_storage::{ScanOptions, ScanReport};

pub use settings::Settings;

/// Results of the slower scans that do not need to block application start.
///
/// Startup-entry analysis and game discovery touch Steam libraries and hundreds
/// of autostart files; on a 2010-era laptop with a mechanical disk that can take
/// hundreds of milliseconds. The UI starts immediately and fills these in from a
/// worker thread instead.
#[derive(Debug, Default)]
pub struct ExtendedScan {
    pub startups: Vec<StartupEntry>,
    pub games: Vec<Game>,
    pub warning: Option<String>,
}

/// Run the deferred scans. Safe to call from any thread.
pub fn scan_extended() -> ExtendedScan {
    let mut warning = None;
    let startups = match vytron_hardware::startup_entries() {
        Ok(raw) => vytron_optimizer::analyze(raw),
        Err(error) => {
            log_warn!("startup detection failed: {error}");
            warning = Some(format!(
                "Startup entries could not be read: {}.",
                error.user_message()
            ));
            Vec::new()
        }
    };
    let games = vytron_gaming::detect();
    ExtendedScan {
        startups,
        games,
        warning,
    }
}

/// Where VYTRON keeps its database, logs and exports.
pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|base| base.join("VYTRON"))
            .unwrap_or_else(|| PathBuf::from("VYTRON-data"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(|| PathBuf::from("."))
            .join("vytron")
    }
}

/// The whole application state.
pub struct Vytron {
    pub data_dir: PathBuf,
    pub db: Database,
    pub settings: Settings,
    pub hardware: HardwareSnapshot,
    pub monitor: Monitor,
    pub startup_entries: Vec<StartupEntry>,
    pub games: Vec<Game>,
    pub changes: Vec<ChangeRecord>,
    pub benchmarks: Vec<BenchmarkRun>,
    /// Non-fatal problem from startup detection, shown in the UI.
    pub startup_warning: Option<String>,
    pub platform: String,
    pub log_path: Option<PathBuf>,
}

impl Vytron {
    /// Open the application state, creating the data directory when needed.
    ///
    /// Detection failures never abort startup: VYTRON still launches and states
    /// plainly which data is unavailable.
    pub fn bootstrap(data_dir: Option<PathBuf>) -> Result<Self> {
        let data_dir = data_dir.unwrap_or_else(default_data_dir);
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| VytronError::io(format!("creating {}", data_dir.display()), e))?;
        let log_dir = data_dir.join("logs");
        let log_path = log_dir.join("vytron.log");
        let _ = vytron_common::logging::init(&log_path, vytron_common::logging::Level::Info);
        log_info!("VYTRON starting (data dir {})", data_dir.display());

        let db = Database::open(&data_dir.join("vytron.sqlite"))?;
        let settings = Settings::load(&db);

        let (hardware, startup_warning) = match vytron_hardware::detect() {
            Ok(snapshot) => (snapshot, None),
            Err(error) => {
                log_warn!("hardware detection failed: {error}");
                (
                    HardwareSnapshot::default(),
                    Some(format!(
                        "Hardware detection failed: {}. Monitoring may be unavailable.",
                        error.user_message()
                    )),
                )
            }
        };

        let mut monitor = Monitor::new();
        monitor.set_interval_ms(settings.refresh_interval_ms);
        // One sample at start. The second (CPU-delta) sample arrives on the
        // first UI poll, so start-up does not pay for a duplicate process walk.
        monitor.refresh();

        let changes = db.list_changes(100).unwrap_or_default();
        let benchmarks = vytron_benchmark::history(&db, 20)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, run)| run)
            .collect();

        Ok(Self {
            data_dir,
            db,
            settings,
            hardware,
            monitor,
            // Filled in by the UI from a worker thread (`scan_extended`).
            startup_entries: Vec::new(),
            games: Vec::new(),
            changes,
            benchmarks,
            startup_warning,
            platform: vytron_hardware::platform_label().to_string(),
            log_path: Some(log_path),
        })
    }

    /// Install the results of [`scan_extended`].
    pub fn apply_extended(&mut self, scan: ExtendedScan) {
        self.startup_entries = scan.startups;
        self.games = scan.games;
        if scan.warning.is_some() {
            self.startup_warning = scan.warning;
        }
    }

    /// Re-detect hardware (used by the Refresh action and after a change).
    pub fn refresh_hardware(&mut self) -> Result<()> {
        self.hardware = vytron_hardware::detect()?;
        self.startup_warning = None;
        Ok(())
    }

    pub fn refresh_startup(&mut self) -> Result<()> {
        let raw = vytron_hardware::startup_entries()?;
        self.startup_entries = vytron_optimizer::analyze(raw);
        Ok(())
    }

    pub fn refresh_games(&mut self) {
        self.games = vytron_gaming::detect();
    }

    pub fn refresh_journal(&mut self) {
        self.changes = self.db.list_changes(100).unwrap_or_default();
    }

    pub fn live(&self) -> &LiveSnapshot {
        self.monitor.live()
    }

    pub fn verdict(&self) -> Verdict {
        vytron_hardware::verdict(&self.hardware)
    }

    /// Persist settings and apply the sampling interval immediately.
    pub fn save_settings(&mut self) -> Result<()> {
        self.settings.validate();
        self.settings.save(&self.db)?;
        self.monitor
            .set_interval_ms(self.settings.refresh_interval_ms);
        Ok(())
    }

    /// Enable or disable a startup entry, then refresh the journal.
    pub fn set_startup_enabled(&mut self, index: usize, enable: bool) -> Result<String> {
        let entry = self
            .startup_entries
            .get(index)
            .ok_or_else(|| VytronError::InvalidInput("Unknown startup entry.".to_string()))?;
        let outcome = vytron_optimizer::set_enabled(&self.db, entry, enable)?;
        self.refresh_startup()?;
        self.refresh_journal();
        log_info!(
            "startup change #{}: {}",
            outcome.change_id,
            outcome.description
        );
        Ok(outcome.description)
    }

    /// Undo a journaled change.
    pub fn rollback_change(&mut self, change_id: i64) -> Result<()> {
        vytron_optimizer::rollback(&self.db, change_id)?;
        self.refresh_startup()?;
        self.refresh_journal();
        Ok(())
    }

    /// Compatibility analysis for one detected game.
    pub fn analyze_game(&self, index: usize) -> Option<CompatibilityReport> {
        let game = self.games.get(index)?;
        Some(vytron_gaming::analyze(&self.hardware, game))
    }

    pub fn save_game_profile(&mut self, index: usize) -> Result<i64> {
        let game = self
            .games
            .get(index)
            .ok_or_else(|| VytronError::InvalidInput("Unknown game.".to_string()))?;
        let report = vytron_gaming::analyze(&self.hardware, game);
        let profile = GameProfile::from_report(&self.hardware, game, &report);
        vytron_gaming::save_profile(&self.db, &profile)
    }

    pub fn profiles(
        &self,
    ) -> Vec<(
        vytron_database::StoredProfile,
        Option<vytron_gaming::GameProfile>,
    )> {
        vytron_gaming::profiles(&self.db, 50).unwrap_or_default()
    }

    /// Run every benchmark workload and store the result.
    pub fn run_benchmark(&mut self) -> Result<BenchmarkRun> {
        let run = vytron_benchmark::run_all(&self.hardware.fingerprint());
        vytron_benchmark::store(&self.db, &run)?;
        self.benchmarks = vytron_benchmark::history(&self.db, 20)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, run)| run)
            .collect();
        log_info!("benchmark stored ({} ms)", run.duration_ms);
        Ok(run)
    }

    /// Store a benchmark run produced on a worker thread.
    pub fn store_benchmark(&mut self, run: BenchmarkRun) -> Result<()> {
        vytron_benchmark::store(&self.db, &run)?;
        self.benchmarks = vytron_benchmark::history(&self.db, 20)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, run)| run)
            .collect();
        Ok(())
    }

    /// Compare a run with the previous one for the same machine.
    pub fn compare_with_previous(&self, run: &BenchmarkRun) -> Vec<Comparison> {
        let previous = self
            .benchmarks
            .iter()
            .find(|candidate| candidate.started_at < run.started_at);
        previous
            .map(|previous| vytron_benchmark::compare(run, previous))
            .unwrap_or_default()
    }

    pub fn scan_storage(&self, root: &Path, options: &ScanOptions) -> Result<ScanReport> {
        vytron_storage::scan(root, options)
    }

    pub fn storage_findings(&self) -> Vec<Limitation> {
        vytron_storage::insights(&self.hardware.disks)
    }

    pub fn storage_health(&self) -> Vec<DiskHealth> {
        vytron_hardware::storage_health()
    }

    /// Build a diagnostic report in memory.
    pub fn report(&self) -> report::DiagnosticReport {
        report::build(self)
    }

    /// Write a report to the local export folder.
    pub fn export_report(&self, format: report::ReportFormat) -> Result<PathBuf> {
        report::export(self, format)
    }

    /// Suggested scan roots, most useful first.
    pub fn suggested_scan_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for disk in &self.hardware.disks {
            if let Some(mount) = &disk.mount_point {
                if disk.removable {
                    continue;
                }
                roots.push(PathBuf::from(mount));
            }
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            roots.insert(0, PathBuf::from(home));
        }
        roots.dedup();
        roots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_survives_in_a_temporary_directory() {
        let dir = std::env::temp_dir().join(format!("vytron-core-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = Vytron::bootstrap(Some(dir.clone())).expect("bootstrap must succeed");
        assert!(state.db.schema_version().unwrap() >= 1);
        assert!(!state.hardware.cpu.model.is_empty());
        assert!(state.live().samples >= 1);
        // The report must always be constructible, even with no games.
        let report = state.report();
        assert!(report.to_text().contains("system diagnostic report"));
        assert!(report.to_json().unwrap().contains("format_version"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_persist_across_restarts() {
        let dir = std::env::temp_dir().join(format!("vytron-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let mut state = Vytron::bootstrap(Some(dir.clone())).unwrap();
            state.settings.refresh_interval_ms = 3000;
            state.settings.show_system_processes = true;
            state.save_settings().unwrap();
        }
        {
            let state = Vytron::bootstrap(Some(dir.clone())).unwrap();
            assert_eq!(state.settings.refresh_interval_ms, 3000);
            assert!(state.settings.show_system_processes);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exporting_a_report_writes_a_file() {
        let dir = std::env::temp_dir().join(format!("vytron-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = Vytron::bootstrap(Some(dir.clone())).unwrap();
        let path = state.export_report(report::ReportFormat::Text).unwrap();
        assert!(path.exists());
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("No data was uploaded"));
        let json_path = state.export_report(report::ReportFormat::Json).unwrap();
        assert!(json_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn benchmark_runs_and_is_stored() {
        let dir = std::env::temp_dir().join(format!("vytron-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut state = Vytron::bootstrap(Some(dir.clone())).unwrap();
        let run = state.run_benchmark().unwrap();
        assert!(!run.samples.is_empty());
        assert!(!state.benchmarks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_startup_index_is_rejected() {
        let dir = std::env::temp_dir().join(format!("vytron-idx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut state = Vytron::bootstrap(Some(dir.clone())).unwrap();
        let err = state.set_startup_enabled(9999, false).unwrap_err();
        assert!(matches!(err, VytronError::InvalidInput(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
