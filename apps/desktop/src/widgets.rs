//! Reusable interface building blocks.
//!
//! Every widget paints directly with the brand palette, so the look stays
//! consistent across pages without pulling in an icon or theme dependency.

use std::collections::VecDeque;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Response, Sense, Stroke, Ui, Vec2,
};

use crate::theme::*;

/// Rounded content card.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, add)
        .inner
}

/// Card with a heading and optional subtitle.
pub fn section(ui: &mut Ui, title: &str, subtitle: Option<&str>, add: impl FnOnce(&mut Ui)) {
    card(ui, |ui| {
        ui.label(subheading(title));
        if let Some(subtitle) = subtitle {
            ui.add_space(2.0);
            ui.label(muted(subtitle));
        }
        ui.add_space(10.0);
        add(ui);
    });
}

/// Page title block with optional right-aligned actions.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, actions: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(heading(title));
            ui.add_space(2.0);
            ui.label(muted(subtitle));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), actions);
    });
    ui.add_space(14.0);
}

/// Metric tile.
pub fn stat(ui: &mut Ui, label_text: &str, value_text: &str, detail: &str, accent: Color32) {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_height(78.0);
            ui.vertical(|ui| {
                ui.label(label(label_text));
                ui.add_space(6.0);
                ui.label(value(value_text, accent));
                ui.add_space(4.0);
                ui.label(small(detail));
            });
        });
}

/// Horizontal usage meter.
pub fn meter(ui: &mut Ui, fraction: f32, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), SURFACE_ALT);
    let filled = (fraction.clamp(0.0, 1.0) * rect.width()).max(0.0);
    if filled > 0.5 {
        let bar = egui::Rect::from_min_size(rect.min, Vec2::new(filled, rect.height()));
        painter.rect_filled(bar, CornerRadius::same(3), color);
    }
}

/// Line chart with a soft gradient fill.
pub fn sparkline(ui: &mut Ui, history: &VecDeque<f32>, color: Color32, height: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), SURFACE_ALT);

    // Baseline grid.
    for step in 1..4 {
        let y = rect.top() + rect.height() * step as f32 / 4.0;
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0, Color32::from_rgb(0x22, 0x2A, 0x32)),
        );
    }
    if history.len() < 2 {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "collecting samples…",
            font_mono(11.0),
            FAINT,
        );
        return;
    }
    let step = rect.width() / (history.len().max(2) - 1) as f32;
    let points: Vec<egui::Pos2> = history
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let clamped = (value.clamp(0.0, 100.0)) / 100.0;
            egui::pos2(
                rect.left() + step * index as f32,
                rect.bottom() - rect.height() * clamped * 0.92 - 2.0,
            )
        })
        .collect();

    // Fill under the curve.
    let mut fill = points.clone();
    fill.push(egui::pos2(rect.right(), rect.bottom()));
    fill.push(egui::pos2(rect.left(), rect.bottom()));
    painter.add(egui::Shape::convex_polygon(
        fill,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::line(points, Stroke::new(1.6, color)));
}

/// Small coloured chip.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            26,
        ))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 90),
        ))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                RichTextLike::new(text)
                    .family(egui::FontFamily::Name(FAMILY_MONO.into()))
                    .size(10.5)
                    .color(color),
            );
        });
}

// Alias to keep the chip implementation readable.
use egui::RichText as RichTextLike;

/// Key/value row with a mono value.
pub fn key_value(ui: &mut Ui, key: &str, value_text: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [150.0, 18.0],
            egui::Label::new(muted(key).size(12.0)).halign(Align::LEFT),
        );
        ui.label(mono(value_text));
    });
}

/// Centered empty state.
pub fn empty_state(ui: &mut Ui, title: &str, body_text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(14.0);
        ui.label(subheading(title));
        ui.add_space(4.0);
        ui.label(muted(body_text));
        ui.add_space(14.0);
    });
}

fn button_frame(color: Color32, filled: bool) -> Frame {
    let fill = if filled {
        color
    } else {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 20)
    };
    let stroke = if filled {
        Stroke::NONE
    } else {
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110),
        )
    };
    Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(12, 6))
}

/// Accent-filled primary button.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let color = ACCENT;
    let response = button_frame(color, true)
        .show(ui, |ui| {
            ui.label(
                RichTextLike::new(text)
                    .size(12.5)
                    .family(egui::FontFamily::Name(FAMILY_HEADING.into()))
                    .color(Color32::from_rgb(0x08, 0x14, 0x0E)),
            );
        })
        .response;
    response.interact(Sense::click())
}

/// Outlined secondary button.
pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    secondary_button_colored(ui, text, BLUE)
}

/// Outlined button in a chosen accent colour.
pub fn secondary_button_colored(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let response = button_frame(color, false)
        .show(ui, |ui| {
            ui.label(
                RichTextLike::new(text)
                    .size(12.5)
                    .family(egui::FontFamily::Name(FAMILY_HEADING.into()))
                    .color(color),
            );
        })
        .response;
    response.interact(Sense::click())
}

/// Compact text-only action, used inside tables.
pub fn inline_action(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.add(
        egui::Button::new(RichTextLike::new(text).size(11.5).color(color))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::new(0.0, 20.0)),
    )
}

/// Table header row.
pub fn table_header(ui: &mut Ui, columns: &[(&str, f32)]) {
    ui.horizontal(|ui| {
        for (name, width) in columns {
            ui.add_sized(
                [*width, 16.0],
                egui::Label::new(label(*name)).halign(Align::LEFT),
            );
        }
    });
    ui.add_space(2.0);
    ui.separator();
}

/// Table cell sized to a fixed column width.
pub fn cell(ui: &mut Ui, width: f32, text: impl Into<String>, mono_font: bool, color: Color32) {
    let rich = if mono_font {
        RichTextLike::new(text.into())
            .family(egui::FontFamily::Name(FAMILY_MONO.into()))
            .size(12.0)
            .color(color)
    } else {
        RichTextLike::new(text.into()).size(12.5).color(color)
    };
    ui.add_sized(
        [width, 18.0],
        egui::Label::new(rich).truncate().halign(Align::LEFT),
    );
}

/// A slim divider.
pub fn divider(ui: &mut Ui) {
    ui.add_space(6.0);
    Frame::new()
        .fill(BORDER)
        .inner_margin(Margin::symmetric(0, 0))
        .show(ui, |ui| {
            ui.set_height(1.0);
            ui.set_width(ui.available_width());
        });
    ui.add_space(6.0);
}

/// Sidebar navigation item. Returns true when clicked.
pub fn nav_item(ui: &mut Ui, name: &str, active: bool, badge: Option<usize>) -> bool {
    let height = 34.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter();

    if active {
        painter.rect_filled(rect, CornerRadius::same(7), SURFACE);
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.top() + 7.0),
            Vec2::new(2.0, rect.height() - 14.0),
        );
        painter.rect_filled(bar, CornerRadius::same(1), ACCENT);
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(7), SURFACE.gamma_multiply(0.7));
    }

    let color = if active {
        TEXT
    } else if response.hovered() {
        TEXT.gamma_multiply(0.9)
    } else {
        MUTED
    };
    painter.text(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::new(13.0, egui::FontFamily::Name(FAMILY_HEADING.into())),
        color,
    );
    if let Some(count) = badge {
        let text = count.to_string();
        painter.text(
            egui::pos2(rect.right() - 14.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            text,
            font_mono(10.5),
            if active { ACCENT } else { FAINT },
        );
    }
    response.clicked()
}

/// Draw the VYTRON monogram.
pub fn logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((size * 0.28) as u8), SURFACE_ALT);
    let left = rect.left() + size * 0.26;
    let right = rect.right() - size * 0.26;
    let top = rect.top() + size * 0.24;
    let bottom = rect.bottom() - size * 0.26;
    let mid = rect.center().x;
    painter.line_segment(
        [egui::pos2(left, top), egui::pos2(mid, bottom)],
        Stroke::new(size * 0.13, ACCENT),
    );
    painter.line_segment(
        [egui::pos2(right, top), egui::pos2(mid, bottom)],
        Stroke::new(size * 0.13, BLUE),
    );
}

/// Themed single-line text input.
pub fn search_box(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> bool {
    ui.add_sized(
        [width, 24.0],
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .text_color(TEXT)
            .font(font_mono(12.0)),
    )
    .changed()
}
