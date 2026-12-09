//! Application shell: navigation, background work and cross-page dialogs.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Frame, Margin, Vec2};
use vytron_benchmark::{BenchmarkRun, Comparison};
use vytron_common::model::DiskHealth;
use vytron_core::{ExtendedScan, Vytron};
use vytron_storage::{ScanOptions, ScanReport};

use crate::theme::*;
use crate::widgets;

/// Sidebar destinations, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Monitor,
    Hardware,
    Optimization,
    Library,
    Gaming,
    Benchmarks,
    Storage,
    Reports,
    Settings,
    About,
}

impl Page {
    pub const ALL: [Page; 11] = [
        Page::Overview,
        Page::Monitor,
        Page::Hardware,
        Page::Optimization,
        Page::Library,
        Page::Gaming,
        Page::Benchmarks,
        Page::Storage,
        Page::Reports,
        Page::Settings,
        Page::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Monitor => "System Monitor",
            Page::Hardware => "Hardware",
            Page::Optimization => "Optimization",
            Page::Library => "Tweak Library",
            Page::Gaming => "Gaming",
            Page::Benchmarks => "Benchmarks",
            Page::Storage => "Storage",
            Page::Reports => "Reports",
            Page::Settings => "Settings",
            Page::About => "About VYTRON",
        }
    }

    /// Stable identifier used to restore the last page from settings.
    pub fn slug(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::Monitor => "monitor",
            Page::Hardware => "hardware",
            Page::Optimization => "optimization",
            Page::Library => "library",
            Page::Gaming => "gaming",
            Page::Benchmarks => "benchmarks",
            Page::Storage => "storage",
            Page::Reports => "reports",
            Page::Settings => "settings",
            Page::About => "about",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.slug() == slug)
    }
}

/// Process table ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    Cpu,
    Memory,
    Name,
}

struct Toast {
    message: String,
    error: bool,
    created: Instant,
}

/// The eframe application.
pub struct App {
    pub(crate) state: Vytron,
    pub(crate) page: Page,
    toast: Option<Toast>,
    pub(crate) pending_startup: Option<(usize, bool)>,
    pub(crate) process_query: String,
    pub(crate) process_sort: ProcessSort,
    pub(crate) paused: bool,
    pub(crate) selected_game: Option<usize>,
    pub(crate) scan_root: Option<PathBuf>,
    pub(crate) scan_options: ScanOptions,
    pub(crate) storage_scan: Option<ScanReport>,
    pub(crate) storage_error: Option<String>,
    scan_rx: Option<Receiver<Result<ScanReport, String>>>,
    extended_rx: Option<Receiver<ExtendedScan>>,
    /// Device health is read from sysfs/IOCTLs; cached so it is not re-read on
    /// every repaint.
    pub(crate) storage_health_cache: Option<Vec<DiskHealth>>,
    benchmark_rx: Option<Receiver<BenchmarkRun>>,
    pub(crate) benchmark_busy: bool,
    pub(crate) last_comparison: Vec<Comparison>,
    pub(crate) report_preview: Option<String>,
    pub(crate) exported: Option<PathBuf>,
    pub(crate) show_all_startup: bool,
    /// Approved tweaks fetched from the VYTRON LABS library.
    pub(crate) library: crate::pages::library::LibraryView,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, state: Vytron) -> Self {
        crate::theme::install(&cc.egui_ctx);
        Self::from_state(state)
    }

    fn from_state(state: Vytron) -> Self {
        let page = Page::from_slug(&state.settings.last_page).unwrap_or(Page::Overview);
        let scan_root = state.suggested_scan_roots().into_iter().next();
        // Startup analysis and game discovery run against the disk, not against
        // the UI: fill them in from a worker thread after the window is up.
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(vytron_core::scan_extended());
        });
        Self {
            state,
            page,
            toast: None,
            pending_startup: None,
            process_query: String::new(),
            process_sort: ProcessSort::Cpu,
            paused: false,
            selected_game: None,
            scan_root,
            scan_options: ScanOptions::default(),
            storage_scan: None,
            storage_error: None,
            scan_rx: None,
            extended_rx: Some(rx),
            storage_health_cache: None,
            benchmark_rx: None,
            benchmark_busy: false,
            last_comparison: Vec::new(),
            report_preview: None,
            exported: None,
            show_all_startup: true,
            library: crate::pages::library::LibraryView::default(),
        }
    }

    /// Construct without an eframe creation context (used by the render tests).
    pub(crate) fn new_headless(state: Vytron) -> Self {
        Self::from_state(state)
    }

    // ---- feedback --------------------------------------------------------

    pub(crate) fn toast_ok(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            message: message.into(),
            error: false,
            created: Instant::now(),
        });
    }

    pub(crate) fn toast_err(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            message: message.into(),
            error: true,
            created: Instant::now(),
        });
    }

    pub(crate) fn navigate(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.state.settings.last_page = page.slug().to_string();
        // Best effort: a failed settings write must not block navigation.
        let _ = self.state.save_settings();
    }

    // ---- background work -------------------------------------------------

    pub(crate) fn start_benchmark(&mut self) {
        if self.benchmark_busy {
            return;
        }
        let fingerprint = self.state.hardware.fingerprint();
        let (tx, rx) = mpsc::channel();
        self.benchmark_rx = Some(rx);
        self.benchmark_busy = true;
        std::thread::spawn(move || {
            let run = vytron_benchmark::run_all(&fingerprint);
            let _ = tx.send(run);
        });
    }

    pub(crate) fn start_storage_scan(&mut self) {
        let Some(root) = self.scan_root.clone() else {
            self.storage_error = Some("Choose a folder to analyse first.".to_string());
            return;
        };
        if self.scan_rx.is_some() {
            self.toast_ok("A scan is already running.");
            return;
        }
        let options = self.scan_options.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_rx = Some(rx);
        self.storage_error = None;
        self.storage_scan = None;
        std::thread::spawn(move || {
            let result = vytron_storage::scan(&root, &options).map_err(|e| e.user_message());
            let _ = tx.send(result);
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        self.poll_library();

        if let Some(rx) = self.extended_rx.take() {
            match rx.try_recv() {
                Ok(scan) => self.state.apply_extended(scan),
                Err(TryRecvError::Empty) => self.extended_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
        }

        if let Some(rx) = self.benchmark_rx.take() {
            match rx.try_recv() {
                Ok(run) => {
                    self.benchmark_busy = false;
                    match self.state.store_benchmark(run.clone()) {
                        Ok(()) => {
                            self.last_comparison = self.state.compare_with_previous(&run);
                            self.toast_ok("Benchmark complete — results saved locally.");
                        }
                        Err(error) => self.toast_err(error.user_message()),
                    }
                }
                Err(TryRecvError::Empty) => self.benchmark_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.benchmark_busy = false;
                    self.toast_err("The benchmark worker stopped unexpectedly.");
                }
            }
        }

        if let Some(rx) = self.scan_rx.take() {
            match rx.try_recv() {
                Ok(Ok(report)) => {
                    let scanned = report.total_bytes;
                    self.storage_scan = Some(report);
                    self.toast_ok(format!(
                        "Scan finished: {} in {} ms.",
                        vytron_common::fmt::bytes(scanned),
                        self.storage_scan
                            .as_ref()
                            .map(|r| r.elapsed_ms)
                            .unwrap_or(0)
                    ));
                }
                Ok(Err(message)) => {
                    self.storage_error = Some(message.clone());
                    self.toast_err(message);
                }
                Err(TryRecvError::Empty) => self.scan_rx = Some(rx),
                Err(TryRecvError::Disconnected) => {
                    self.storage_error = Some("The scan worker stopped unexpectedly.".to_string())
                }
            }
        }
        let _ = ctx;
    }

    // ---- shell -----------------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            widgets::logo(ui, 30.0);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(
                    RichTextHeading::new("VYTRON")
                        .family(egui::FontFamily::Name(FAMILY_HEADING_BOLD.into()))
                        .size(17.0)
                        .color(TEXT),
                );
                ui.label(
                    RichTextHeading::new("LABS")
                        .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                        .size(8.5)
                        .color(FAINT),
                );
            });
        });
        ui.add_space(22.0);

        let startup_badge = self
            .state
            .startup_entries
            .iter()
            .filter(|entry| entry.raw.enabled && entry.manageable())
            .count();
        let games_badge = self.state.games.len();

        egui::ScrollArea::vertical()
            .id_salt("nav-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                for page in Page::ALL {
                    let badge = match page {
                        Page::Optimization if startup_badge > 0 => Some(startup_badge),
                        Page::Library if !self.library.items.is_empty() => {
                            Some(self.library.items.len())
                        }
                        Page::Gaming if games_badge > 0 => Some(games_badge),
                        _ => None,
                    };
                    let label = format!("  {}", page.title());
                    if widgets::nav_item(ui, &label, self.page == page, badge) {
                        self.navigate(page);
                    }
                    ui.add_space(1.0);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    widgets::divider(ui);
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    let (color, text) = if self.paused {
                        (WARN, "MONITORING PAUSED")
                    } else {
                        (ACCENT, "MONITORING LIVE")
                    };
                    let (rect, _) =
                        ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, color);
                    ui.add_space(2.0);
                    ui.label(
                        RichTextHeading::new(text)
                            .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                            .size(9.5)
                            .color(color),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(
                        RichTextHeading::new(format!(
                            "{} · {} ms",
                            vytron_common::APP_VERSION,
                            self.state.settings.refresh_interval_ms
                        ))
                        .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                        .size(9.5)
                        .color(FAINT),
                    );
                });
                ui.add_space(16.0);
            });
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(20.0);
        egui::ScrollArea::vertical()
            .id_salt("page-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 24.0).max(320.0));
                        match self.page {
                            Page::Overview => self.page_overview(ui),
                            Page::Monitor => self.page_monitor(ui),
                            Page::Hardware => self.page_hardware(ui),
                            Page::Optimization => self.page_optimization(ui),
                            Page::Library => self.page_library(ui),
                            Page::Gaming => self.page_gaming(ui),
                            Page::Benchmarks => self.page_benchmarks(ui),
                            Page::Storage => self.page_storage(ui),
                            Page::Reports => self.page_reports(ui),
                            Page::Settings => self.page_settings(ui),
                            Page::About => self.page_about(ui),
                        }
                    });
                });
                ui.add_space(28.0);
            });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((index, enable)) = self.pending_startup else {
            return;
        };
        let Some(entry) = self.state.startup_entries.get(index) else {
            self.pending_startup = None;
            return;
        };
        let name = entry.raw.name.clone();
        let explanation = entry.explanation.clone();
        let category = entry.category.label();
        let impact = entry.impact.label();
        let mut decision: Option<bool> = None;

        egui::Window::new("Confirm startup change")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, 0.0))
            .default_width(460.0)
            .frame(
                Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, BORDER_STRONG))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.label(heading(if enable {
                    "Enable at login?"
                } else {
                    "Disable at login?"
                }));
                ui.add_space(8.0);
                ui.label(body(format!(
                    "{name}  ·  {category}  ·  {impact} impact estimate"
                )));
                ui.add_space(8.0);
                ui.label(muted(explanation));
                ui.add_space(10.0);
                ui.label(
                    RichTextHeading::new(
                        "The change is applied to your user autostart only and recorded in \
                         VYTRON's change journal, so it can be undone later.",
                    )
                    .size(11.5)
                    .color(FAINT),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if widgets::secondary_button(ui, "Cancel").clicked() {
                        decision = Some(false);
                    }
                    if widgets::primary_button(ui, if enable { "Enable" } else { "Disable" })
                        .clicked()
                    {
                        decision = Some(true);
                    }
                });
            });

        match decision {
            Some(true) => {
                self.pending_startup = None;
                match self.state.set_startup_enabled(index, enable) {
                    Ok(description) => self.toast_ok(format!("{description}.")),
                    Err(error) => self.toast_err(error.user_message()),
                }
            }
            Some(false) => self.pending_startup = None,
            None => {}
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else { return };
        if toast.created.elapsed() > Duration::from_secs(7) {
            self.toast = None;
            return;
        }
        let age = toast.created.elapsed().as_secs_f32();
        let alpha = if age < 6.0 {
            1.0
        } else {
            (7.0 - age).clamp(0.0, 1.0)
        };
        let color = if toast.error { DANGER } else { ACCENT };
        let message = toast.message.clone();
        egui::Area::new(egui::Id::unique("vytron-toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, color.gamma_multiply(alpha)))
                    .corner_radius(egui::CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(
                            RichTextHeading::new(message)
                                .size(12.0)
                                .color(TEXT.gamma_multiply(alpha)),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(300));
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);

        // A minimised window still receives repaint requests. Sampling a hidden
        // window buys nothing, so back off to one tick every five seconds until
        // the user returns.
        let minimised = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        if minimised {
            ctx.request_repaint_after(Duration::from_secs(5));
            return;
        }

        if !self.paused {
            // Only the monitor page renders the process table; elsewhere a
            // shallow sample (CPU + memory counters) is enough.
            let needs_processes = self.page == Page::Monitor;
            self.state.monitor.poll_processes(needs_processes);
        }
        ctx.request_repaint_after(Duration::from_millis(
            self.state.settings.refresh_interval_ms.clamp(500, 10_000),
        ));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [9.0 / 255.0, 12.0 / 255.0, 15.0 / 255.0, 1.0]
    }
}

impl App {
    /// Draw the whole application into `ui`. Kept separate from the `eframe::App`
    /// implementation so the interface can be rendered headlessly in tests.
    pub(crate) fn render(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("vytron-sidebar")
            .exact_size(226.0)
            .resizable(false)
            .show_separator_line(true)
            .frame(Frame::new().fill(BG).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.set_width(226.0);
                self.sidebar(ui);
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                self.body(ui);
            });

        // A hairline separating navigation from content.
        let ctx = ui.ctx().clone();
        self.confirm_dialog(&ctx);
        self.show_toast(&ctx);
    }
}

use egui::RichText as RichTextHeading;
