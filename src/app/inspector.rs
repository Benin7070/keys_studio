use eframe::egui::{self, CornerRadius, FontId, Sense, Stroke, StrokeKind, Ui, vec2};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::effects::{ActiveEffect, ColorMode};

impl RgbStudioApp {
    pub fn draw_inspector(&mut self, ui: &mut Ui, _m: Metrics) {
        let caps = &self.status.capabilities;
        let eff = self.config.active_effect;
        let tier = eff.evaluate_compatibility(caps);
        let unsupported = eff.unsupported_reason(caps);

        ui.spacing_mut().item_spacing.y = 8.0;

        ui.label(
            egui::RichText::new(eff.label())
                .font(FontId::new(16.0, semibold()))
                .color(TEXT),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(effect_description(eff))
                    .size(11.5)
                    .color(MUTED),
            )
            .wrap(),
        );

        ui.horizontal(|ui| {
            if tier.is_hardware_compatible() {
                widgets::badge(ui, Some(LIVE), tier.badge(), CARD, LINE_STRONG, LIVE);
            } else {
                widgets::badge(
                    ui,
                    Some(WARN_TEXT),
                    "Preview only · Not supported",
                    WARN_FILL,
                    WARN_LINE,
                    WARN_TEXT,
                );
            }
        });

        if let Some(reason) = unsupported {
            egui::Frame::new()
                .fill(WARN_FILL)
                .stroke(Stroke::new(1.0, WARN_LINE))
                .corner_radius(RADIUS_CARD)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "{reason}. Running in Screen Preview only."
                            ))
                            .size(11.5)
                            .color(WARN_TEXT),
                        )
                        .wrap(),
                    );
                });
        }

        ui.add_space(4.0);

        let color_heading = if caps.has_backlight && !caps.has_color_control {
            "Color (screen preview)"
        } else {
            "Color"
        };
        widgets::section_label(ui, color_heading);
        widgets::segmented(
            ui,
            &mut self.config.color_mode,
            &[
                (ColorMode::Static, "Static"),
                (ColorMode::MultiColor, "Multi-Color"),
                (ColorMode::Magic, "Magic"),
            ],
        );

        match self.config.color_mode {
            ColorMode::Static => self.draw_static_color_section(ui),
            ColorMode::MultiColor => self.draw_multi_color_section(ui),
            ColorMode::Magic => self.draw_magic_color_section(ui),
        }

        ui.add_space(6.0);
        widgets::section_label(ui, "Parameters");
        self.draw_effect_parameters(ui, eff);
    }

    fn draw_static_color_section(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.color_edit_button_srgb(&mut self.config.static_color);
            for (name, rgb_val) in STATIC_PRESETS {
                if color_swatch_button(ui, rgb_val, self.config.static_color == rgb_val, name)
                    .clicked()
                {
                    self.config.static_color = rgb_val;
                }
            }
        });
    }

    fn draw_multi_color_section(&mut self, ui: &mut Ui) {
        let mut remove_idx = None;
        let can_remove = self.config.multi_colors.len() > 2;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (idx, stop) in self.config.multi_colors.iter_mut().enumerate() {
                ui.color_edit_button_srgb(stop);
                if can_remove
                    && ui
                        .small_button("×")
                        .on_hover_text("Remove color stop")
                        .clicked()
                {
                    remove_idx = Some(idx);
                }
            }
            if self.config.multi_colors.len() < 8
                && ui
                    .small_button("+")
                    .on_hover_text("Add color stop")
                    .clicked()
            {
                let preset_stops = MULTI_PRESETS[0].1;
                let next = preset_stops[self.config.multi_colors.len() % preset_stops.len()];
                self.config.multi_colors.push(next);
            }
        });
        if let Some(idx) = remove_idx {
            self.config.multi_colors.remove(idx);
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (name, stops) in MULTI_PRESETS {
                let active = self.config.multi_colors == stops;
                let btn = egui::Button::new(
                    egui::RichText::new(name)
                        .size(11.0)
                        .color(if active { TEXT } else { TEXT_2 }),
                )
                .fill(if active { SELECTED } else { CONTROL })
                .stroke(Stroke::new(1.0, LINE_STRONG))
                .corner_radius(6);
                if ui.add(btn).clicked() {
                    self.config.multi_colors = stops.to_vec();
                }
            }
        });
    }

    fn draw_magic_color_section(&self, ui: &mut Ui) {
        let preview = self.snap.magic_preview_rgb;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            let (rect, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
            ui.painter().rect(
                rect,
                CornerRadius::same(4),
                swatch(preview),
                Stroke::new(1.0, LINE_STRONG),
                StrokeKind::Inside,
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(magic_hint(self.config.active_effect))
                        .size(11.5)
                        .color(MUTED),
                )
                .wrap(),
            );
        });
    }

    fn draw_effect_parameters(&mut self, ui: &mut Ui, eff: ActiveEffect) {
        let is_magic = self.config.color_mode == ColorMode::Magic;
        match eff {
            ActiveEffect::DragHover => {
                widgets::param_slider(
                    ui,
                    "Brightness",
                    &mut self.config.brightness,
                    0.2..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                widgets::param_slider(
                    ui,
                    "Glow Radius",
                    &mut self.config.glow_radius_u,
                    1.0..=4.0,
                    0.05,
                    |v| format!("{v:.2}u"),
                );
                widgets::param_slider(
                    ui,
                    "Neighbor Dim",
                    &mut self.config.neighbor_dim,
                    0.0..=0.85,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                widgets::param_slider(
                    ui,
                    "Hold Fade",
                    &mut self.config.hold_fade_secs,
                    0.08..=0.60,
                    0.01,
                    |v| format!("{v:.2}s"),
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
            ActiveEffect::ButterflyEqualizer => {
                widgets::param_slider(
                    ui,
                    "Brightness",
                    &mut self.config.brightness,
                    0.2..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                widgets::param_slider(
                    ui,
                    "Flap Speed",
                    &mut self.config.flap_speed,
                    0.4..=2.5,
                    0.05,
                    |v| format!("{v:.2}x"),
                );
                widgets::param_slider(
                    ui,
                    "Particles",
                    &mut self.config.particle_spread,
                    0.0..=2.0,
                    0.02,
                    |v| format!("{:.0}%", v * 100.0),
                );
                widgets::param_slider(
                    ui,
                    "Outer Disturbance",
                    &mut self.config.outer_disturbance,
                    0.0..=2.0,
                    0.02,
                    |v| format!("{:.0}%", v * 100.0),
                );
                ui.add_space(2.0);
                egui::Sides::new().shrink_left().show(
                    ui,
                    |ui| {
                        ui.label(egui::RichText::new("Stereo Wings").size(12.0).color(TEXT_2));
                    },
                    |ui| {
                        widgets::switch(ui, &mut self.config.stereo_wings, "Stereo Wings");
                    },
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
            ActiveEffect::VoiceOrbBassOuter => {
                widgets::param_slider(
                    ui,
                    "Brightness",
                    &mut self.config.brightness,
                    0.2..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                widgets::param_slider(
                    ui,
                    "Orb Base",
                    &mut self.config.orb_base_radius_u,
                    0.7..=2.0,
                    0.05,
                    |v| format!("{v:.2}u"),
                );
                widgets::param_slider(
                    ui,
                    "Voice Expand",
                    &mut self.config.orb_voice_scale,
                    0.3..=2.5,
                    0.05,
                    |v| format!("{v:.2}x"),
                );
                widgets::param_slider(
                    ui,
                    "Outer Bass",
                    &mut self.config.outer_disturbance,
                    0.0..=2.0,
                    0.02,
                    |v| format!("{:.0}%", v * 100.0),
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
            ActiveEffect::AmbientBacklight => {
                widgets::param_slider(
                    ui,
                    "Brightness",
                    &mut self.config.brightness,
                    0.1..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
            ActiveEffect::BeatStrobe => {
                widgets::param_slider(
                    ui,
                    "Beat On Hold",
                    &mut self.config.strobe_hold_secs,
                    0.06..=0.45,
                    0.01,
                    |v| format!("{v:.2}s"),
                );
                widgets::param_slider(
                    ui,
                    "Preview Brightness",
                    &mut self.config.brightness,
                    0.2..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
            ActiveEffect::TempoFlash => {
                let mut steady = self.config.blink_duty >= 0.99;
                if widgets::segmented(
                    ui,
                    &mut steady,
                    &[(true, "Steady ON"), (false, "Rhythm Blink")],
                ) {
                    self.config.blink_duty = if steady { 1.0 } else { 0.50 };
                }
                widgets::param_slider(
                    ui,
                    "Blink Rate",
                    &mut self.config.blink_rate_hz,
                    0.3..=3.5,
                    0.05,
                    |v| format!("{v:.2} Hz"),
                );
                widgets::param_slider(
                    ui,
                    "On Duty",
                    &mut self.config.blink_duty,
                    0.15..=1.0,
                    0.01,
                    |v| {
                        if v >= 0.99 {
                            "Steady 100%".to_string()
                        } else {
                            format!("{:.0}%", v * 100.0)
                        }
                    },
                );
                widgets::param_slider(
                    ui,
                    "Preview Brightness",
                    &mut self.config.brightness,
                    0.2..=1.0,
                    0.01,
                    |v| format!("{:.0}%", v * 100.0),
                );
                if is_magic {
                    widgets::param_slider(
                        ui,
                        "Magic Speed",
                        &mut self.config.magic_reactivity,
                        0.3..=2.5,
                        0.05,
                        |v| format!("{v:.2}x"),
                    );
                }
            }
        }
    }
}

fn color_swatch_button(
    ui: &mut Ui,
    rgb_val: [u8; 3],
    selected: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let stroke = if selected {
        Stroke::new(2.0, TEXT)
    } else {
        Stroke::new(1.0, LINE_STRONG)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        swatch(rgb_val),
        stroke,
        StrokeKind::Inside,
    );
    resp.on_hover_text(tooltip)
}

fn effect_description(eff: ActiveEffect) -> &'static str {
    match eff {
        ActiveEffect::DragHover => "Lights keys along cursor drag sweeps with smooth falloff.",
        ActiveEffect::ButterflyEqualizer => "Audio-reactive flapping wings with outer particle bursts.",
        ActiveEffect::VoiceOrbBassOuter => "Voice-driven center orb paired with outer bass beat hits.",
        ActiveEffect::AmbientBacklight => "Smooth breathing deck wave boosted by audio beats.",
        ActiveEffect::BeatStrobe => "Snaps all keys On/Off on bass and mid beat triggers.",
        ActiveEffect::TempoFlash => "Steady full-deck light or rhythmic On/Off blink cycle.",
    }
}

fn magic_hint(eff: ActiveEffect) -> &'static str {
    match eff {
        ActiveEffect::DragHover => "Dynamic hue shifts with sweep speed & randomness",
        ActiveEffect::ButterflyEqualizer => "Dynamic hue shifts with music beats & spectrum",
        ActiveEffect::VoiceOrbBassOuter => "Orb & outer bass shift hues with voice & beats",
        ActiveEffect::AmbientBacklight => "Smooth color wave & beat hue drift across zones",
        ActiveEffect::BeatStrobe => "Audio beats shift hues smoothly across flashes",
        ActiveEffect::TempoFlash => "Steady hue cycle synced to blink tempo",
    }
}
