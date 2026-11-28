//! Reports: local diagnostic export in TXT or JSON.

use eframe::egui::{self, RichText};
use vytron_core::report::ReportFormat;

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_reports(&mut self, ui: &mut egui::Ui) {
        let mut export: Option<ReportFormat> = None;
        let mut copy = false;
        let mut regenerate = false;

        widgets::page_header(
            ui,
            "Reports",
            "A complete diagnostic document you own, generated on this computer",
            |ui| {
                if widgets::secondary_button(ui, "Regenerate preview").clicked() {
                    regenerate = true;
                }
                if widgets::secondary_button(ui, "Export JSON").clicked() {
                    export = Some(ReportFormat::Json);
                }
                if widgets::primary_button(ui, "Export TXT").clicked() {
                    export = Some(ReportFormat::Text);
                }
            },
        );

        if regenerate || self.report_preview.is_none() {
            self.report_preview = Some(self.state.report().to_text());
        }

        if let Some(format) = export {
            match self.state.export_report(format) {
                Ok(path) => {
                    self.exported = Some(path.clone());
                    self.toast_ok(format!("Export written to {}", path.display()));
                }
                Err(error) => self.toast_err(error.user_message()),
            }
        }

        widgets::card(ui, |ui| {
            ui.label(body("What this report contains"));
            ui.add_space(4.0);
            for line in [
                "Hardware: processor, memory, operating system, graphics, storage volumes.",
                "Current utilisation: CPU, memory, uptime and the busiest processes.",
                "Startup entries with VYTRON's estimate of their impact.",
                "Detected games, storage findings and recorded benchmark runs.",
                "Every change VYTRON has made to this computer.",
            ] {
                ui.label(muted(format!("• {line}")));
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "It contains no personal files, document names, browser history, usernames \
                     outside process ownership, or account credentials.",
                )
                .size(11.5)
                .color(ACCENT),
            );
        });
        ui.add_space(12.0);

        if let Some(path) = &self.exported {
            widgets::card(ui, |ui| {
                ui.label(label("LAST EXPORT"));
                ui.add_space(4.0);
                ui.label(mono(path.display().to_string()));
                ui.add_space(4.0);
                if widgets::inline_action(ui, "Copy path", BLUE).clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                }
            });
            ui.add_space(12.0);
        }

        widgets::section(
            ui,
            "Preview",
            Some("Exactly what the text export contains"),
            |ui| {
                ui.horizontal(|ui| {
                    if widgets::secondary_button(ui, "Copy report").clicked() {
                        copy = true;
                    }
                    ui.label(small(format!(
                        "{} lines · {} characters",
                        self.report_preview
                            .as_ref()
                            .map(|text| text.lines().count())
                            .unwrap_or(0),
                        self.report_preview
                            .as_ref()
                            .map(|text| text.len())
                            .unwrap_or(0)
                    )));
                });
                ui.add_space(8.0);
                if let Some(text) = &self.report_preview {
                    egui::ScrollArea::both()
                        .id_salt("report-preview")
                        .max_height(420.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text.as_str())
                                        .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                                        .size(11.0)
                                        .color(MUTED),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        });
                }
            },
        );
        ui.add_space(12.0);

        widgets::card(ui, |ui| {
            ui.label(label("SHARING"));
            ui.add_space(4.0);
            ui.label(muted(
                "VYTRON never sends a report anywhere. Exporting writes a file into its own \
                 exports folder; attaching that file to an email or issue is entirely your \
                 decision. Review the preview first if you plan to share it publicly.",
            ));
        });

        if copy {
            if let Some(text) = &self.report_preview {
                ui.ctx().copy_text(text.clone());
                self.toast_ok("Report copied to the clipboard.");
            }
        }
    }
}
