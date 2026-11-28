//! Benchmarks: real local workloads with historical comparison.

use eframe::egui::{self, RichText};
use vytron_common::{fmt, time};

use crate::app::App;
use crate::theme::*;
use crate::widgets;

impl App {
    pub(crate) fn page_benchmarks(&mut self, ui: &mut egui::Ui) {
        let mut run = false;
        widgets::page_header(
            ui,
            "Benchmarks",
            "Deterministic workloads measured on this machine — no synthetic scores",
            |ui| {
                if self.benchmark_busy {
                    ui.label(small("running…"));
                } else if widgets::primary_button(ui, "Run benchmark").clicked() {
                    run = true;
                }
            },
        );
        if run {
            self.start_benchmark();
            self.toast_ok("Benchmark running in the background.");
        }

        widgets::card(ui, |ui| {
            ui.label(muted(
                "VYTRON measures its own integer, floating point, memory and multi-core workloads. \
                 Scores are only comparable with other runs on this same machine. No FPS or \
                 graphics performance is measured or claimed.",
            ));
        });
        ui.add_space(12.0);

        let latest = self.state.benchmarks.first().cloned();
        let history = self.state.benchmarks.clone();

        widgets::section(
            ui,
            "Latest run",
            latest
                .as_ref()
                .map(|run| time::format_unix(run.started_at))
                .as_deref(),
            |ui| {
                let Some(run) = &latest else {
                    widgets::empty_state(
                        ui,
                        "No benchmark recorded yet",
                        "Run a benchmark to create the first local measurement.",
                    );
                    return;
                };
                widgets::table_header(
                    ui,
                    &[
                        ("WORKLOAD", 250.0),
                        ("SCORE", 120.0),
                        ("UNIT", 90.0),
                        ("DURATION", 110.0),
                        ("THREADS", 90.0),
                    ],
                );
                for sample in &run.samples {
                    ui.horizontal(|ui| {
                        widgets::cell(ui, 250.0, sample.kind.label(), false, TEXT);
                        match &sample.unsupported {
                            Some(reason) => {
                                widgets::cell(ui, 120.0, "—", true, FAINT);
                                widgets::cell(ui, 90.0, "—", true, FAINT);
                                widgets::cell(ui, 110.0, "—", true, FAINT);
                                widgets::cell(ui, 90.0, "—", true, FAINT);
                                ui.label(
                                    RichText::new(fmt::truncate(reason, 70))
                                        .size(11.0)
                                        .color(WARN),
                                );
                            }
                            None => {
                                widgets::cell(
                                    ui,
                                    120.0,
                                    format!("{:.2}", sample.score),
                                    true,
                                    ACCENT,
                                );
                                widgets::cell(ui, 90.0, sample.unit.clone(), true, MUTED);
                                widgets::cell(
                                    ui,
                                    110.0,
                                    format!("{} ms", sample.duration_ms),
                                    true,
                                    MUTED,
                                );
                                widgets::cell(ui, 90.0, sample.threads.to_string(), true, MUTED);
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                ui.label(small(format!(
                    "Total run time: {} ms · machine fingerprint {}",
                    run.duration_ms, run.fingerprint
                )));
                for note in &run.notes {
                    ui.label(small(note.clone()));
                }

                if !self.last_comparison.is_empty() {
                    ui.add_space(10.0);
                    ui.label(label("CHANGE VS PREVIOUS RUN"));
                    ui.add_space(4.0);
                    for comparison in &self.last_comparison {
                        let color = if comparison.change_percent > 3.0 {
                            ACCENT
                        } else if comparison.change_percent < -3.0 {
                            WARN
                        } else {
                            MUTED
                        };
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [230.0, 18.0],
                                egui::Label::new(body(comparison.kind.label())),
                            );
                            ui.label(
                                RichText::new(format!("{:+.1}%", comparison.change_percent))
                                    .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                                    .size(12.0)
                                    .color(color),
                            );
                            ui.label(small(format!(
                                "{} → {}",
                                fmt::truncate(&format!("{:.2}", comparison.previous), 12),
                                fmt::truncate(&format!("{:.2}", comparison.current), 12)
                            )));
                        });
                    }
                    ui.add_space(4.0);
                    ui.label(small(
                        "Small differences between runs are normal on shared and thermally limited \
                         hardware. Treat changes under ~3% as noise.",
                    ));
                }
            },
        );
        ui.add_space(12.0);

        widgets::section(
            ui,
            "History",
            Some("Stored locally in VYTRON's SQLite database"),
            |ui| {
                if history.is_empty() {
                    widgets::empty_state(ui, "No history", "Completed runs appear here.");
                } else {
                    widgets::table_header(
                        ui,
                        &[
                            ("DATE", 190.0),
                            ("INTEGER", 110.0),
                            ("FLOAT", 110.0),
                            ("MEMORY", 110.0),
                            ("DURATION", 110.0),
                        ],
                    );
                    for run in history.iter().take(10) {
                        ui.horizontal(|ui| {
                            widgets::cell(
                                ui,
                                190.0,
                                time::format_unix(run.started_at),
                                true,
                                MUTED,
                            );
                            for kind in [
                                vytron_benchmark::BenchKind::IntegerMath,
                                vytron_benchmark::BenchKind::FloatingPoint,
                                vytron_benchmark::BenchKind::MemoryBandwidth,
                            ] {
                                let text = run
                                    .sample(kind)
                                    .filter(|sample| sample.unsupported.is_none())
                                    .map(|sample| format!("{:.2}", sample.score))
                                    .unwrap_or_else(|| "—".into());
                                widgets::cell(ui, 110.0, text, true, TEXT);
                            }
                            widgets::cell(
                                ui,
                                110.0,
                                format!("{} ms", run.duration_ms),
                                true,
                                MUTED,
                            );
                        });
                    }
                }
            },
        );
        ui.add_space(12.0);
        ui.label(small(
            "Benchmarks run on a worker thread so the interface stays responsive. Results include \
             the workload duration so slow machines are visible rather than averaged away.",
        ));
    }
}
