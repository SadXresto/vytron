//! About: product identity, principles and honest scope statement.

use eframe::egui::{self, RichText};
use vytron_common::{APP_LICENSE, APP_ORG, APP_REPO, APP_TAGLINE, APP_VERSION};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_about(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            widgets::logo(ui, 54.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("VYTRON")
                        .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                        .size(30.0)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(APP_TAGLINE)
                        .family(egui::FontFamily::Name(FAMILY_HEADING.into()))
                        .size(14.0)
                        .color(ACCENT),
                );
                ui.label(small(format!("{APP_ORG} · version {APP_VERSION}")));
            });
        });
        ui.add_space(16.0);

        widgets::card(ui, |ui| {
            ui.label(body(
                "VYTRON is a system intelligence and optimization tool for older and low-end \
                 computers. It reports what the machine actually is, explains where the limits \
                 are, and offers small, reversible changes — nothing more.",
            ));
            ui.add_space(6.0);
            ui.label(muted(
                "It is built in Rust with egui and ships as a native desktop application. It runs \
                 no browser engine, no web runtime and no background service.",
            ));
        });
        ui.add_space(12.0);

        ui.columns(2, |columns| {
            widgets::section(&mut columns[0], "Principles", None, |ui| {
                for (title, detail) in [
                    ("Honest data", "Every value is measured. Missing data is reported as missing, never filled with a plausible number."),
                    ("Reversible changes", "Optimizations are journaled with a snapshot and can be undone."),
                    ("No dangerous defaults", "Security software, drivers and system services are protected."),
                    ("Network only on request", "The app talks to one host: the VYTRON LABS library, when you open the Tweak Library page. Nothing about this machine is sent."),
                    ("Light on resources", "One process, no daemon, modest sampling of kernel counters."),
                ] {
                    ui.label(body(title));
                    ui.label(muted(detail));
                    ui.add_space(5.0);
                }
            });

            widgets::section(&mut columns[1], "Scope and limits", None, |ui| {
                for line in [
                    "GPUs, storage health and game discovery are only available where the operating system exposes them.",
                    "Startup management covers your own user entries; machine-wide entries are read-only.",
                    "Compatibility tiers and impact estimates are heuristics, not measurements of game performance.",
                    "Benchmarks measure VYTRON's own workloads; they are not comparable with other tools' scores.",
                    "SMART health data needs privileged access and is therefore not requested.",
                ] {
                    ui.label(muted(format!("• {line}")));
                    ui.add_space(4.0);
                }
            });
        });
        ui.add_space(12.0);

        widgets::section(ui, "Build information", None, |ui| {
            widgets::key_value(ui, "Version", APP_VERSION);
            widgets::key_value(ui, "Organisation", APP_ORG);
            widgets::key_value(ui, "Licence", APP_LICENSE);
            widgets::key_value(ui, "Source", APP_REPO);
            widgets::key_value(ui, "Interface", "egui / eframe (native)");
            widgets::key_value(ui, "Platform backend", self.state.platform.as_str());
            widgets::key_value(ui, "Storage", "SQLite (local file)");
            ui.add_space(6.0);
            ui.label(small(
                "Typography: Space Grotesk, Inter and JetBrains Mono, licensed under the SIL Open \
                 Font License 1.1.",
            ));
        });
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.0, ACCENT);
            ui.label(small(format!(
                "No telemetry · no account · library read-only · data stored in {}",
                self.state.data_dir.display()
            )));
        });
    }
}
