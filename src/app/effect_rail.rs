use std::f32::consts::TAU;

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::effects::ActiveEffect;

const GROUPS: [(&str, &[ActiveEffect]); 3] = [
    ("Pointer", &[ActiveEffect::DragHover]),
    (
        "Audio",
        &[
            ActiveEffect::ButterflyEqualizer,
            ActiveEffect::VoiceOrbBassOuter,
            ActiveEffect::AmbientBacklight,
            ActiveEffect::BeatStrobe,
        ],
    ),
    ("Timed", &[ActiveEffect::TempoFlash]),
];

impl RgbStudioApp {
    pub fn draw_effect_rail(&mut self, ui: &mut Ui, m: Metrics) {
        let caps = &self.status.capabilities;

        egui::ScrollArea::vertical()
            .id_salt("effect_rail_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 0,
                        right: if m.narrow { 0 } else { 4 },
                        top: 0,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;

                        for (group_idx, &(group_name, effects)) in GROUPS.iter().enumerate() {
                            if group_idx > 0 {
                                ui.add_space(if m.narrow { 6.0 } else { 8.0 });
                            }
                            if !m.narrow {
                                egui::Frame::new()
                                    .inner_margin(egui::Margin::symmetric(8, 0))
                                    .show(ui, |ui| widgets::section_label(ui, group_name));
                                ui.add_space(2.0);
                            }

                            for &eff in effects {
                                let tier = eff.evaluate_compatibility(caps);
                                let unsupported = eff.unsupported_reason(caps);
                                let selected = self.config.active_effect == eff;

                                let req_tags = eff.native_required_tags().tag_names().join(", ");
                                let tooltip = match &unsupported {
                                    Some(reason) => format!(
                                        "{}\nPreview only on hardware: {reason}\nClick to preview on screen.\nRequired: {req_tags}",
                                        eff.label()
                                    ),
                                    None => format!(
                                        "{}\n{} on this keyboard.\nRequired: {req_tags}",
                                        eff.label(),
                                        tier.badge()
                                    ),
                                };

                                let resp = if m.narrow {
                                    draw_compact_rail_row(ui, eff, selected, unsupported.is_some())
                                } else {
                                    draw_wide_rail_row(
                                        ui,
                                        eff,
                                        selected,
                                        tier.badge(),
                                        unsupported.is_some(),
                                    )
                                };

                                if resp.on_hover_text(tooltip).clicked() {
                                    self.config.active_effect = eff;
                                }
                            }
                        }
                    });
            });
    }
}

fn rail_display_text(eff: ActiveEffect, tier_badge: &str, is_unsupported: bool) -> (&'static str, String) {
    let (title, mode_prefix) = match eff {
        ActiveEffect::BeatStrobe => ("Audio Beat Flash", Some("On/Off")),
        ActiveEffect::TempoFlash => ("Steady / Tempo Blink", Some("On/Off")),
        _ => (eff.label(), None),
    };
    let status = if is_unsupported { "Preview only" } else { tier_badge };
    let subtitle = match mode_prefix {
        Some(prefix) => format!("{prefix} · {status}"),
        None => status.to_string(),
    };
    (title, subtitle)
}

fn draw_wide_rail_row(
    ui: &mut Ui,
    eff: ActiveEffect,
    selected: bool,
    tier_badge: &str,
    is_unsupported: bool,
) -> egui::Response {
    let w = ui.available_width().max(60.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
    let hovered = resp.hovered();

    let fill = if selected {
        SELECTED
    } else if hovered {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    let line = if selected {
        if is_unsupported { WARN_LINE } else { LINE_STRONG }
    } else if hovered {
        LINE
    } else {
        Color32::TRANSPARENT
    };

    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            fill,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
    }

    let icon_col = if selected && !is_unsupported {
        LIVE
    } else if is_unsupported {
        MUTED
    } else {
        TEXT_2
    };
    let icon_rect = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 9.0), vec2(18.0, 18.0));
    paint_effect_icon(p, icon_rect, eff, icon_col);

    let title_col = if is_unsupported { MUTED } else { TEXT };
    let sub_col = if is_unsupported { WARN_TEXT } else { LIVE };
    let (title, sub_text) = rail_display_text(eff, tier_badge, is_unsupported);

    let text_x = rect.left() + 33.0;
    let max_text_w = (rect.right() - text_x - 8.0).max(20.0);

    let title_job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        },
        ..egui::text::LayoutJob::single_section(
            title.to_string(),
            egui::TextFormat::simple(FontId::proportional(12.0), title_col),
        )
    };
    let title_galley = p.layout_job(title_job);
    p.galley(pos2(text_x, rect.top() + 8.0), title_galley, title_col);

    let sub_job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        },
        ..egui::text::LayoutJob::single_section(
            sub_text,
            egui::TextFormat::simple(FontId::proportional(10.5), sub_col),
        )
    };
    let sub_galley = p.layout_job(sub_job);
    p.galley(pos2(text_x, rect.top() + 25.0), sub_galley, sub_col);

    resp
}

fn draw_compact_rail_row(
    ui: &mut Ui,
    eff: ActiveEffect,
    selected: bool,
    is_unsupported: bool,
) -> egui::Response {
    let w = ui.available_width().max(34.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let hovered = resp.hovered();

    let fill = if selected {
        SELECTED
    } else if hovered {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    let line = if selected {
        if is_unsupported { WARN_LINE } else { LINE_STRONG }
    } else if hovered {
        LINE
    } else {
        Color32::TRANSPARENT
    };

    let p = ui.painter();
    if fill != Color32::TRANSPARENT {
        p.rect(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            fill,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
    }

    let icon_col = if selected && !is_unsupported {
        LIVE
    } else if is_unsupported {
        MUTED
    } else {
        TEXT_2
    };
    let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    paint_effect_icon(p, icon_rect, eff, icon_col);

    if is_unsupported {
        p.circle_filled(pos2(rect.right() - 6.0, rect.top() + 6.0), 2.5, WARN_TEXT);
    }

    resp
}

fn paint_effect_icon(p: &egui::Painter, rect: Rect, eff: ActiveEffect, col: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.4, col);
    match eff {
        ActiveEffect::DragHover => {
            p.circle_stroke(c, 5.5, stroke);
            p.circle_filled(c, 2.0, col);
            p.line_segment([c + vec2(3.5, 3.5), c + vec2(7.0, 7.0)], stroke);
        }
        ActiveEffect::ButterflyEqualizer => {
            // Dual wings + center body
            p.line_segment([pos2(c.x, c.y - 5.5), pos2(c.x, c.y + 5.5)], Stroke::new(1.6, col));
            let left_wing = [
                pos2(c.x - 1.0, c.y - 1.5),
                pos2(c.x - 7.0, c.y - 5.5),
                pos2(c.x - 6.5, c.y + 1.5),
                pos2(c.x - 1.0, c.y + 1.0),
            ];
            let right_wing = [
                pos2(c.x + 1.0, c.y - 1.5),
                pos2(c.x + 7.0, c.y - 5.5),
                pos2(c.x + 6.5, c.y + 1.5),
                pos2(c.x + 1.0, c.y + 1.0),
            ];
            p.add(egui::Shape::closed_line(left_wing.to_vec(), stroke));
            p.add(egui::Shape::closed_line(right_wing.to_vec(), stroke));
        }
        ActiveEffect::VoiceOrbBassOuter => {
            p.circle_stroke(c, 6.8, stroke);
            p.circle_filled(c, 2.6, col);
        }
        ActiveEffect::AmbientBacklight => {
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let x = rect.left() + 1.5 + t * (rect.width() - 3.0);
                    let y = c.y - (t * TAU).sin() * 4.0;
                    pos2(x, y)
                })
                .collect();
            p.add(egui::Shape::line(pts, stroke));
        }
        ActiveEffect::BeatStrobe => {
            let bolt = [
                pos2(c.x + 1.5, rect.top() + 2.0),
                pos2(c.x - 3.5, c.y + 0.5),
                pos2(c.x + 0.5, c.y + 0.5),
                pos2(c.x - 1.5, rect.bottom() - 2.0),
                pos2(c.x + 4.0, c.y - 0.8),
                pos2(c.x, c.y - 0.8),
            ];
            p.add(egui::Shape::line(bolt.to_vec(), stroke));
        }
        ActiveEffect::TempoFlash => {
            let sq = [
                pos2(rect.left() + 2.0, c.y + 3.0),
                pos2(rect.left() + 5.0, c.y + 3.0),
                pos2(rect.left() + 5.0, c.y - 3.0),
                pos2(c.x + 1.0, c.y - 3.0),
                pos2(c.x + 1.0, c.y + 3.0),
                pos2(rect.right() - 2.0, c.y + 3.0),
            ];
            p.add(egui::Shape::line(sq.to_vec(), stroke));
        }
    }
}
