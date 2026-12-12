use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::device::layout::{KeyDef, KnobDef};
use crate::device::{LayoutPreset, LayoutSelection};
use crate::effects::{ActiveEffect, ColorMode, EffectConfig, Particle, ParticleKind, hsv_to_rgb};

impl RgbStudioApp {
    pub fn draw_stage(&mut self, ui: &mut Ui, m: Metrics) {
        let stage_rect = ui.available_rect_before_wrap();

        let header_rect = Rect::from_min_size(
            stage_rect.min,
            vec2(stage_rect.width(), m.stage_header.min(stage_rect.height())),
        );
        let canvas_rect = Rect::from_min_max(
            pos2(stage_rect.left(), header_rect.bottom()),
            stage_rect.right_bottom(),
        );

        let header_pad_v = if m.short { 5.0 } else { 8.0 };
        let header_inner_rect = Rect::from_min_max(
            pos2(header_rect.left() + 20.0, header_rect.top() + header_pad_v),
            pos2(
                header_rect.right() - 20.0,
                (header_rect.bottom() - header_pad_v).max(header_rect.top() + header_pad_v + 18.0),
            ),
        );
        let mut header_ui = ui.new_child(egui::UiBuilder::new().max_rect(header_inner_rect));
        header_ui.shrink_clip_rect(header_rect);
        self.draw_stage_header(&mut header_ui);

        ui.painter().line_segment(
            [
                pos2(stage_rect.left(), header_rect.bottom()),
                pos2(stage_rect.right(), header_rect.bottom()),
            ],
            Stroke::new(1.0, LINE),
        );

        let mut canvas_ui = ui.new_child(egui::UiBuilder::new().max_rect(canvas_rect));
        canvas_ui.shrink_clip_rect(canvas_rect);
        self.draw_keyboard_canvas_area(&mut canvas_ui, canvas_rect);
    }

    fn draw_stage_header(&self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let row_rect = Rect::from_center_size(
            area.center(),
            vec2(area.width(), area.height().min(28.0)),
        );

        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        right_ui.shrink_clip_rect(row_rect);
        right_ui.spacing_mut().item_spacing.x = 6.0;
        self.draw_layout_controls(&mut right_ui);

        let right_edge = right_ui.min_rect().left();
        let left_max_x = (right_edge - 12.0).max(row_rect.left() + 80.0);
        let left_rect = Rect::from_min_max(row_rect.min, pos2(left_max_x, row_rect.bottom()));
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        left_ui.shrink_clip_rect(left_rect);
        left_ui.spacing_mut().item_spacing.x = 8.0;

        let kb_name = self
            .status
            .identity
            .as_ref()
            .map(|id| id.display_name())
            .unwrap_or_else(|| self.snap.layout.name.clone());

        let max_name_chars = if left_rect.width() < 280.0 { 20 } else { 42 };
        let kb_short = widgets::truncate_text(&kb_name, max_name_chars);
        left_ui
            .add(
                egui::Label::new(
                    egui::RichText::new(&kb_short)
                        .font(FontId::new(12.5, semibold()))
                        .color(TEXT),
                )
                .truncate(),
            )
            .on_hover_text(format!("{kb_name} · {}", self.snap.layout.name));

        let badge_text = format!(
            "{} · {} Keys",
            self.snap.layout.spec.form_factor_badge(),
            self.snap.layout.keys.len()
        );
        widgets::badge(&mut left_ui, None, &badge_text, CARD, LINE_STRONG, TEXT_2);
    }

    fn draw_layout_controls(&self, ui: &mut Ui) {
        let mut next_sel = self.status.layout_selection;
        let selected_text = match self.status.layout_selection {
            LayoutSelection::Auto => format!(
                "Auto ({})",
                self.status.resolved_layout.spec.form_factor_badge()
            ),
            LayoutSelection::Preset(p) => p.label().to_string(),
            LayoutSelection::Custom(_) => format!(
                "Custom ({})",
                self.snap.layout.spec.form_factor_badge()
            ),
        };

        let mut spec = self.snap.layout.spec;
        let mut modified = false;

        if self.status.layout_selection != LayoutSelection::Auto
            && ui
                .small_button("Reset Auto")
                .on_hover_text("Return to hardware Auto-Finder layout")
                .clicked()
        {
            self.runner.set_layout_selection(LayoutSelection::Auto);
            return;
        }

        if ui
            .selectable_label(spec.mac_modifiers, "Mac")
            .on_hover_text("Toggle Mac Cmd / Opt bottom modifier labels")
            .clicked()
        {
            spec.mac_modifiers = !spec.mac_modifiers;
            modified = true;
        }
        if ui
            .selectable_label(spec.has_knob, "Knob")
            .on_hover_text("Toggle top-right rotary volume encoder knob")
            .clicked()
        {
            spec.has_knob = !spec.has_knob;
            modified = true;
        }
        if ui
            .selectable_label(spec.iso_enter, "ISO")
            .on_hover_text("Toggle ISO Return + split Left Shift geometry")
            .clicked()
        {
            spec.iso_enter = !spec.iso_enter;
            modified = true;
        }

        egui::ComboBox::from_id_salt("keyboard_layout_selector")
            .selected_text(selected_text)
            .width(148.0)
            .height(280.0)
            .truncate()
            .show_ui(ui, |ui| {
                ui.set_min_width(220.0);
                if ui
                    .selectable_label(
                        next_sel == LayoutSelection::Auto,
                        format!(
                            "Auto-Find ({})",
                            self.status.resolved_layout.spec.form_factor_badge()
                        ),
                    )
                    .clicked()
                {
                    next_sel = LayoutSelection::Auto;
                }
                ui.separator();
                for preset in LayoutPreset::ALL {
                    if ui
                        .selectable_label(
                            next_sel == LayoutSelection::Preset(preset),
                            preset.label(),
                        )
                        .clicked()
                    {
                        next_sel = LayoutSelection::Preset(preset);
                    }
                }
            });

        if next_sel != self.status.layout_selection {
            self.runner.set_layout_selection(next_sel);
            return;
        }

        if modified {
            self.runner
                .set_layout_selection(LayoutSelection::Custom(spec));
        }
    }

    fn draw_keyboard_canvas_area(&mut self, ui: &mut Ui, stage_body_rect: Rect) {
        let avail = stage_body_rect.shrink(20.0);
        if avail.width() <= 10.0 || avail.height() <= 10.0 {
            self.runner.update_input(&self.config, None);
            return;
        }

        let (_resp, painter) = ui.allocate_painter(avail.size(), Sense::hover());

        let layout = &self.snap.layout;
        let outer_pad_u = 0.55;
        let total_w_u = layout.width_u + outer_pad_u * 2.0;
        let total_h_u = layout.height_u + outer_pad_u * 2.0;

        let unit_px = (avail.width() / total_w_u)
            .min(avail.height() / total_h_u)
            .clamp(18.0, 66.0);

        let chassis_size = Vec2::new(total_w_u * unit_px, total_h_u * unit_px);
        let chassis_rect = Rect::from_center_size(avail.center(), chassis_size);
        let grid_origin = chassis_rect.min + Vec2::splat(outer_pad_u * unit_px);
        let grid_rect = Rect::from_min_size(
            grid_origin,
            Vec2::new(layout.width_u * unit_px, layout.height_u * unit_px),
        );

        let pointer_allowed = ui.rect_contains_pointer(avail);
        let pointer_pos = if pointer_allowed {
            ui.input(|i| i.pointer.hover_pos())
        } else {
            None
        };
        let cursor_u = pointer_pos.and_then(|pos| {
            if grid_rect.expand(unit_px * 0.25).contains(pos) {
                Some((
                    (pos.x - grid_origin.x) / unit_px,
                    (pos.y - grid_origin.y) / unit_px,
                ))
            } else {
                None
            }
        });

        self.runner.update_input(&self.config, cursor_u);

        self.last_hovered_key = cursor_u.and_then(|(cx, cy)| {
            layout
                .keys
                .iter()
                .enumerate()
                .find(|(_, k)| k.contains(cx, cy))
                .map(|(i, k)| (i, k.label, k.led_index))
        });

        paint_chassis(&painter, chassis_rect, grid_rect, unit_px);

        for (idx, key) in layout.keys.iter().enumerate() {
            let rgb = self.snap.key_colors.get(idx).copied().unwrap_or([0, 0, 0]);
            paint_key(&painter, grid_origin, unit_px, key, rgb);
        }

        if self.config.enabled {
            match self.config.active_effect {
                ActiveEffect::ButterflyEqualizer => paint_particles(
                    &painter,
                    grid_origin,
                    unit_px,
                    &self.snap.particles,
                    &self.config,
                    self.snap.magic_hue,
                ),
                ActiveEffect::VoiceOrbBassOuter => paint_orb_overlay(
                    &painter,
                    grid_origin,
                    unit_px,
                    self.snap.orb_visual,
                    &self.config,
                    self.snap.magic_hue,
                ),
                ActiveEffect::DragHover
                | ActiveEffect::AmbientBacklight
                | ActiveEffect::BeatStrobe
                | ActiveEffect::TempoFlash => {}
            }
        }

        if let Some(knob) = layout.knob {
            paint_volume_knob(&painter, grid_origin, unit_px, knob);
        }

        if self.config.enabled
            && self.config.active_effect == ActiveEffect::DragHover
            && let Some((cx, cy)) = cursor_u
            && self.snap.motion_energy > 0.02
        {
            let screen_pos = pos2(
                grid_origin.x + cx * unit_px,
                grid_origin.y + cy * unit_px,
            );
            let ring_alpha = (self.snap.motion_energy * 140.0) as u8;
            painter.circle_stroke(
                screen_pos,
                unit_px * 0.24,
                Stroke::new(1.5, with_alpha(TEXT, ring_alpha)),
            );
        }

        let active_anim = self.config.enabled
            && (matches!(
                self.config.active_effect,
                ActiveEffect::ButterflyEqualizer
                    | ActiveEffect::VoiceOrbBassOuter
                    | ActiveEffect::AmbientBacklight
                    | ActiveEffect::BeatStrobe
                    | ActiveEffect::TempoFlash
            ) || self.snap.motion_energy > 0.0
                || cursor_u.is_some());

        if active_anim {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
    }
}

fn paint_chassis(painter: &egui::Painter, chassis_rect: Rect, grid_rect: Rect, unit_px: f32) {
    painter.rect_filled(
        chassis_rect.translate(vec2(0.0, 4.0)),
        CornerRadius::same(RADIUS_CHASSIS),
        with_alpha(KEYWELL, 135),
    );
    painter.rect(
        chassis_rect,
        CornerRadius::same(RADIUS_CHASSIS),
        CHASSIS,
        Stroke::new(1.0, CHASSIS_LINE),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        grid_rect.expand(unit_px * 0.12),
        CornerRadius::same(9),
        KEYWELL,
    );
}

fn paint_key(
    painter: &egui::Painter,
    grid_origin: Pos2,
    unit_px: f32,
    key: &KeyDef,
    rgb: [u8; 3],
) {
    let gap = 4.0f32.min(unit_px * 0.12);
    let outer = Rect::from_min_size(
        pos2(
            grid_origin.x + key.x * unit_px + gap * 0.5,
            grid_origin.y + key.y * unit_px + gap * 0.5,
        ),
        vec2(key.w * unit_px - gap, key.h * unit_px - gap),
    );

    let intensity = rgb[0].max(rgb[1]).max(rgb[2]) as f32 / 255.0;
    let led_col = swatch(rgb);
    let radius_u8 = (unit_px * 0.17).clamp(2.0, 7.0).round() as u8;
    let rounding = CornerRadius::same(radius_u8);

    if intensity > 0.12 {
        let halo_alpha = (intensity * 105.0).round().clamp(0.0, 120.0) as u8;
        let halo_expand = unit_px * (0.04 + 0.08 * intensity);
        painter.rect_filled(
            outer.expand(halo_expand),
            rounding,
            with_alpha(led_col, halo_alpha),
        );
    }

    let fill_col = mix_color(KEY, led_col, intensity * 0.42);
    let border_col = mix_color(KEY_LINE, led_col, intensity);
    painter.rect(
        outer,
        rounding,
        fill_col,
        Stroke::new(1.0, border_col),
        StrokeKind::Inside,
    );

    // Subtle 1 px top highlight (~6% white alpha) across the flat cap
    let hi_inset = (radius_u8 as f32 * 0.6).max(3.0);
    if outer.width() > hi_inset * 2.0 {
        painter.line_segment(
            [
                pos2(outer.left() + hi_inset, outer.top() + 1.0),
                pos2(outer.right() - hi_inset, outer.top() + 1.0),
            ],
            Stroke::new(1.0, with_alpha(Color32::WHITE, 15)),
        );
    }

    let lum = f32::from(rgb[0]) * 0.299 + f32::from(rgb[1]) * 0.587 + f32::from(rgb[2]) * 0.114;
    let text_col = if intensity > 0.62 && lum > 155.0 {
        BG
    } else if intensity > 0.04 {
        mix_color(LEGEND, Color32::WHITE, intensity * 0.85)
    } else {
        LEGEND
    };

    let inset = 5.0f32.min(outer.width() * 0.16);
    let font_sz = (unit_px * 0.24).clamp(8.5, 13.0);
    let label_pos = pos2(outer.left() + inset, outer.top() + inset * 0.85);
    painter.text(
        label_pos,
        Align2::LEFT_TOP,
        key.label,
        FontId::proportional(font_sz),
        text_col,
    );

    if let Some(sub) = key.sub_label {
        painter.text(
            pos2(outer.right() - inset, outer.bottom() - inset * 0.8),
            Align2::RIGHT_BOTTOM,
            sub,
            FontId::proportional((font_sz * 0.78).clamp(7.0, 10.5)),
            with_alpha(text_col, 165),
        );
    }
}

fn paint_particles(
    painter: &egui::Painter,
    grid_origin: Pos2,
    unit_px: f32,
    particles: &[Particle],
    cfg: &EffectConfig,
    magic_hue: f32,
) {
    for p in particles {
        let a = (p.alpha() * 145.0).round().clamp(0.0, 175.0) as u8;
        if a < 6 {
            continue;
        }
        let col = match cfg.color_mode {
            ColorMode::Static => cfg.static_color,
            ColorMode::MultiColor => match p.kind {
                ParticleKind::BassEmber => {
                    *cfg.multi_colors.first().unwrap_or(&STATIC_PRESETS[0].1)
                }
                ParticleKind::TrebleSpark => {
                    *cfg.multi_colors.last().unwrap_or(&STATIC_PRESETS[2].1)
                }
            },
            ColorMode::Magic => hsv_to_rgb(
                (magic_hue + 135.0 + p.hue_offset).rem_euclid(360.0),
                1.0,
                1.0,
            ),
        };
        let pos = pos2(grid_origin.x + p.x * unit_px, grid_origin.y + p.y * unit_px);
        let r_px = match p.kind {
            ParticleKind::BassEmber => unit_px * 0.13,
            ParticleKind::TrebleSpark => unit_px * 0.08,
        };
        painter.circle_filled(pos, r_px, with_alpha(swatch(col), a));
    }
}

fn paint_orb_overlay(
    painter: &egui::Painter,
    grid_origin: Pos2,
    unit_px: f32,
    orb: (f32, f32, f32, f32),
    cfg: &EffectConfig,
    magic_hue: f32,
) {
    let (orb_x, orb_y, orb_radius, voice_drive) = orb;
    let center = pos2(grid_origin.x + orb_x * unit_px, grid_origin.y + orb_y * unit_px);
    let col = match cfg.color_mode {
        ColorMode::Static => cfg.static_color,
        ColorMode::MultiColor => *cfg.multi_colors.first().unwrap_or(&STATIC_PRESETS[0].1),
        ColorMode::Magic => hsv_to_rgb(magic_hue, 1.0, 1.0),
    };
    let r_px = orb_radius * unit_px;
    let ring_alpha = (70.0 + voice_drive * 85.0).round().clamp(0.0, 170.0) as u8;
    painter.circle_stroke(
        center,
        r_px,
        Stroke::new(1.6, with_alpha(swatch(col), ring_alpha)),
    );
    painter.circle_filled(
        center,
        unit_px * (0.22 + voice_drive * 0.16),
        with_alpha(
            Color32::WHITE,
            (110.0 + voice_drive * 90.0).min(210.0) as u8,
        ),
    );
}

fn paint_volume_knob(
    painter: &egui::Painter,
    grid_origin: Pos2,
    unit_px: f32,
    knob: KnobDef,
) {
    let center = pos2(
        grid_origin.x + knob.center_u.0 * unit_px,
        grid_origin.y + knob.center_u.1 * unit_px,
    );
    let r = knob.radius_u * unit_px;

    painter.circle_filled(center, r * 1.08, KEYWELL);
    painter.circle(
        center,
        r,
        CONTROL,
        Stroke::new(1.5, KNOB_RING),
    );
    painter.circle_filled(center, r * 0.72, CARD);
    painter.line_segment(
        [
            center + vec2(0.0, -r * 0.25),
            center + vec2(0.0, -r * 0.65),
        ],
        Stroke::new(2.0, TEXT_2),
    );
}
