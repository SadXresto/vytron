//! Storage: volumes, health (only where reliable) and read-only folder analysis.

use std::path::PathBuf;

use eframe::egui::{self, RichText};
use vytron_common::{fmt, HealthStatus};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_storage(&mut self, ui: &mut egui::Ui) {
        let mut scan = false;
        widgets::page_header(
            ui,
            "Storage",
            "Volumes, space usage and a read-only scan of large folders",
            |ui| {
                if widgets::primary_button(ui, "Analyse folder").clicked() {
                    scan = true;
                }
            },
        );
        let disks = self.state.hardware.disks.clone();
        let findings = self.state.storage_findings();
        widgets::section(ui, "Volumes", None, |ui| {
            if disks.is_empty() {
                widgets::empty_state(ui, "No volumes", "No mounted volume was reported.");
                return;
            }
            for disk in &disks {
                ui.horizontal(|ui| {
                    ui.add_sized([150.0, 18.0], egui::Label::new(mono(disk.device.clone())));
                    ui.add_sized(
                        [160.0, 18.0],
                        egui::Label::new(muted(
                            disk.mount_point
                                .clone()
                                .unwrap_or_else(|| disk.name.clone()),
                        )),
                    );
                    widgets::chip(
                        ui,
                        disk.media.label(),
                        if disk.media.is_mechanical() {
                            WARN
                        } else {
                            BLUE
                        },
                    );
                    if disk.is_system {
                        widgets::chip(ui, "SYSTEM", ACCENT);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} free of {}",
                                fmt::bytes(disk.free_bytes),
                                fmt::bytes(disk.total_bytes)
                            ))
                            .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                            .size(11.0)
                            .color(MUTED),
                        );
                    });
                });
                ui.add_space(4.0);
                let color = if disk.free_fraction() < 0.05 {
                    DANGER
                } else if disk.free_fraction() < 0.10 {
                    WARN
                } else {
                    ACCENT
                };
                widgets::meter(ui, disk.used_fraction(), color);
                ui.add_space(8.0);
            }
        });
        ui.add_space(12.0);

        widgets::section(
            ui,
            "Storage findings",
            Some("Based on the free space and media type VYTRON can measure"),
            |ui| {
                if findings.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No problems detected",
                        "Free space and disk type look healthy.",
                    );
                }
                for finding in &findings {
                    let color = severity_color(finding.severity);
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 2.5, color);
                        ui.label(body(finding.title.clone()));
                    });
                    ui.label(muted(finding.detail.clone()));
                    ui.add_space(4.0);
                }
            },
        );
        ui.add_space(12.0);

        // ---- device health -------------------------------------------------
        if self.storage_health_cache.is_none() {
            self.storage_health_cache = Some(self.state.storage_health());
        }
        let health = self.storage_health_cache.clone().unwrap_or_default();
        widgets::section(
            ui,
            "Device health",
            Some("Only reported when a reliable data source is available"),
            |ui| {
                if health.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No health data available",
                        "Reading SMART attributes needs privileged access, which VYTRON does not request.",
                    );
                    return;
                }
                for entry in &health {
                    ui.horizontal(|ui| {
                        ui.add_sized([110.0, 18.0], egui::Label::new(mono(entry.device.clone())));
                        ui.add_sized(
                            [230.0, 18.0],
                            egui::Label::new(body(
                                entry
                                    .model
                                    .clone()
                                    .unwrap_or_else(|| "model not reported".into()),
                            )),
                        );
                    });
                    let (status, color) = match &entry.status {
                        HealthStatus::Good => ("Healthy".to_string(), ACCENT),
                        HealthStatus::Warning(reason) => (format!("Check: {reason}"), WARN),
                        HealthStatus::Unavailable(reason) => {
                            (format!("Unavailable: {reason}"), FAINT)
                        }
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(status).size(11.5).color(color));
                    });
                    widgets::key_value(
                        ui,
                        "Serial",
                        entry.serial.as_deref().unwrap_or("not reported"),
                    );
                    widgets::key_value(
                        ui,
                        "Firmware",
                        entry.firmware.as_deref().unwrap_or("not reported"),
                    );
                    if let Some(temp) = entry.temperature_c {
                        widgets::key_value(ui, "Temperature", &format!("{temp:.0} °C"));
                    }
                    widgets::key_value(ui, "Source", &entry.source);
                    ui.add_space(6.0);
                }
            },
        );
        ui.add_space(12.0);

        // ---- folder scan ---------------------------------------------------
        let roots = self.state.suggested_scan_roots();
        let mut chosen: Option<PathBuf> = None;
        widgets::section(
            ui,
            "Large folder analysis",
            Some("Read-only: VYTRON never deletes, moves or modifies your files"),
            |ui| {
                ui.label(label("SCAN ROOT"));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for root in roots.iter().take(5) {
                        let active = self.scan_root.as_ref() == Some(root);
                        let color = if active { ACCENT } else { MUTED };
                        let text = root.display().to_string();
                        if widgets::secondary_button_colored(ui, &text, color).clicked() {
                            chosen = Some(root.clone());
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(small(format!(
                        "Depth {} · reports folders ≥ {} · entry limit {}",
                        self.scan_options.max_depth,
                        fmt::bytes(self.scan_options.min_bytes),
                        self.scan_options.max_entries
                    )));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::secondary_button(ui, "Start scan").clicked() {
                            scan = true;
                        }
                    });
                });
                if let Some(root) = &self.scan_root {
                    ui.label(small(format!("Selected: {}", root.display())));
                }
                if let Some(error) = &self.storage_error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(error.clone()).size(11.5).color(DANGER));
                }
            },
        );

        if let Some(root) = chosen {
            self.scan_root = Some(root);
        }
        // A single scan per frame: both the header button and the inline button
        // only raise this flag.
        if scan {
            self.start_storage_scan();
        }

        if let Some(report) = &self.storage_scan {
            ui.add_space(12.0);
            let elapsed = report.elapsed_ms;
            let truncated = report.truncated;
            let skipped = report.skipped_count;
            let folders = report.folders.clone();
            let largest = report.largest_files.clone();
            let total = report.total_bytes;
            let files = report.total_files;
            let root = report.root.display().to_string();

            widgets::section(ui, "Scan result", Some(&root), |ui| {
                ui.horizontal(|ui| {
                    widgets::stat(
                        ui,
                        "Measured size",
                        &fmt::bytes(total),
                        &format!("{files} files · {elapsed} ms"),
                        ACCENT,
                    );
                    ui.add_space(8.0);
                    widgets::stat(
                        ui,
                        "Entries skipped",
                        &skipped.to_string(),
                        if skipped > 0 {
                            "permission or I/O errors"
                        } else {
                            "nothing skipped"
                        },
                        if skipped > 0 { WARN } else { MUTED },
                    );
                });
                ui.add_space(10.0);
                if truncated {
                    ui.label(
                        RichText::new(
                            "The scan stopped at the configured entry limit. Increase the limit \
                                 or scan a smaller folder for complete results.",
                        )
                        .size(11.5)
                        .color(WARN),
                    );
                    ui.add_space(6.0);
                }
                ui.label(label("LARGEST FOLDERS"));
                ui.add_space(4.0);
                if folders.is_empty() {
                    ui.label(muted("No folder exceeded the reporting threshold."));
                }
                for folder in folders.iter().take(12) {
                    let share = if total == 0 {
                        0.0
                    } else {
                        folder.bytes as f32 / total as f32
                    };
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [340.0, 18.0],
                            egui::Label::new(mono(fmt::truncate(
                                &folder.path.display().to_string(),
                                52,
                            )))
                            .truncate(),
                        );
                        ui.label(mono(format!("{:>9}", fmt::bytes(folder.bytes))));
                        ui.label(small(format!("{} files", folder.files)));
                    });
                    widgets::meter(ui, share, BLUE);
                    ui.add_space(4.0);
                }
                ui.add_space(6.0);
                ui.label(label("LARGEST FILES"));
                ui.add_space(4.0);
                for file in largest.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [460.0, 18.0],
                            egui::Label::new(mono(fmt::truncate(
                                &file.path.display().to_string(),
                                70,
                            )))
                            .truncate(),
                        );
                        ui.label(mono_muted(fmt::bytes(file.bytes)));
                    });
                }
                ui.add_space(6.0);
                ui.label(small(
                    "This analysis only reads file metadata. To free space, remove files yourself \
                         in your file manager — VYTRON will not do it for you.",
                ));
            });
        }
    }
}
