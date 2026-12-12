//! Custom controls that replace the default egui sliders, checkboxes and selectable labels.
use std::ops::RangeInclusive;

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::app::theme::*;

/// Small spaced-out heading such as "COLOR" or "PARAMETERS".
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(FontId::new(10.5, semibold()))
            .extra_letter_spacing(1.0)
            .color(LABEL),
    );
}

/// Label and value on one line, thin full-width track underneath.
/// Drag or click to set; arrow keys step when focused.
pub fn param_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    format: impl Fn(f32) -> String,
) -> Response {
    let (min, max) = (*range.start(), *range.end());
    let width = ui.available_width().max(40.0);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click_and_drag());
    let track = Rect::from_min_size(
        pos2(rect.left() + 6.0, rect.bottom() - 9.0),
        vec2((width - 12.0).max(12.0), 4.0),
    );

    let old = *value;
    if let Some(p) = response.interact_pointer_pos() {
        response.request_focus();
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *value = min + t * (max - min);
    }
    if response.has_focus() {
        // Keep left/right for the slider instead of moving focus to a neighbour.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let dir = ui.input(|i| {
            i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32
        });
        *value += dir * step;
    }
    if *value != old {
        *value = ((*value / step).round() * step).clamp(min, max);
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), *value as f64, label));

    let span = (max - min).max(1e-6);
    let t = ((*value - min) / span).clamp(0.0, 1.0);
    let knob = pos2(track.left() + t * track.width(), track.center().y);
    let p = ui.painter();
    p.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(12.0),
        TEXT_2,
    );
    p.text(
        rect.right_top(),
        Align2::RIGHT_TOP,
        format(*value),
        FontId::monospace(11.0),
        TEXT,
    );
    p.rect_filled(track, 2.0, LINE_STRONG);
    p.rect_filled(
        Rect::from_min_max(track.min, pos2(knob.x, track.bottom())),
        2.0,
        TEXT,
    );
    p.circle_filled(knob, 6.0, TEXT);
    p.circle_stroke(knob, 6.5, Stroke::new(1.5, PANEL));
    if response.has_focus() {
        p.circle_stroke(knob, 9.0, Stroke::new(1.5, LIVE));
    }
    response
}

/// On/off switch, 36 x 20.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label)
    });
    let t = ui.ctx().animate_bool(response.id, *on);
    let p = ui.painter();
    p.rect_filled(rect, 10.0, if *on { POWER_ON } else { LINE_STRONG });
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    p.circle_filled(pos2(x, rect.center().y), 7.0, Color32::WHITE);
    if response.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            12.0,
            Stroke::new(1.5, LIVE),
            StrokeKind::Outside,
        );
    }
    response
}

/// Joined equal-width buttons (colour mode, audio source, tempo mode).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, items: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(BG)
        .stroke(Stroke::new(1.0, LINE_STRONG))
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let n = items.len().max(1) as f32;
            let w = ((ui.available_width() - 2.0 * (n - 1.0)) / n).max(24.0);
            ui.horizontal(|ui| {
                for &(value, label) in items {
                    let selected = *current == value;
                    let text = egui::RichText::new(label)
                        .size(11.5)
                        .color(if selected { TEXT } else { MUTED });
                    let button = egui::Button::new(text)
                        .fill(if selected { SELECTED } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(6);
                    if ui.add_sized(vec2(w, 24.0), button).clicked() && !selected {
                        *current = value;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Bordered card used by the reactor, voice and response panels.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::symmetric(14, 11))
}

/// Compact pill badge with optional leading status dot.
pub fn badge(ui: &mut Ui, dot: Option<Color32>, text: &str, fill: Color32, line: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, line))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if let Some(dot_col) = dot {
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0, dot_col);
                }
                ui.label(
                    egui::RichText::new(text)
                        .font(FontId::new(11.0, semibold()))
                        .color(fg),
                );
            });
        });
}

pub fn truncate_text(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", collected.trim_end())
    } else {
        collected
    }
}
