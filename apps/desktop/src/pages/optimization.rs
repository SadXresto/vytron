//! Optimization: startup entries, protected items, background hints and the
//! change journal with rollback.

use eframe::egui::{self, RichText};
use vytron_common::{fmt, time};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_optimization(&mut self, ui: &mut egui::Ui) {
        let mut refresh = false;
        let mut show_all = self.show_all_startup;
        widgets::page_header(
            ui,
            "Optimization",
            "Manage startup applications safely, with a record of every change",
            |ui| {
                let label_text = if self.show_all_startup {
                    "Show enabled only"
                } else {
                    "Show all entries"
                };
                if widgets::secondary_button(ui, label_text).clicked() {
                    show_all = !show_all;
                }
                if widgets::secondary_button(ui, "Re-scan startup").clicked() {
                    refresh = true;
                }
            },
        );
        self.show_all_startup = show_all;
        if refresh {
            match self.state.refresh_startup() {
                Ok(()) => self.toast_ok("Startup entries re-scanned."),
                Err(error) => self.toast_err(error.user_message()),
            }
        }

        // ---- safety statement --------------------------------------------
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::chip(ui, "SAFETY", ACCENT);
                ui.label(body("What VYTRON will and will not change"));
            });
            ui.add_space(6.0);
            for line in [
                "Only your personal autostart entries can be toggled. System-wide entries, service units and registry keys for all users are read-only.",
                "Security software, drivers, input methods and system services are protected and cannot be disabled here.",
                "Each change is recorded with a rollback snapshot, so it can be undone from the journal below.",
                "VYTRON never terminates a running process and never edits game or application files.",
            ] {
                ui.label(muted(format!("• {line}")));
            }
        });
        ui.add_space(12.0);

        // ---- entries ------------------------------------------------------
        let entries = self.state.startup_entries.clone();
        let mut requested: Option<(usize, bool)> = None;

        widgets::section(
            ui,
            "Startup entries",
            Some("Impact levels are estimates derived from the entry type, not measurements"),
            |ui| {
                if entries.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No startup entries found",
                        "Nothing starts automatically for this user, or the platform did not report any entries.",
                    );
                    return;
                }
                let visible: Vec<usize> = entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| self.show_all_startup || entry.raw.enabled)
                    .map(|(index, _)| index)
                    .collect();
                if visible.is_empty() {
                    widgets::empty_state(
                        ui,
                        "Nothing enabled",
                        "Every detected startup entry is disabled. Switch to \"Show all entries\" to re-enable one.",
                    );
                }
                for index in visible {
                    let entry = &entries[index];
                    egui::Frame::new()
                        .fill(SURFACE_ALT.gamma_multiply(0.55))
                        .stroke(egui::Stroke::new(1.0, BORDER))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(7.0, 7.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(
                                    rect.center(),
                                    3.0,
                                    if entry.raw.enabled { ACCENT } else { FAINT },
                                );
                                ui.label(
                                    RichText::new(entry.raw.name.clone()).size(13.0).color(TEXT),
                                );
                                widgets::chip(ui, entry.category.label(), BLUE);
                                widgets::chip(
                                    ui,
                                    &format!("{} impact", entry.impact.label()),
                                    if entry.impact.rank() == 0 {
                                        WARN
                                    } else {
                                        MUTED
                                    },
                                );
                                widgets::chip(ui, entry.raw.source.label(), FAINT);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if entry.manageable() {
                                            let (text, color) = if entry.raw.enabled {
                                                ("Disable", DANGER)
                                            } else {
                                                ("Enable", ACCENT)
                                            };
                                            if widgets::secondary_button_colored(ui, text, color)
                                                .clicked()
                                            {
                                                requested = Some((index, !entry.raw.enabled));
                                            }
                                        } else {
                                            widgets::chip(ui, "READ-ONLY", FAINT);
                                        }
                                    },
                                );
                            });
                            ui.add_space(2.0);
                            ui.label(mono_muted(fmt::truncate(&entry.raw.command, 110)));
                            ui.add_space(3.0);
                            ui.label(muted(entry.explanation.clone()));
                            if let Some(reason) = &entry.protection {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(format!("Protected: {reason}"))
                                        .size(11.5)
                                        .color(WARN),
                                );
                            }
                        });
                    ui.add_space(6.0);
                }
            },
        );
        ui.add_space(12.0);

        // ---- journal ------------------------------------------------------
        let changes = self.state.changes.clone();
        let mut rollback: Option<i64> = None;
        widgets::section(
            ui,
            "Change journal",
            Some("A local record of every modification VYTRON has made"),
            |ui| {
                if changes.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No changes recorded",
                        "VYTRON has not modified anything on this computer.",
                    );
                    return;
                }
                for change in &changes {
                    ui.horizontal(|ui| {
                        ui.label(mono_muted(time::format_unix(change.created_at)));
                        ui.add_sized([90.0, 18.0], egui::Label::new(mono(change.action.clone())));
                        ui.add_sized(
                            [220.0, 18.0],
                            egui::Label::new(body(change.target.clone())).truncate(),
                        );
                        if change.rolled_back {
                            widgets::chip(ui, "ROLLED BACK", MUTED);
                        } else if change.backup_json.is_some() {
                            widgets::chip(ui, "UNDO AVAILABLE", ACCENT);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !change.rolled_back
                                && change.backup_json.is_some()
                                && widgets::inline_action(ui, "Roll back", BLUE).clicked()
                            {
                                rollback = Some(change.id);
                            }
                        });
                    });
                    ui.label(small(change.detail.clone()));
                    ui.add_space(3.0);
                }
            },
        );
        ui.add_space(12.0);

        // ---- background hints --------------------------------------------
        let hints = vytron_optimizer::background_hints(&self.state.live().processes);
        widgets::section(
            ui,
            "Background applications",
            Some("Advisory only — VYTRON does not close applications for you"),
            |ui| {
                if hints.is_empty() {
                    widgets::empty_state(
                        ui,
                        "Nothing worth flagging",
                        "No known sync client, chat client, update helper or game launcher is using noticeable resources.",
                    );
                }
                for hint in &hints {
                    ui.horizontal(|ui| {
                        widgets::chip(ui, "RUNNING", BLUE);
                        ui.label(body(hint.name.clone()));
                        ui.label(small(format!("pid {}", hint.pid)));
                    });
                    ui.label(muted(hint.reason.clone()));
                    ui.label(small(format!("Suggestion: {}", hint.recommendation)));
                    ui.add_space(5.0);
                }
            },
        );

        if let Some((index, enable)) = requested {
            if self.state.settings.confirm_system_changes {
                self.pending_startup = Some((index, enable));
            } else {
                match self.state.set_startup_enabled(index, enable) {
                    Ok(description) => self.toast_ok(format!("{description}.")),
                    Err(error) => self.toast_err(error.user_message()),
                }
            }
        }
        if let Some(id) = rollback {
            match self.state.rollback_change(id) {
                Ok(()) => self.toast_ok("Change rolled back."),
                Err(error) => self.toast_err(error.user_message()),
            }
        }
    }
}
