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

fn interact_slider(
    ui: &Ui,
    response: &mut Response,
    track: Rect,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: &str,
) {
    let (min, max) = (*range.start(), *range.end());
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
}

fn paint_slider_track(ui: &Ui, track: Rect, value: f32, range: RangeInclusive<f32>, focused: bool) {
    let (min, max) = (*range.start(), *range.end());
    let span = (max - min).max(1e-6);
    let t = ((value - min) / span).clamp(0.0, 1.0);
    let knob = pos2(track.left() + t * track.width(), track.center().y);
    let p = ui.painter();
    p.rect_filled(track, 2.0, LINE_STRONG);
    p.rect_filled(
        Rect::from_min_max(track.min, pos2(knob.x, track.bottom())),
        2.0,
        TEXT,
    );
    p.circle_filled(knob, 5.5, TEXT);
    p.circle_stroke(knob, 6.0, Stroke::new(1.5, PANEL));
    if focused {
        p.circle_stroke(knob, 8.5, Stroke::new(1.5, LIVE));
    }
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
    let width = ui.available_width().max(40.0);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click_and_drag());
    let track = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.bottom() - 9.0),
        vec2((width - 16.0).max(12.0), 4.0),
    );
    interact_slider(ui, &mut response, track, value, range.clone(), step, label);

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
    paint_slider_track(ui, track, *value, range, response.has_focus());
    response
}

/// Inline single-row slider track matching `param_slider` styling.
pub fn compact_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    width: f32,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width.max(40.0), 20.0), Sense::click_and_drag());
    let track = Rect::from_min_size(
        pos2(rect.left() + 7.0, rect.center().y - 2.0),
        vec2((rect.width() - 14.0).max(12.0), 4.0),
    );
    interact_slider(ui, &mut response, track, value, range.clone(), step, label);
    paint_slider_track(ui, track, *value, range, response.has_focus());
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
            let spacing = 2.0;
            let n = items.len().max(1) as f32;
            let avail = ui.available_width();
            let w = (((avail - spacing * (n - 1.0)) / n).floor()).max(24.0);
            let font_sz = if w < 78.0 { 10.5 } else { 11.5 };
            ui.spacing_mut().interact_size.y = 22.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                for &(value, label) in items {
                    let selected = *current == value;
                    let text = egui::RichText::new(label)
                        .size(font_sz)
                        .color(if selected { TEXT } else { MUTED });
                    let button = egui::Button::new(text)
                        .fill(if selected { SELECTED } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(6)
                        .wrap_mode(egui::TextWrapMode::Truncate);
                    if ui.add_sized(vec2(w, 22.0), button).clicked() && !selected {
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
    let font_id = FontId::new(11.0, semibold());
    let galley = egui::WidgetText::from(egui::RichText::new(text).font(font_id.clone()).color(fg))
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::FontSelection::FontId(font_id));

    let pad_x = 8.0;
    let pad_y = 3.0;
    let dot_w = if dot.is_some() { 11.0 } else { 0.0 };
    let w = (pad_x * 2.0 + dot_w + galley.size().x).ceil();
    let h = (pad_y * 2.0 + galley.size().y.max(13.0)).ceil();

    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            egui::CornerRadius::same(6),
            fill,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
        let mut text_x = rect.left() + pad_x;
        if let Some(dot_col) = dot {
            p.circle_filled(pos2(rect.left() + pad_x + 3.0, rect.center().y), 3.0, dot_col);
            text_x += dot_w;
        }
        let text_y = rect.center().y - galley.size().y * 0.5;
        p.galley(pos2(text_x, text_y), galley, fg);
    }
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
