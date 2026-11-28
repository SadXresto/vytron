//! System monitor: live CPU, memory, load and process table.

use eframe::egui::{self, RichText};
use vytron_common::{fmt, time};

use crate::app::{App, ProcessSort};
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_monitor(&mut self, ui: &mut egui::Ui) {
        let mut toggle_pause = false;
        let mut force_refresh = false;
        let mut interval_change: Option<u64> = None;

        widgets::page_header(
            ui,
            "System Monitor",
            "Sampled from the operating system at the chosen interval",
            |ui| {
                for (label_text, millis) in [("1s", 1000u64), ("2s", 2000), ("5s", 5000)] {
                    let active = self.state.settings.refresh_interval_ms == millis;
                    let color = if active { ACCENT } else { MUTED };
                    if widgets::secondary_button_colored(ui, label_text, color).clicked() {
                        interval_change = Some(millis);
                    }
                }
                if widgets::secondary_button(ui, if self.paused { "Resume" } else { "Pause" })
                    .clicked()
                {
                    toggle_pause = true;
                }
                if widgets::primary_button(ui, "Sample now").clicked() {
                    force_refresh = true;
                }
            },
        );

        if let Some(millis) = interval_change {
            self.state.settings.refresh_interval_ms = millis;
            match self.state.save_settings() {
                Ok(()) => self.toast_ok(format!("Refresh interval set to {} ms.", millis)),
                Err(error) => self.toast_err(error.user_message()),
            }
        }
        if toggle_pause {
            self.paused = !self.paused;
        }
        if force_refresh {
            self.state.monitor.refresh();
            self.toast_ok("Sample taken.");
        }

        if let Some(error) = self.state.monitor.last_error() {
            widgets::card(ui, |ui| {
                widgets::chip(ui, "BACKEND", WARN);
                ui.label(body(format!(" {error}")));
            });
            ui.add_space(10.0);
        }

        let live = self.state.live().clone();
        let cpu_history = self.state.monitor.cpu_history().clone();
        let memory_history = self.state.monitor.memory_history().clone();
        let cpu_color = match live.cpu_percent.unwrap_or(0.0) {
            v if v > 90.0 => DANGER,
            v if v > 70.0 => WARN,
            _ => ACCENT,
        };

        ui.columns(2, |columns| {
            widgets::section(
                &mut columns[0],
                "Processor",
                Some(&self.state.hardware.cpu.model),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(
                                live.cpu_percent
                                    .map(fmt::percent)
                                    .unwrap_or_else(|| "—".into()),
                            )
                            .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                            .size(30.0)
                            .color(cpu_color),
                        );
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            ui.label(small(self.state.hardware.cpu.core_summary()));
                            if let Some(load) = live.load {
                                ui.label(small(format!(
                                    "load {:.2} · {:.2} · {:.2}",
                                    load[0], load[1], load[2]
                                )));
                            }
                        });
                    });
                    ui.add_space(8.0);
                    widgets::sparkline(ui, &cpu_history, cpu_color, 96.0);
                    ui.add_space(6.0);
                    ui.label(small(if self.paused {
                        "Monitoring paused — history is frozen."
                    } else {
                        "History of the last 120 samples."
                    }));
                },
            );

            widgets::section(&mut columns[1], "Memory", None, |ui| {
                if let Some(memory) = &live.memory {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(fmt::bytes(memory.used_bytes))
                                .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                                .size(30.0)
                                .color(BLUE),
                        );
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            ui.label(small(format!(
                                "of {} installed",
                                fmt::bytes(memory.total_bytes)
                            )));
                            ui.label(small(format!(
                                "{} available",
                                fmt::bytes(memory.available_bytes)
                            )));
                        });
                    });
                    ui.add_space(8.0);
                    widgets::meter(
                        ui,
                        memory.used_fraction(),
                        if memory.used_fraction() > 0.85 {
                            DANGER
                        } else {
                            BLUE
                        },
                    );
                    ui.add_space(8.0);
                    widgets::sparkline(ui, &memory_history, BLUE, 62.0);
                    ui.add_space(6.0);
                    ui.label(small(format!(
                        "Swap / page file: {} used of {}",
                        fmt::bytes(memory.swap_used_bytes),
                        fmt::bytes(memory.swap_total_bytes)
                    )));
                } else {
                    widgets::empty_state(
                        ui,
                        "Memory unavailable",
                        "The operating system did not report memory counters.",
                    );
                }
            });
        });
        ui.add_space(12.0);

        // ---- processes ----------------------------------------------------
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(subheading("Processes"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::search_box(ui, &mut self.process_query, "filter by name", 150.0);
                    for (label_text, mode) in [
                        ("Name", ProcessSort::Name),
                        ("Memory", ProcessSort::Memory),
                        ("CPU", ProcessSort::Cpu),
                    ] {
                        let color = if self.process_sort == mode {
                            ACCENT
                        } else {
                            MUTED
                        };
                        if widgets::inline_action(ui, label_text, color).clicked() {
                            self.process_sort = mode;
                        }
                    }
                    ui.label(small("sort"));
                });
            });
            ui.add_space(4.0);
            let mut show_system = self.state.settings.show_system_processes;
            if ui
                .checkbox(&mut show_system, "Include system and protected processes")
                .changed()
            {
                self.state.settings.show_system_processes = show_system;
                let _ = self.state.save_settings();
            }
            ui.add_space(8.0);

            let query = self.process_query.trim().to_lowercase();
            let mut rows: Vec<&vytron_common::ProcessInfo> = live
                .processes
                .iter()
                .filter(|process| {
                    if !show_system && (process.is_kernel || process.is_critical) {
                        return false;
                    }
                    query.is_empty() || process.name.to_lowercase().contains(&query)
                })
                .collect();
            match self.process_sort {
                ProcessSort::Cpu => rows.sort_by(|a, b| {
                    b.cpu_percent
                        .unwrap_or(0.0)
                        .total_cmp(&a.cpu_percent.unwrap_or(0.0))
                }),
                ProcessSort::Memory => rows.sort_by(|a, b| {
                    b.memory_bytes
                        .unwrap_or(0)
                        .cmp(&a.memory_bytes.unwrap_or(0))
                }),
                ProcessSort::Name => rows.sort_by(|a, b| a.name.cmp(&b.name)),
            }

            widgets::table_header(
                ui,
                &[
                    ("PROCESS", 240.0),
                    ("PID", 70.0),
                    ("CPU", 70.0),
                    ("MEMORY", 100.0),
                    ("USER", 120.0),
                ],
            );
            if rows.is_empty() {
                widgets::empty_state(
                    ui,
                    "No matching process",
                    "Adjust the filter or include system processes.",
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("process-scroll")
                .max_height(320.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for process in rows.iter().take(60) {
                        ui.horizontal(|ui| {
                            let name_color = if process.is_critical { MUTED } else { TEXT };
                            widgets::cell(ui, 240.0, process.name.clone(), false, name_color);
                            widgets::cell(ui, 70.0, process.pid.to_string(), true, MUTED);
                            widgets::cell(
                                ui,
                                70.0,
                                process
                                    .cpu_percent
                                    .map(fmt::percent)
                                    .unwrap_or_else(|| "—".into()),
                                true,
                                TEXT,
                            );
                            widgets::cell(
                                ui,
                                100.0,
                                process
                                    .memory_bytes
                                    .map(fmt::bytes)
                                    .unwrap_or_else(|| "—".into()),
                                true,
                                MUTED,
                            );
                            widgets::cell(
                                ui,
                                120.0,
                                process.user.clone().unwrap_or_else(|| "—".into()),
                                true,
                                FAINT,
                            );
                            if process.is_critical {
                                widgets::chip(ui, "SYSTEM", FAINT);
                            }
                        });
                    }
                });
            ui.add_space(6.0);
            ui.label(small(
                "VYTRON reports processes but never terminates them: closing an application is \
                 your decision, made in the application itself.",
            ));
        });
        ui.add_space(12.0);

        ui.columns(2, |columns| {
            widgets::section(&mut columns[0], "Uptime", None, |ui| {
                ui.label(
                    RichText::new(
                        live.uptime_secs
                            .map(time::format_duration)
                            .unwrap_or_else(|| "not reported".into()),
                    )
                    .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                    .size(22.0)
                    .color(TEXT),
                );
                ui.label(small(format!(
                    "Last sample: {}",
                    time::format_unix(live.sampled_at)
                )));
            });
            widgets::section(&mut columns[1], "Sampling", None, |ui| {
                widgets::key_value(ui, "Backend", self.state.monitor.platform_label());
                widgets::key_value(
                    ui,
                    "Interval",
                    &format!("{} ms", self.state.settings.refresh_interval_ms),
                );
                widgets::key_value(ui, "Samples", &live.samples.to_string());
                ui.label(small(
                    "Sampling reads kernel counters only; VYTRON does not install a driver, \
                     service or background daemon.",
                ));
            });
        });
    }
}
