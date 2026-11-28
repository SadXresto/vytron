//! VYTRON desktop entry point.

// Release builds on Windows are GUI applications: without this, launching from
// Explorer would also open a console window. Debug builds keep the console so
// that panics and `RUST_BACKTRACE` output remain visible during development.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([940.0, 620.0])
            .with_title("VYTRON"),
        ..Default::default()
    };
    let mut state = vytron_core::Vytron::bootstrap(None)
        .map_err(|error| eframe::Error::AppCreation(Box::new(error)))?;
    eframe::run_native(
        "VYTRON",
        options,
        Box::new(move |cc| {
            let _ = &mut state;
            Ok(Box::new(vytron_desktop::App::new(cc, state)))
        }),
    )
}
