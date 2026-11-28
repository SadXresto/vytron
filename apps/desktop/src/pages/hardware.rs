//! Hardware: complete detected specification and detected limitations.

use eframe::egui::{self, RichText};
use vytron_common::{fmt, time};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_hardware(&mut self, ui: &mut egui::Ui) {
        let mut refresh = false;
        widgets::page_header(
            ui,
            "Hardware",
            "Every value below was read from this machine, never from a template",
            |ui| {
                if widgets::primary_button(ui, "Re-detect").clicked() {
                    refresh = true;
                }
            },
        );
        if refresh {
            match self.state.refresh_hardware() {
                Ok(()) => self.toast_ok("Hardware re-detected."),
                Err(error) => self.toast_err(error.user_message()),
            }
        }

        let hardware = self.state.hardware.clone();
        ui.columns(2, |columns| {
            widgets::section(&mut columns[0], "Processor", None, |ui| {
                widgets::key_value(ui, "Model", &hardware.cpu.model);
                widgets::key_value(
                    ui,
                    "Vendor",
                    hardware.cpu.vendor.as_deref().unwrap_or("not reported"),
                );
                widgets::key_value(ui, "Topology", &hardware.cpu.core_summary());
                widgets::key_value(ui, "Architecture", &hardware.cpu.architecture);
                widgets::key_value(
                    ui,
                    "Baseline clock",
                    &hardware
                        .cpu
                        .base_clock_mhz
                        .map(fmt::mhz)
                        .unwrap_or_else(|| "not reported".into()),
                );
                widgets::key_value(
                    ui,
                    "Maximum clock",
                    &hardware
                        .cpu
                        .max_clock_mhz
                        .map(fmt::mhz)
                        .unwrap_or_else(|| "not reported".into()),
                );
                widgets::key_value(
                    ui,
                    "Current clock",
                    &hardware
                        .cpu
                        .current_clock_mhz
                        .map(fmt::mhz)
                        .unwrap_or_else(|| "not reported".into()),
                );
                widgets::key_value(
                    ui,
                    "L2 cache",
                    &hardware
                        .cpu
                        .l2_cache_kb
                        .map(|kb| format!("{kb} KiB"))
                        .unwrap_or_else(|| "not reported".into()),
                );
                widgets::key_value(
                    ui,
                    "L3 cache",
                    &hardware
                        .cpu
                        .l3_cache_kb
                        .map(|kb| format!("{kb} KiB"))
                        .unwrap_or_else(|| "not reported".into()),
                );
                widgets::key_value(
                    ui,
                    "Virtualisation",
                    &match hardware.cpu.virtualization {
                        Some(true) => "supported by the processor".to_string(),
                        Some(false) => "not reported by the processor".to_string(),
                        None => "unknown".to_string(),
                    },
                );
            });

            widgets::section(&mut columns[1], "Memory", None, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(fmt::bytes(hardware.memory.total_bytes))
                            .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                            .size(26.0)
                            .color(TEXT),
                    );
                    ui.label(small("installed"));
                });
                ui.add_space(6.0);
                widgets::meter(
                    ui,
                    hardware.memory.used_fraction(),
                    if hardware.memory.used_fraction() > 0.85 {
                        DANGER
                    } else {
                        BLUE
                    },
                );
                ui.add_space(8.0);
                widgets::key_value(ui, "In use", &fmt::bytes(hardware.memory.used_bytes));
                widgets::key_value(
                    ui,
                    "Available",
                    &fmt::bytes(hardware.memory.available_bytes),
                );
                widgets::key_value(
                    ui,
                    "Swap / page file",
                    &format!(
                        "{} total, {} used",
                        fmt::bytes(hardware.memory.swap_total_bytes),
                        fmt::bytes(hardware.memory.swap_used_bytes)
                    ),
                );
                if let Some(cached) = hardware.memory.cached_bytes {
                    widgets::key_value(ui, "Cached", &fmt::bytes(cached));
                }
            });
        });
        ui.add_space(12.0);

        ui.columns(2, |columns| {
            widgets::section(&mut columns[0], "Operating system", None, |ui| {
                widgets::key_value(ui, "Name", &hardware.os.name);
                widgets::key_value(
                    ui,
                    "Version",
                    if hardware.os.version.is_empty() { "not reported" } else { hardware.os.version.as_str() },
                );
                widgets::key_value(
                    ui,
                    "Kernel / build",
                    hardware.os.kernel.as_deref().unwrap_or("not reported"),
                );
                widgets::key_value(
                    ui,
                    "Hostname",
                    hardware.os.hostname.as_deref().unwrap_or("not reported"),
                );
                widgets::key_value(ui, "Architecture", &hardware.os.arch);
                widgets::key_value(
                    ui,
                    "Desktop",
                    hardware.os.desktop.as_deref().unwrap_or("not reported"),
                );
                widgets::key_value(
                    ui,
                    "Address space",
                    if hardware.os.is_64_bit { "64-bit" } else { "32-bit" },
                );
                widgets::key_value(ui, "Detected at", &time::format_unix(hardware.captured_at));
            });

            widgets::section(&mut columns[1], "Graphics", None, |ui| {
                if hardware.gpus.is_empty() {
                    widgets::empty_state(
                        ui,
                        "No adapter reported",
                        "This platform did not expose a graphics adapter. VYTRON does not guess.",
                    );
                } else {
                    for gpu in &hardware.gpus {
                        ui.horizontal(|ui| {
                            ui.label(body(gpu.name.clone()));
                            if let Some(vendor) = &gpu.vendor {
                                widgets::chip(ui, vendor, BLUE);
                            }
                        });
                        widgets::key_value(ui, "Driver", gpu.driver.as_deref().unwrap_or("not reported"));
                        widgets::key_value(
                            ui,
                            "VRAM",
                            &gpu.vram_bytes
                                .map(fmt::bytes)
                                .unwrap_or_else(|| "not reported".into()),
                        );
                        if let Some(bus) = &gpu.bus_id {
                            widgets::key_value(ui, "PCI id", bus);
                        }
                        ui.add_space(4.0);
                    }
                    ui.label(small(
                        "Driver versions and VRAM are only shown when the operating system exposes them.",
                    ));
                }
            });
        });
        ui.add_space(12.0);

        widgets::section(ui, "Storage devices", None, |ui| {
            if hardware.disks.is_empty() {
                widgets::empty_state(ui, "No volumes", "No mounted volume could be read.");
            } else {
                widgets::table_header(
                    ui,
                    &[
                        ("DEVICE", 150.0),
                        ("MOUNT", 130.0),
                        ("FILESYSTEM", 100.0),
                        ("TYPE", 90.0),
                        ("CAPACITY", 110.0),
                        ("FREE", 110.0),
                    ],
                );
                for disk in &hardware.disks {
                    ui.horizontal(|ui| {
                        widgets::cell(ui, 150.0, disk.device.clone(), true, TEXT);
                        widgets::cell(
                            ui,
                            130.0,
                            disk.mount_point.clone().unwrap_or_else(|| "—".into()),
                            true,
                            MUTED,
                        );
                        widgets::cell(
                            ui,
                            100.0,
                            disk.fs_type.clone().unwrap_or_else(|| "—".into()),
                            true,
                            MUTED,
                        );
                        let media_color = if disk.media.is_mechanical() {
                            WARN
                        } else {
                            MUTED
                        };
                        widgets::cell(ui, 90.0, disk.media.label(), true, media_color);
                        widgets::cell(ui, 110.0, fmt::bytes(disk.total_bytes), true, TEXT);
                        widgets::cell(
                            ui,
                            110.0,
                            fmt::bytes(disk.free_bytes),
                            true,
                            if disk.free_fraction() < 0.1 {
                                DANGER
                            } else {
                                MUTED
                            },
                        );
                        if disk.is_system {
                            widgets::chip(ui, "SYSTEM", ACCENT);
                        }
                    });
                    ui.add_space(3.0);
                }
            }
        });
        ui.add_space(12.0);

        widgets::section(
            ui,
            "Detected limitations",
            Some("Factual findings, ordered by severity"),
            |ui| {
                if hardware.limitations.is_empty() {
                    widgets::empty_state(
                        ui,
                        "Nothing detected",
                        "No limitation rule matched this hardware.",
                    );
                }
                for finding in &hardware.limitations {
                    let color = severity_color(finding.severity);
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.0, color);
                        ui.label(body(finding.title.clone()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(finding.severity.label())
                                    .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                                    .size(9.5)
                                    .color(color),
                            );
                        });
                    });
                    ui.label(muted(finding.detail.clone()));
                    ui.add_space(6.0);
                }
            },
        );
        ui.add_space(12.0);

        widgets::section(ui, "Platform capabilities", None, |ui| {
            let capabilities = &hardware.capabilities;
            let rows = [
                (
                    "Graphics detection",
                    capabilities.gpu_detection,
                    "Adapter enumeration",
                ),
                (
                    "SMART / disk health",
                    capabilities.smart_health,
                    "Requires privileged access",
                ),
                (
                    "Startup management",
                    capabilities.startup_management,
                    "User-level autostart only",
                ),
                (
                    "Game detection",
                    capabilities.game_detection,
                    "Steam libraries and desktop entries",
                ),
                (
                    "Process memory",
                    capabilities.process_memory,
                    "Resident memory per process",
                ),
            ];
            for (name, available, note) in rows {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        rect.center(),
                        3.0,
                        if available { ACCENT } else { FAINT },
                    );
                    ui.add_sized([180.0, 18.0], egui::Label::new(body(name)));
                    widgets::chip(
                        ui,
                        if available {
                            "AVAILABLE"
                        } else {
                            "UNAVAILABLE"
                        },
                        if available { ACCENT } else { FAINT },
                    );
                    ui.label(small(note));
                });
            }
        });
        ui.add_space(8.0);
        if !hardware.warnings.is_empty() {
            widgets::section(ui, "Detection warnings", None, |ui| {
                for warning in &hardware.warnings {
                    ui.label(muted(format!("• {warning}")));
                }
            });
        }
    }
}
