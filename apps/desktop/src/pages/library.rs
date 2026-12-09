//! Tweak Library: browse the approved community tweaks from inside the app.
//!
//! The list comes from the public read-only JSON endpoint of VYTRON LABS. No
//! account is needed to read it. Publishing, forking and selling need an account,
//! so those actions open the library site in the user's browser.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, RichText};
use vytron_community::{Library, Tweak};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

/// State of the library browser. It lives in `App`, so a fetch survives a page
/// change and the list is not downloaded again on every visit.
#[derive(Default)]
pub(crate) struct LibraryView {
    pub(crate) items: Vec<Tweak>,
    pub(crate) approved: i64,
    pub(crate) members: i64,
    pub(crate) query: String,
    pub(crate) selected: Option<usize>,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    pub(crate) loaded: bool,
    rx: Option<Receiver<Result<Library, String>>>,
}

impl LibraryView {
    /// Indexes of the tweaks that match the current search term.
    pub(crate) fn visible(&self) -> Vec<usize> {
        let needle = self.query.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, tweak)| needle.is_empty() || matches(tweak, &needle))
            .map(|(index, _)| index)
            .collect()
    }
}

fn matches(tweak: &Tweak, needle: &str) -> bool {
    [
        &tweak.title,
        &tweak.summary,
        &tweak.category,
        &tweak.platform,
        &tweak.risk,
        &tweak.changes,
        &tweak.author,
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(needle))
}

impl App {
    /// Start a library download on a worker thread.
    pub(crate) fn start_library_fetch(&mut self) {
        if self.library.loading {
            return;
        }
        self.library.loading = true;
        self.library.error = None;
        let (tx, rx) = mpsc::channel();
        self.library.rx = Some(rx);
        std::thread::spawn(move || {
            // Tests and air-gapped builds set this so nothing leaves the machine.
            let result = if std::env::var_os("VYTRON_LIBRARY_OFFLINE").is_some() {
                Err("Library browsing is turned off in this session.".to_string())
            } else {
                vytron_community::fetch(&vytron_community::base_url(), "")
            };
            let _ = tx.send(result);
        });
    }

    /// Collect a finished download, if there is one.
    pub(crate) fn poll_library(&mut self) {
        if let Some(rx) = self.library.rx.take() {
            match rx.try_recv() {
                Ok(Ok(library)) => {
                    self.library.items = library.tweaks;
                    self.library.approved = library.approved;
                    self.library.members = library.members;
                    self.library.loading = false;
                    self.library.loaded = true;
                    self.library.selected = if self.library.items.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                }
                Ok(Err(message)) => {
                    self.library.loading = false;
                    self.library.loaded = true;
                    self.library.error = Some(message);
                }
                Err(TryRecvError::Empty) => self.library.rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.library.loading = false;
                    self.library.error =
                        Some("The library download stopped unexpectedly.".to_string());
                }
            }
        }
    }

    pub(crate) fn page_library(&mut self, ui: &mut egui::Ui) {
        if !self.library.loaded && !self.library.loading {
            self.start_library_fetch();
        }

        let base = vytron_community::base_url();
        let mut refresh = false;
        let mut open_site = false;
        widgets::page_header(
            ui,
            "Tweak Library",
            "Approved changes shared by other members, with the undo step for each one",
            |ui| {
                if widgets::secondary_button(ui, "Refresh").clicked() {
                    refresh = true;
                }
                if widgets::secondary_button(ui, "Open the site").clicked() {
                    open_site = true;
                }
            },
        );
        if refresh {
            self.start_library_fetch();
        }
        if open_site {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab(vytron_community::library_url(
                    &base, "",
                )));
        }

        // ---- status --------------------------------------------------------
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::chip(ui, "LIBRARY", ACCENT);
                ui.label(body(format!(
                    "{} approved · {} members · {}% commission on a sale",
                    self.library.approved,
                    self.library.members,
                    vytron_community::FEE_BPS as f64 / 100.0
                )));
            });
            ui.add_space(5.0);
            ui.label(muted(
                "Reading is free and needs no account. To publish your own tweak, fork someone \
                 else's, send a fix or set a price, use the buttons below — they open the library \
                 site, where your sign-in lives.",
            ));
        });
        ui.add_space(12.0);

        // ---- search --------------------------------------------------------
        let total = self.library.items.len();
        ui.horizontal(|ui| {
            widgets::search_box(
                ui,
                &mut self.library.query,
                "Search title, category, platform or author",
                360.0,
            );
            if !self.library.query.is_empty() && widgets::secondary_button(ui, "Clear").clicked() {
                self.library.query.clear();
            }
            ui.label(small(format!("{total} tweaks loaded")));
        });
        ui.add_space(10.0);

        // ---- errors and loading -------------------------------------------
        if let Some(error) = self.library.error.clone() {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::chip(ui, "OFFLINE", WARN);
                    ui.label(body(error));
                });
                ui.add_space(4.0);
                ui.label(muted(
                    "The desktop app works without the library. Check your connection and press \
                     Refresh.",
                ));
            });
            ui.add_space(10.0);
        }

        if self.library.loading && self.library.items.is_empty() {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(body("Loading approved tweaks…"));
                });
            });
            return;
        }

        let visible = self.library.visible();
        if visible.is_empty() {
            widgets::card(ui, |ui| {
                widgets::empty_state(
                    ui,
                    if total == 0 {
                        "No tweaks yet"
                    } else {
                        "No match"
                    },
                    if total == 0 {
                        "No tweak is approved yet. You can publish the first one on the library site."
                    } else {
                        "No tweak matches this search. Clear it to see the whole library."
                    },
                );
            });
            return;
        }

        // ---- list and detail ----------------------------------------------
        let library = &self.library;
        let selected = library.selected.filter(|index| *index < total);
        let mut pick: Option<usize> = None;

        ui.columns(2, |columns| {
            egui::Frame::new()
                .fill(SURFACE)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::same(10))
                .show(&mut columns[0], |ui| {
                    ui.label(subheading("Approved tweaks"));
                    ui.add_space(6.0);
                    for index in &visible {
                        let tweak = &library.items[*index];
                        let active = selected == Some(*index);
                        let card = egui::Frame::new()
                            .fill(if active {
                                SURFACE_ALT
                            } else {
                                SURFACE_ALT.gamma_multiply(0.5)
                            })
                            .stroke(egui::Stroke::new(
                                1.0,
                                if active { ACCENT_DIM } else { BORDER },
                            ))
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(tweak.title.clone())
                                        .size(13.0)
                                        .color(if active { TEXT } else { TEXT.gamma_multiply(0.92) }),
                                );
                                ui.add_space(3.0);
                                ui.horizontal_wrapped(|ui| {
                                    widgets::chip(ui, &tweak.category, BLUE);
                                    widgets::chip(ui, &tweak.platform, FAINT);
                                    widgets::chip(ui, &tweak.risk, risk_color(&tweak.risk));
                                    widgets::chip(ui, &tweak.price_label(), ACCENT);
                                });
                                if !tweak.summary.is_empty() {
                                    ui.add_space(3.0);
                                    ui.label(small(tweak.summary.clone()));
                                }
                            });
                        if card.response.interact(egui::Sense::click()).clicked() {
                            pick = Some(*index);
                        }
                        ui.add_space(5.0);
                    }
                });

            let target = selected.map(|index| &library.items[index]);
            match target {
                Some(tweak) => tweak_detail(&mut columns[1], tweak, &base),
                None => {
                    widgets::card(&mut columns[1], |ui| {
                        widgets::empty_state(
                            ui,
                            "Pick a tweak",
                            "Select a tweak on the left to read what it changes and how to undo it.",
                        );
                    });
                }
            }
        });

        if let Some(index) = pick {
            self.library.selected = Some(index);
        }
    }
}

fn risk_color(risk: &str) -> egui::Color32 {
    match risk.to_lowercase().as_str() {
        "low" => ACCENT,
        "medium" => WARN,
        "high" => DANGER,
        _ => MUTED,
    }
}

fn tweak_detail(ui: &mut egui::Ui, tweak: &Tweak, base: &str) {
    let url = tweak.page_url(base);
    widgets::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tweak.title.clone())
                    .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                    .size(17.0)
                    .color(TEXT),
            );
        });
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            widgets::chip(ui, &tweak.category, BLUE);
            widgets::chip(ui, &tweak.platform, FAINT);
            widgets::chip(ui, &format!("{} risk", tweak.risk), risk_color(&tweak.risk));
            widgets::chip(ui, &tweak.price_label(), ACCENT);
            ui.label(small(format!(
                "by {} · {} forks · {} views",
                tweak.author, tweak.fork_count, tweak.views
            )));
        });

        if tweak.is_paid() {
            ui.add_space(8.0);
            ui.label(muted(format!(
                "Price {} · VYTRON LABS keeps {:.2}% = {:.2} · seller receives {:.2}. \
                 Payment is not connected yet: the sale is recorded as a request.",
                tweak.price_label(),
                vytron_community::FEE_BPS as f64 / 100.0,
                vytron_community::fee_for(tweak.price_cents) as f64 / 100.0,
                vytron_community::net_for(tweak.price_cents) as f64 / 100.0,
            )));
        }

        if !tweak.summary.is_empty() {
            ui.add_space(8.0);
            ui.label(body(tweak.summary.clone()));
        }

        ui.add_space(10.0);
        ui.label(label("What it changes"));
        ui.add_space(3.0);
        ui.label(body(tweak.changes.clone()));

        if !tweak.body.is_empty() {
            ui.add_space(8.0);
            ui.label(label("Notes from the author"));
            ui.add_space(3.0);
            ui.label(muted(tweak.body.clone()));
        }

        ui.add_space(10.0);
        ui.label(label("How to undo"));
        ui.add_space(3.0);
        ui.label(body(tweak.undo.clone()));

        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::secondary_button(ui, "Copy changes").clicked() {
                ui.ctx().copy_text(tweak.changes.clone());
            }
            if widgets::secondary_button(ui, "Copy undo step").clicked() {
                ui.ctx().copy_text(tweak.undo.clone());
            }
            if widgets::primary_button(ui, "Copy all steps").clicked() {
                ui.ctx()
                    .copy_text(format!("{}\n\nHow to undo:\n{}", tweak.changes, tweak.undo));
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::secondary_button(ui, "Open the tweak page").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            }
            if widgets::secondary_button(ui, "Fork it or send a fix").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            }
            if tweak.is_paid() && widgets::secondary_button(ui, "Request to buy").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            }
        });
        ui.add_space(6.0);
        ui.label(small(
            "VYTRON does not change anything for you here. The steps are copied so you can check \
             them and apply them yourself, and the undo step stays with them.",
        ));
    });
}
