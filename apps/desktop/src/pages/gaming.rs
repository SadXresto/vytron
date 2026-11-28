//! Gaming: detected games, honest compatibility analysis and local profiles.

use eframe::egui::{self, RichText};
use vytron_common::{fmt, time};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_gaming(&mut self, ui: &mut egui::Ui) {
        let mut rescan = false;
        widgets::page_header(
            ui,
            "Gaming",
            "Detected installations and what this hardware realistically supports",
            |ui| {
                if widgets::secondary_button(ui, "Re-scan games").clicked() {
                    rescan = true;
                }
            },
        );
        if rescan {
            self.state.refresh_games();
            self.toast_ok(format!("{} game(s) detected.", self.state.games.len()));
        }

        if self.state.games.is_empty() {
            widgets::card(ui, |ui| {
                widgets::empty_state(
                    ui,
                    "No games detected",
                    "VYTRON looks for Steam libraries and game desktop entries. Nothing was found on this machine.",
                );
                ui.label(muted(
                    "If your games are installed elsewhere, they will not appear: VYTRON does not \
                     scan the whole disk for executables.",
                ));
            });
            return;
        }

        let games = self.state.games.clone();
        ui.columns(2, |columns| {
            widgets::section(
                &mut columns[0],
                "Detected games",
                Some(&format!("{} found", games.len())),
                |ui| {
                    for (index, game) in games.iter().enumerate() {
                        let selected = self.selected_game == Some(index);
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 44.0),
                            egui::Sense::click(),
                        );
                        if selected || response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                egui::CornerRadius::same(7),
                                if selected {
                                    SURFACE_ALT
                                } else {
                                    SURFACE.gamma_multiply(0.8)
                                },
                            );
                        }
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.top() + 14.0),
                            egui::Align2::LEFT_CENTER,
                            fmt::truncate(game.name(), 30),
                            egui::FontId::new(13.0, egui::FontFamily::Proportional),
                            TEXT,
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.top() + 31.0),
                            egui::Align2::LEFT_CENTER,
                            format!("{} · {}", game.raw.source.label(), game.size_label()),
                            font_mono(10.5),
                            MUTED,
                        );
                        if response.clicked() {
                            self.selected_game = Some(index);
                        }
                        ui.add_space(3.0);
                    }
                },
            );

            widgets::section(&mut columns[1], "Compatibility", None, |ui| {
                let Some(index) = self.selected_game.filter(|index| *index < games.len()) else {
                    widgets::empty_state(
                        ui,
                        "Select a game",
                        "Choose an installation on the left to see the hardware assessment.",
                    );
                    return;
                };
                let report = self.state.analyze_game(index);
                let Some(report) = report else {
                    widgets::empty_state(ui, "Unavailable", "The game could not be analysed.");
                    return;
                };
                let tier_color = match report.tier.colour_hint() {
                    "green" => ACCENT,
                    "blue" => BLUE,
                    "amber" => WARN,
                    _ => DANGER,
                };
                ui.label(
                    RichText::new(report.tier.label())
                        .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                        .size(20.0)
                        .color(tier_color),
                );
                ui.add_space(2.0);
                ui.label(muted(report.headline.clone()));
                ui.add_space(8.0);
                for finding in &report.findings {
                    let color = severity_color(finding.severity);
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 2.5, color);
                        ui.add_sized([80.0, 18.0], egui::Label::new(widgets_label(finding.area)));
                        ui.label(muted(finding.text.clone()));
                    });
                }
                if !report.suggestions.is_empty() {
                    ui.add_space(8.0);
                    ui.label(label("SUGGESTED SETTINGS"));
                    ui.add_space(4.0);
                    for suggestion in &report.suggestions {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [150.0, 18.0],
                                egui::Label::new(body(suggestion.setting.clone())),
                            );
                            widgets::chip(ui, &suggestion.value, BLUE);
                        });
                        ui.label(small(suggestion.reason.clone()));
                    }
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new(report.disclaimer.clone())
                        .size(11.0)
                        .color(FAINT),
                );
            });
        });
        ui.add_space(12.0);

        // ---- profiles -----------------------------------------------------
        let profiles = self.state.profiles();
        let mut save = false;
        let selected = self.selected_game;
        widgets::section(
            ui,
            "Local game profiles",
            Some("Saved on this computer; nothing is uploaded"),
            |ui| {
                ui.horizontal(|ui| {
                    if widgets::primary_button(ui, "Save profile for selected game").clicked() {
                        save = true;
                    }
                });
                ui.add_space(8.0);
                if profiles.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No profiles saved",
                        "Save the suggestions for a game to keep a local record of your settings.",
                    );
                }
                for (stored, parsed) in &profiles {
                    ui.horizontal(|ui| {
                        ui.label(mono_muted(time::format_unix(stored.created_at)));
                        ui.add_sized(
                            [220.0, 18.0],
                            egui::Label::new(body(stored.game_name.clone())).truncate(),
                        );
                        match parsed {
                            Some(profile) if !profile.settings.is_empty() => {
                                for (key, value) in profile.settings.iter().take(3) {
                                    widgets::chip(ui, &format!("{key}: {value}"), BLUE);
                                }
                            }
                            _ => {
                                widgets::chip(ui, "NO CHANGES NEEDED", MUTED);
                            }
                        }
                    });
                    ui.add_space(3.0);
                }
                ui.add_space(6.0);
                ui.label(small(
                    "Profiles store VYTRON's suggestions as a reference. VYTRON does not edit game \
                     configuration files automatically.",
                ));
            },
        );

        if save {
            match selected {
                Some(index) => match self.state.save_game_profile(index) {
                    Ok(_) => {
                        self.toast_ok("Profile saved locally.");
                    }
                    Err(error) => self.toast_err(error.user_message()),
                },
                None => self.toast_err("Select a game first."),
            }
        }
    }
}

fn widgets_label(text: &'static str) -> RichText {
    RichText::new(text.to_uppercase())
        .family(egui::FontFamily::Name(FAMILY_MONO.into()))
        .size(9.5)
        .color(FAINT)
}
