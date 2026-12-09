//! The interface is exercised headlessly: egui runs its real layout pass and
//! tessellation for every page, so layout panics and missing labels are caught
//! on machines without a display server.

use vytron_core::Vytron;

#[test]
fn every_page_renders_headlessly() {
    // Keep the render pass fully offline: the library page must not download.
    std::env::set_var("VYTRON_LIBRARY_OFFLINE", "1");
    let dir = std::env::temp_dir().join(format!("vytron-ui-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let state = Vytron::bootstrap(Some(dir.clone())).expect("bootstrap must succeed");

    let stats = vytron_desktop::headless_render_all_pages(state, 2).expect("render all pages");

    assert_eq!(stats.frames, 22, "11 pages x 2 frames");
    assert!(
        stats.vertices > 5_000,
        "expected real geometry, got {} vertices",
        stats.vertices
    );
    for expected in [
        "VYTRON",
        "Overview",
        "System Monitor",
        "Hardware",
        "Optimization",
        "Tweak Library",
        "Gaming",
        "Benchmarks",
        "Storage",
        "Reports",
        "Settings",
        "About VYTRON",
    ] {
        assert!(
            stats.text.contains(expected),
            "UI never painted the label {expected:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
