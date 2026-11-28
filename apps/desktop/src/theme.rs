//! Brand palette, typography and egui style setup.

use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke};

// ---- palette -------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x09, 0x0C, 0x0F);
pub const SURFACE: Color32 = Color32::from_rgb(0x15, 0x1B, 0x21);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(0x1B, 0x23, 0x2A);
pub const BORDER: Color32 = Color32::from_rgb(0x22, 0x2A, 0x32);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x2E, 0x38, 0x42);
pub const ACCENT: Color32 = Color32::from_rgb(0x39, 0xD9, 0x8A);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x1E, 0x6B, 0x49);
pub const BLUE: Color32 = Color32::from_rgb(0x54, 0xA8, 0xFF);
pub const TEXT: Color32 = Color32::from_rgb(0xE9, 0xEE, 0xF2);
pub const MUTED: Color32 = Color32::from_rgb(0x92, 0x9D, 0xA8);
pub const FAINT: Color32 = Color32::from_rgb(0x5F, 0x6B, 0x76);
pub const WARN: Color32 = Color32::from_rgb(0xF5, 0xB5, 0x4A);
pub const DANGER: Color32 = Color32::from_rgb(0xEF, 0x6B, 0x6B);

/// Family names registered in [`install`].
pub const FAMILY_HEADING: &str = "vytron-heading";
pub const FAMILY_HEADING_BOLD: &str = "vytron-heading-bold";
pub const FAMILY_MONO: &str = "vytron-mono";

// ---- typography ----------------------------------------------------------

pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(FAMILY_HEADING_BOLD.into()))
        .size(24.0)
        .color(TEXT)
}

pub fn subheading(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(FAMILY_HEADING.into()))
        .size(15.0)
        .color(TEXT)
}

pub fn body(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).color(TEXT)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.5).color(MUTED)
}

pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).size(11.5).color(FAINT)
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(FAMILY_MONO.into()))
        .size(12.0)
        .color(TEXT)
}

pub fn mono_muted(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(FAMILY_MONO.into()))
        .size(11.5)
        .color(MUTED)
}

/// Small uppercase label used above values.
pub fn label(text: impl Into<String>) -> RichText {
    let text: String = text.into();
    RichText::new(text.to_uppercase())
        .family(FontFamily::Name(FAMILY_MONO.into()))
        .size(10.0)
        .color(FAINT)
}

pub fn value(text: impl Into<String>, accent: Color32) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(FAMILY_MONO.into()))
        .size(20.0)
        .color(accent)
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_MONO.into()))
}

// ---- setup ---------------------------------------------------------------

/// Register brand fonts and a dark, technical visual style.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let entries: [(&str, &'static [u8]); 4] = [
        (
            "vytron-inter",
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            "vytron-inter-medium",
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            "vytron-sg",
            include_bytes!("../../../assets/fonts/SpaceGrotesk-Medium.ttf"),
        ),
        (
            "vytron-sg-bold",
            include_bytes!("../../../assets/fonts/SpaceGrotesk-Bold.ttf"),
        ),
    ];
    for (name, bytes) in entries {
        fonts
            .font_data
            .insert(name.to_string(), egui::FontData::from_static(bytes).into());
    }
    fonts.font_data.insert(
        "vytron-jbm".to_string(),
        egui::FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))
        .into(),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "vytron-inter".to_string());
    fonts.families.insert(
        FontFamily::Name(FAMILY_HEADING.into()),
        vec!["vytron-sg".to_string(), "vytron-inter".to_string()],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_HEADING_BOLD.into()),
        vec![
            "vytron-sg-bold".to_string(),
            "vytron-inter-medium".to_string(),
        ],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_MONO.into()),
        vec!["vytron-jbm".to_string(), "vytron-inter".to_string()],
    );
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = SURFACE_ALT;
    visuals.faint_bg_color = SURFACE_ALT;
    visuals.override_text_color = Some(TEXT);
    visuals.hyperlink_color = BLUE;
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.hovered.bg_fill = BORDER;
    visuals.widgets.hovered.weak_bg_fill = BORDER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.window_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.interact_size.y = 24.0;
    ctx.set_global_style(style);
}

/// Accent colour for a severity level.
pub fn severity_color(severity: vytron_common::Severity) -> Color32 {
    use vytron_common::Severity;
    match severity {
        Severity::Info => BLUE,
        Severity::Notice => MUTED,
        Severity::Warning => WARN,
        Severity::Critical => DANGER,
    }
}
