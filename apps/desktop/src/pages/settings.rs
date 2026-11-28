//! Settings: preferences, storage locations and privacy state.

use eframe::egui::{self, RichText};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_settings(&mut self, ui: &mut egui::Ui) {
        let mut save = false;
        let mut saved_message: Option<String> = None;

        widgets::page_header(
            ui,
            "Settings",
            "Preferences are stored locally and survive restarts",
            |ui| {
                if widgets::primary_button(ui, "Save settings").clicked() {
                    save = true;
                }
            },
        );

        let mut settings = self.state.settings.clone();
        widgets::section(ui, "Monitoring", None, |ui| {
            ui.label(body("Refresh interval"));
            ui.add(
                egui::Slider::new(&mut settings.refresh_interval_ms, 500..=5000)
                    .step_by(250.0)
                    .suffix(" ms"),
            );
            ui.label(small(
                "Lower intervals update faster but sample the kernel more often. 2 seconds is a \
                 good balance on older hardware.",
            ));
            ui.add_space(8.0);
            ui.checkbox(
                &mut settings.show_system_processes,
                "Show kernel threads and protected system processes in the monitor",
            );
            ui.add_space(4.0);
            ui.checkbox(
                &mut settings.confirm_system_changes,
                "Ask for confirmation before applying a system change",
            );
            ui.label(small(
                "Turning confirmation off makes startup changes immediate. They are still recorded \
                 in the change journal and remain reversible.",
            ));
        });
        ui.add_space(12.0);

        if settings != self.state.settings {
            self.state.settings = settings;
        }

        widgets::section(ui, "Privacy", None, |ui| {
            for (title, detail) in [
                ("Network access", "VYTRON performs no network requests. There is no update check, analytics or crash reporting."),
                ("Telemetry", "Disabled and not implemented. There is no switch to turn it on."),
                ("Accounts", "None. VYTRON has no login, subscription or licence server."),
                ("Personal files", "Never read. Storage analysis only sums file sizes."),
                ("Elevation", "Not requested. Privileged data (SMART) is reported as unavailable."),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized([150.0, 18.0], egui::Label::new(body(title)));
                    ui.label(muted(detail));
                });
            }
        });
        ui.add_space(12.0);

        let data_dir = self.state.data_dir.display().to_string();
        let log_path = self
            .state
            .log_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not initialised".to_string());
        let platform = self.state.platform.clone();
        let schema = self
            .state
            .db
            .schema_version()
            .map(|version| version.to_string())
            .unwrap_or_else(|_| "unknown".to_string());

        widgets::section(ui, "Data locations", None, |ui| {
            widgets::key_value(ui, "Application data", &data_dir);
            widgets::key_value(ui, "Log file", &log_path);
            widgets::key_value(ui, "Platform backend", &platform);
            widgets::key_value(ui, "Database schema", &schema);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::inline_action(ui, "Copy data folder", BLUE).clicked() {
                    ui.ctx().copy_text(data_dir.clone());
                    saved_message = Some("Data folder path copied.".to_string());
                }
                if widgets::inline_action(ui, "Copy log path", BLUE).clicked() {
                    ui.ctx().copy_text(log_path.clone());
                    saved_message = Some("Log path copied.".to_string());
                }
            });
            ui.add_space(6.0);
            ui.label(small(format!(
                "Database: {}",
                self.state.data_dir.join("vytron.sqlite").display()
            )));
        });
        ui.add_space(12.0);

        widgets::section(ui, "Reset", None, |ui| {
            ui.label(muted(
                "Restoring defaults only affects VYTRON's own preferences. It does not re-enable or \
                 disable any startup entry and does not delete the change journal.",
            ));
            ui.add_space(6.0);
            if widgets::secondary_button_colored(ui, "Restore default settings", WARN).clicked() {
                let page = self.state.settings.last_page.clone();
                self.state.settings = vytron_core::Settings::default();
                self.state.settings.last_page = page;
                match self.state.save_settings() {
                    Ok(()) => {
                        self.paused = false;
                        self.toast_ok("Settings restored to defaults.");
                    }
                    Err(error) => self.toast_err(error.user_message()),
                }
            }
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "Configuration file: {}",
                self.state.data_dir.join("vytron.sqlite").display()
            ))
            .size(10.5)
            .color(FAINT),
        );

        if save {
            match self.state.save_settings() {
                Ok(()) => self.toast_ok("Settings saved."),
                Err(error) => self.toast_err(error.user_message()),
            }
        }
        if let Some(message) = saved_message {
            self.toast_ok(message);
        }
    }
}
