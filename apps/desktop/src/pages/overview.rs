//! Overview: verdict, live counters and the short version of the hardware.

use eframe::egui;
use vytron_common::{fmt, time};

use crate::app::{App, Page};
use crate::theme::*;
use crate::widgets;

use egui::RichText;

impl App {
    pub(crate) fn page_overview(&mut self, ui: &mut egui::Ui) {
        let hostname = self
            .state
            .hardware
            .os
            .hostname
            .clone()
            .unwrap_or_else(|| "this computer".to_string());
        let mut refresh = false;
        let mut export = false;
        let mut open_monitor = false;

        widgets::page_header(
            ui,
            "Overview",
            &format!("Measured state of {hostname}"),
            |ui| {
                if widgets::secondary_button(ui, "Refresh detection").clicked() {
                    refresh = true;
                }
                if widgets::primary_button(ui, "Export report").clicked() {
                    export = true;
                }
            },
        );
        if refresh {
            match self.state.refresh_hardware() {
                Ok(()) => self.toast_ok("Hardware re-detected."),
                Err(error) => self.toast_err(error.user_message()),
            }
        }
        if export {
            match self
                .state
                .export_report(vytron_core::report::ReportFormat::Text)
            {
                Ok(path) => {
                    self.exported = Some(path.clone());
                    self.toast_ok(format!("Report written to {}", path.display()));
                }
                Err(error) => self.toast_err(error.user_message()),
            }
        }

        if let Some(warning) = &self.state.startup_warning {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::chip(ui, "DETECTION", WARN);
                    ui.label(body(warning.clone()));
                });
            });
            ui.add_space(10.0);
        }

        // ---- verdict ------------------------------------------------------
        let verdict = self.state.verdict();
        let verdict_color = match verdict {
            vytron_hardware::Verdict::Comfortable => ACCENT,
            vytron_hardware::Verdict::Workable => BLUE,
            vytron_hardware::Verdict::Constrained => WARN,
            vytron_hardware::Verdict::Legacy => DANGER,
        };
        let findings = self.state.hardware.limitations.len();
        let hardware = self.state.hardware.clone();
        egui::Frame::new()
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0, verdict_color.gamma_multiply(0.55)))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(label("HARDWARE VERDICT"));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(verdict.label())
                                .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                                .size(22.0)
                                .color(verdict_color),
                        );
                        ui.add_space(4.0);
                        ui.label(muted(verdict.summary()));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.label(label("FINDINGS"));
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("{findings}"))
                                    .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                                    .size(22.0)
                                    .color(if findings == 0 { ACCENT } else { TEXT }),
                            );
                            ui.label(small(if findings == 0 {
                                "no limitations detected"
                            } else {
                                "see Hardware"
                            }));
                        });
                    });
                });
            });
        ui.add_space(12.0);

        // ---- live tiles ---------------------------------------------------
        let live = self.state.live().clone();
        let cpu_percent = live.cpu_percent;
        let memory = live.memory.clone();
        let disk = hardware.system_disk().cloned();

        let width = ui.available_width();
        let gap = 10.0;
        let tile = ((width - gap * 3.0) / 4.0).max(120.0);
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2(tile, 96.0), |ui| {
                widgets::stat(
                    ui,
                    "CPU load",
                    &cpu_percent.map(fmt::percent).unwrap_or_else(|| "—".into()),
                    &hardware.cpu.core_summary(),
                    if cpu_percent.unwrap_or(0.0) > 85.0 {
                        DANGER
                    } else {
                        ACCENT
                    },
                );
            });
            ui.allocate_ui(egui::vec2(tile, 96.0), |ui| {
                let detail = match &memory {
                    Some(memory) => format!(
                        "{} of {}",
                        fmt::bytes(memory.used_bytes),
                        fmt::bytes(memory.total_bytes)
                    ),
                    None => "not reported".to_string(),
                };
                widgets::stat(
                    ui,
                    "Memory",
                    &memory
                        .as_ref()
                        .map(|m| fmt::percent(m.used_fraction() * 100.0))
                        .unwrap_or_else(|| "—".into()),
                    &detail,
                    if memory.as_ref().map(|m| m.used_fraction()).unwrap_or(0.0) > 0.85 {
                        DANGER
                    } else {
                        BLUE
                    },
                );
            });
            ui.allocate_ui(egui::vec2(tile, 96.0), |ui| {
                let detail = disk
                    .as_ref()
                    .map(|d| {
                        format!(
                            "{} free of {}",
                            fmt::bytes(d.free_bytes),
                            fmt::bytes(d.total_bytes)
                        )
                    })
                    .unwrap_or_else(|| "no volumes reported".into());
                let fraction = disk.as_ref().map(|d| d.used_fraction()).unwrap_or(0.0);
                widgets::stat(
                    ui,
                    "System storage",
                    &disk
                        .as_ref()
                        .map(|d| fmt::percent(d.used_fraction() * 100.0))
                        .unwrap_or_else(|| "—".into()),
                    &detail,
                    if fraction > 0.9 {
                        DANGER
                    } else if fraction > 0.8 {
                        WARN
                    } else {
                        ACCENT
                    },
                );
            });
            ui.allocate_ui(egui::vec2(tile, 96.0), |ui| {
                widgets::stat(
                    ui,
                    "Uptime",
                    &live
                        .uptime_secs
                        .map(time::format_duration)
                        .unwrap_or_else(|| "—".into()),
                    &format!("{} samples this session", live.samples),
                    TEXT,
                );
            });
        });
        ui.add_space(12.0);

        // ---- hardware + findings -----------------------------------------
        ui.columns(2, |columns| {
            widgets::section(&mut columns[0], "Hardware at a glance", None, |ui| {
                widgets::key_value(ui, "Processor", &hardware.cpu.model);
                widgets::key_value(
                    ui,
                    "Clock",
                    &match (hardware.cpu.base_clock_mhz, hardware.cpu.max_clock_mhz) {
                        (Some(base), Some(max)) if max > base => {
                            format!("{} — {} turbo", fmt::mhz(base), fmt::mhz(max))
                        }
                        (Some(base), _) => fmt::mhz(base),
                        (None, Some(max)) => format!("up to {}", fmt::mhz(max)),
                        _ => "not reported".to_string(),
                    },
                );
                widgets::key_value(ui, "Memory", &fmt::bytes(hardware.memory.total_bytes));
                widgets::key_value(ui, "Graphics", &hardware.gpu_summary());
                widgets::key_value(ui, "Operating system", &hardware.os.label());
                widgets::key_value(ui, "Architecture", &hardware.os.arch);
                if let Some(disk) = &disk {
                    ui.add_space(6.0);
                    ui.label(label("SYSTEM VOLUME"));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(mono(
                            disk.mount_point
                                .clone()
                                .unwrap_or_else(|| disk.name.clone()),
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(mono_muted(format!(
                                "{} free · {}",
                                fmt::bytes(disk.free_bytes),
                                disk.media.label()
                            )));
                        });
                    });
                    ui.add_space(4.0);
                    let color = if disk.free_fraction() < 0.1 {
                        DANGER
                    } else if disk.media.is_mechanical() {
                        WARN
                    } else {
                        ACCENT
                    };
                    widgets::meter(ui, disk.used_fraction(), color);
                }
            });

            widgets::section(
                &mut columns[1],
                "Findings",
                Some("Derived from the measurements above"),
                |ui| {
                    if hardware.limitations.is_empty() {
                        widgets::empty_state(
                            ui,
                            "Nothing to flag",
                            "No memory, storage or processor limitation was detected.",
                        );
                    } else {
                        for finding in hardware.limitations.iter().take(4) {
                            let color = severity_color(finding.severity);
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(7.0, 7.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(rect.center(), 3.0, color);
                                ui.label(
                                    RichText::new(finding.title.clone()).size(12.5).color(TEXT),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(finding.severity.label())
                                                .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                                                .size(9.5)
                                                .color(color),
                                        );
                                    },
                                );
                            });
                            ui.label(muted(fmt::truncate(&finding.detail, 150)));
                            ui.add_space(6.0);
                        }
                        if hardware.limitations.len() > 4 {
                            ui.label(small(format!(
                                "+ {} more in Hardware",
                                hardware.limitations.len() - 4
                            )));
                        }
                    }
                },
            );
        });
        ui.add_space(12.0);

        // ---- journal ------------------------------------------------------
        widgets::section(
            ui,
            "Recent activity",
            Some("Every change VYTRON has made to this system"),
            |ui| {
                if self.state.changes.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No changes yet",
                        "VYTRON has only read information. Nothing has been modified.",
                    );
                } else {
                    for change in self.state.changes.iter().take(3) {
                        ui.horizontal(|ui| {
                            ui.label(mono_muted(time::format_unix(change.created_at)));
                            ui.label(body(format!("{} {}", change.action, change.target)));
                            if change.rolled_back {
                                widgets::chip(ui, "ROLLED BACK", MUTED);
                            }
                        });
                        ui.label(small(change.detail.clone()));
                        ui.add_space(4.0);
                    }
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if widgets::secondary_button(ui, "Open system monitor").clicked() {
                        open_monitor = true;
                    }
                    if widgets::secondary_button(ui, "Review startup entries").clicked() {
                        self.pending_startup = None;
                        self.navigate(Page::Optimization);
                    }
                });
            },
        );

        if open_monitor {
            self.navigate(Page::Monitor);
        }

        // Compact privacy statement, always visible.
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.0, ACCENT);
            ui.label(small(
                "Offline by design · no telemetry · data stays on this computer",
            ));
        });
    }
}
