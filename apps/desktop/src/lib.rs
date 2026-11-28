//! VYTRON desktop UI.
//!
//! The interface is a pure renderer over [`vytron_core::Vytron`]: every number
//! shown comes from a real measurement, and every control performs a real
//! action. Nothing is a placeholder.

#![forbid(unsafe_code)]

mod app;
mod pages;
mod theme;
mod widgets;

pub use app::App;

/// Outcome of a headless render pass, used by the interface tests.
#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    /// Frames rendered.
    pub frames: usize,
    /// Tessellated vertices, proving shapes were actually produced.
    pub vertices: usize,
    /// Every string painted during the pass.
    pub text: String,
}

/// Render every page without a window.
///
/// This is how the interface is verified in CI and in environments with no
/// display server: egui runs its real layout and tessellation, so panics,
/// invalid layout state and missing labels are caught even though no pixels are
/// presented here.
pub fn headless_render_all_pages(
    state: vytron_core::Vytron,
    frames_per_page: usize,
) -> Result<RenderStats, String> {
    use eframe::egui;
    use eframe::epaint::Primitive;

    let ctx = egui::Context::default();
    theme::install(&ctx);
    let mut app = App::new_headless(state);
    let mut stats = RenderStats::default();

    for page in app::Page::ALL {
        app.navigate(page);
        for _ in 0..frames_per_page.max(1) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180.0, 760.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render(ui));
            for clipped in &output.shapes {
                collect_text(&clipped.shape, &mut stats.text);
            }
            for primitive in ctx.tessellate(output.shapes, 1.0) {
                if let Primitive::Mesh(mesh) = primitive.primitive {
                    stats.vertices += mesh.vertices.len();
                }
            }
            // There is no renderer here, so acknowledge the texture updates that
            // a real backend would upload. Dropping them unapplied trips a debug
            // assertion inside epaint.
            output.textures_delta.clear();
            stats.frames += 1;
        }
    }

    Ok(stats)
}

fn collect_text(shape: &eframe::egui::Shape, out: &mut String) {
    use eframe::egui::Shape;
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect_text(shape, out);
            }
        }
        _ => {}
    }
}
