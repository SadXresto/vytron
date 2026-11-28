//! Application settings, persisted in the local SQLite database.

use serde::{Deserialize, Serialize};

use vytron_common::Result;
use vytron_database::Database;

/// Minimum and maximum sampling interval, in milliseconds.
pub const MIN_REFRESH_MS: u64 = 500;
pub const MAX_REFRESH_MS: u64 = 10_000;
pub const DEFAULT_REFRESH_MS: u64 = 2_000;

/// Everything the user can configure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Monitoring refresh interval in milliseconds.
    pub refresh_interval_ms: u64,
    /// Show kernel threads / protected system processes in the process list.
    pub show_system_processes: bool,
    /// Require an explicit confirmation before every system change.
    pub confirm_system_changes: bool,
    /// Page to restore on launch.
    pub last_page: String,
    /// Always `false`: VYTRON has no telemetry. Kept explicit so the Settings
    /// page can state it factually.
    pub telemetry_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            refresh_interval_ms: DEFAULT_REFRESH_MS,
            show_system_processes: false,
            confirm_system_changes: true,
            last_page: "overview".to_string(),
            telemetry_enabled: false,
        }
    }
}

impl Settings {
    /// Database key holding the JSON document.
    pub const KEY: &'static str = "app.settings";

    /// Load settings, falling back to defaults when absent or corrupt.
    /// A corrupt document is never fatal: VYTRON must always start.
    pub fn load(db: &Database) -> Self {
        let Some(raw) = db.get_setting(Self::KEY).ok().flatten() else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut settings) => {
                settings.validate();
                settings
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, db: &Database) -> Result<()> {
        let mut copy = self.clone();
        copy.validate();
        let json = serde_json::to_string(&copy)
            .map_err(|e| vytron_common::VytronError::Internal(format!("settings: {e}")))?;
        db.set_setting(Self::KEY, &json)
    }

    /// Clamp ranges so a hand-edited database cannot cause busy-looping.
    pub fn validate(&mut self) {
        self.refresh_interval_ms = self
            .refresh_interval_ms
            .clamp(MIN_REFRESH_MS, MAX_REFRESH_MS);
        // Telemetry is not implemented; refuse to pretend otherwise.
        self.telemetry_enabled = false;
        if self.last_page.len() > 32 || self.last_page.chars().any(|c| c.is_control()) {
            self.last_page = "overview".to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let settings = Settings::default();
        assert_eq!(settings.refresh_interval_ms, DEFAULT_REFRESH_MS);
        assert!(settings.confirm_system_changes);
        assert!(!settings.telemetry_enabled);
    }

    #[test]
    fn settings_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let settings = Settings {
            refresh_interval_ms: 1500,
            show_system_processes: true,
            last_page: "gaming".into(),
            ..Default::default()
        };
        settings.save(&db).unwrap();

        let loaded = Settings::load(&db);
        assert_eq!(loaded, settings);
    }

    #[test]
    fn invalid_values_are_clamped() {
        let mut settings = Settings {
            refresh_interval_ms: 5,
            telemetry_enabled: true,
            ..Default::default()
        };
        settings.validate();
        assert_eq!(settings.refresh_interval_ms, MIN_REFRESH_MS);
        assert!(!settings.telemetry_enabled);
    }

    #[test]
    fn corrupt_settings_fall_back_to_defaults() {
        let db = Database::open_in_memory().unwrap();
        db.set_setting(Settings::KEY, "{not json").unwrap();
        assert_eq!(Settings::load(&db), Settings::default());
    }

    #[test]
    fn missing_settings_use_defaults() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(Settings::load(&db), Settings::default());
    }

    #[test]
    fn control_characters_in_last_page_are_rejected() {
        let mut settings = Settings {
            last_page: "bad\npage".into(),
            ..Default::default()
        };
        settings.validate();
        assert_eq!(settings.last_page, "overview");
    }
}
