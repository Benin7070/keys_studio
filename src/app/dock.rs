use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::audio::{AudioSnapshot, AudioSourceMode, VoiceModelKind};
use crate::effects::{ActiveEffect, BandReactorConfig, ColorMode};

impl RgbStudioApp {
    pub fn draw_monitor_dock(&mut self, ui: &mut Ui, m: Metrics) {
        let eff = self.config.active_effect;
        ui.spacing_mut().item_spacing.y = 0.0;

        if eff.needs_audio() {
            self.draw_audio_dock_header(ui, m);
            ui.add_space(if m.short { 6.0 } else { 10.0 });

            let audio_snap = self.snap.audio.clone();
            let (_, _, orb_radius, _) = self.snap.orb_visual;
            let card_h = (ui.available_height() - 2.0).max(96.0);
            match eff {
                ActiveEffect::ButterflyEqualizer => {
                    let mut cols = alloc_dock_columns(ui, 3, 12.0, card_h);
                    draw_band_reactor_card(
                        &mut cols[0],
                        m,
                        "Bass (Body & Beats)",
                        audio_snap.bass_level,
                        &mut self.config.reactors.bass,
                        BASS,
                    );
                    draw_band_reactor_card(
                        &mut cols[1],
                        m,
                        "Mid (Wings)",
                        audio_snap.mid_level,
                        &mut self.config.reactors.mid,
                        MID,
                    );
                    draw_band_reactor_card(
                        &mut cols[2],
                        m,
                        "High (Outer & Sparks)",
                        audio_snap.high_level,
                        &mut self.config.reactors.high,
                        HIGH,
                    );
                }
                ActiveEffect::VoiceOrbBassOuter => {
                    let mut cols = alloc_dock_columns(ui, 2, 12.0, card_h);
                    draw_band_reactor_card(
                        &mut cols[0],
                        m,
                        "Bass Beats (Outer Keys)",
                        audio_snap.bass_level,
                        &mut self.config.reactors.bass,
                        BASS,
                    );
                    draw_voice_model_card(
                        &mut cols[1],
                        m,
                        &audio_snap,
                        &mut self.config.voice_model,
                        orb_radius,
                    );
                }
                ActiveEffect::AmbientBacklight => {
                    let mut cols = alloc_dock_columns(ui, 1, 0.0, card_h);
                    draw_band_reactor_card(
                        &mut cols[0],
                        m,
                        "Audio Beat Response",
                        audio_snap.bass_level,
                        &mut self.config.reactors.bass,
                        LIVE,
                    );
                }
                ActiveEffect::BeatStrobe => {
                    let mut cols = alloc_dock_columns(ui, 2, 12.0, card_h);
                    draw_band_reactor_card(
                        &mut cols[0],
                        m,
                        "Bass Trigger Threshold",
                        audio_snap.bass_level,
                        &mut self.config.reactors.bass,
                        BASS,
                    );
                    draw_band_reactor_card(
                        &mut cols[1],
                        m,
                        "Mid Trigger Threshold",
                        audio_snap.mid_level,
                        &mut self.config.reactors.mid,
                        MID,
                    );
                }
                _ => {}
            }
        } else if eff == ActiveEffect::DragHover {
            self.draw_drag_hover_response_card(ui, m);
        } else {
            self.draw_tempo_rhythm_card(ui, m);
        }
    }

    fn draw_audio_dock_header(&mut self, ui: &mut Ui, m: Metrics) {
        let audio = &self.snap.audio;
        let area = ui.available_rect_before_wrap();
        let (row_rect, _) = ui.allocate_exact_size(vec2(area.width(), 32.0), Sense::hover());

        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right_ui.shrink_clip_rect(row_rect);
        draw_spectrum_meter(&mut right_ui, audio, if m.narrow { 96.0 } else { 138.0 });

        let right_edge = right_ui.min_rect().left();
        let left_max_x = (right_edge - 12.0).max(row_rect.left() + 80.0);
        let left_rect = Rect::from_min_max(row_rect.min, pos2(left_max_x, row_rect.bottom()));
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        left_ui.shrink_clip_rect(left_rect);
        left_ui.spacing_mut().item_spacing.x = 0.0;

        if !m.narrow {
            left_ui.label(egui::RichText::new("Audio").size(12.0).color(MUTED));
            left_ui.add_space(10.0);
        }
        left_ui.allocate_ui(vec2(if m.narrow { 130.0 } else { 172.0 }, 28.0), |ui| {
            widgets::segmented(
                ui,
                &mut self.config.audio_source,
                &[
                    (AudioSourceMode::SystemLoopback, "Loopback"),
                    (AudioSourceMode::Microphone, "Mic"),
                ],
            );
        });

        left_ui.add_space(if m.narrow { 8.0 } else { 14.0 });
        widgets::switch(&mut left_ui, &mut self.config.auto_gain, "Auto-Gain");
        left_ui.add_space(6.0);
        left_ui.label(egui::RichText::new("Auto-Gain").size(11.5).color(TEXT_2));

        left_ui.add_space(if m.narrow { 8.0 } else { 14.0 });
        left_ui.label(egui::RichText::new("Gain").size(11.5).color(MUTED));
        left_ui.add_space(4.0);
        widgets::compact_slider(
            &mut left_ui,
            "Audio Gain",
            &mut self.config.audio_sensitivity,
            0.3..=3.0,
            0.05,
            if m.narrow { 64.0 } else { 88.0 },
        );
        left_ui.add_space(4.0);
        left_ui.label(
            egui::RichText::new(format!("{:.2}x", self.config.audio_sensitivity))
                .font(FontId::monospace(11.0))
                .color(TEXT_2),
        );
    }

    fn draw_drag_hover_response_card(&self, ui: &mut Ui, m: Metrics) {
        let preview_col = match self.config.color_mode {
            ColorMode::Static => swatch(self.config.static_color),
            ColorMode::MultiColor => {
                swatch(*self.config.multi_colors.first().unwrap_or(&[0, 212, 255]))
            }
            ColorMode::Magic => swatch(self.snap.magic_preview_rgb),
        };

        dock_card(ui, m, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::Sides::new().shrink_left().show(
                ui,
                |ui| {
                    widgets::section_label(ui, "Response · Pointer Falloff");
                },
                |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Radius {:.2}u · Neighbor Dim {:.0}% · Hold Fade {:.2}s",
                            self.config.glow_radius_u,
                            self.config.neighbor_dim * 100.0,
                            self.config.hold_fade_secs
                        ))
                        .font(FontId::monospace(11.0))
                        .color(TEXT_2),
                    );
                },
            );

            ui.add_space(8.0);
            let avail = ui.available_size();
            let bar_area_h = avail.y.clamp(48.0, 148.0);
            let (rect, _) =
                ui.allocate_exact_size(vec2(avail.x.max(120.0), bar_area_h), Sense::hover());

            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(6), BG);

            // 9 bars representing relative distance from -4u to +4u around the hovered key
            let offsets = [-4.0f32, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0];
            let labels = ["-4u", "-3u", "-2u", "-1u", "Key", "+1u", "+2u", "+3u", "+4u"];
            let radius = self.config.glow_radius_u.max(0.5);
            let inner = rect.shrink2(vec2(16.0, 12.0));
            let col_w = inner.width() / offsets.len() as f32;

            for (idx, (&dist, lbl)) in offsets.iter().zip(labels.iter()).enumerate() {
                let d_abs = dist.abs();
                let intensity = if idx == 4 {
                    1.0
                } else if d_abs > radius {
                    0.0
                } else {
                    let norm = (1.0 - d_abs / radius).clamp(0.0, 1.0);
                    self.config.neighbor_dim * norm.powf(1.55)
                } * self.config.brightness.clamp(0.2, 1.0);

                let slot = Rect::from_min_max(
                    pos2(inner.left() + idx as f32 * col_w + 4.0, inner.top()),
                    pos2(inner.left() + (idx + 1) as f32 * col_w - 4.0, inner.bottom() - 14.0),
                );
                p.rect_filled(slot, CornerRadius::same(4), PANEL);

                let h = (slot.height() * intensity).max(if intensity > 0.01 { 4.0 } else { 2.0 });
                let bar_rect = Rect::from_min_max(
                    pos2(slot.left(), slot.bottom() - h),
                    slot.right_bottom(),
                );
                let fill = if intensity > 0.01 {
                    mix_color(KEY, preview_col, (0.35 + intensity * 0.65).clamp(0.0, 1.0))
                } else {
                    LINE_STRONG
                };
                p.rect_filled(bar_rect, CornerRadius::same(4), fill);
                p.text(
                    pos2(slot.center().x, inner.bottom() - 2.0),
                    Align2::CENTER_BOTTOM,
                    lbl,
                    FontId::monospace(10.0),
                    if idx == 4 { TEXT } else { LABEL },
                );
            }
        });
    }

    fn draw_tempo_rhythm_card(&self, ui: &mut Ui, m: Metrics) {
        let preview_col = match self.config.color_mode {
            ColorMode::Static => swatch(self.config.static_color),
            ColorMode::MultiColor => {
                swatch(*self.config.multi_colors.first().unwrap_or(&[0, 212, 255]))
            }
            ColorMode::Magic => swatch(self.snap.magic_preview_rgb),
        };
        let rate_hz = self.config.blink_rate_hz.clamp(0.2, 4.0);
        let duty = self.config.blink_duty.clamp(0.10, 1.0);

        dock_card(ui, m, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::Sides::new().shrink_left().show(
                ui,
                |ui| {
                    widgets::section_label(ui, "Rhythm · Next 4 Seconds");
                },
                |ui| {
                    let mode = if duty >= 0.99 { "Steady ON" } else { "Periodic Blink" };
                    ui.label(
                        egui::RichText::new(format!(
                            "{mode} · {rate_hz:.2} Hz · {:.0}% duty",
                            duty * 100.0
                        ))
                        .font(FontId::monospace(11.0))
                        .color(TEXT_2),
                    );
                },
            );

            ui.add_space(8.0);
            let avail = ui.available_size();
            let bar_area_h = avail.y.clamp(48.0, 148.0);
            let (rect, _) =
                ui.allocate_exact_size(vec2(avail.x.max(120.0), bar_area_h), Sense::hover());

            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(6), BG);

            let inner = rect.shrink2(vec2(16.0, 12.0));
            let track = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - 16.0));
            p.rect_filled(track, CornerRadius::same(4), PANEL);

            // Sample 120 buckets across 4.0 seconds
            let samples = 120usize;
            let step_w = track.width() / samples as f32;
            for i in 0..samples {
                let t_sec = (i as f32 + 0.5) / samples as f32 * 4.0;
                let phase = (t_sec * rate_hz) % 1.0;
                let lit = self.config.enabled && (duty >= 0.99 || phase < duty);
                let cell = Rect::from_min_max(
                    pos2(track.left() + i as f32 * step_w + 0.5, track.top() + 6.0),
                    pos2(track.left() + (i + 1) as f32 * step_w - 0.5, track.bottom() - 6.0),
                );
                let col = if lit {
                    mix_color(KEY, preview_col, 0.78)
                } else {
                    LINE
                };
                p.rect_filled(cell, CornerRadius::same(1), col);
            }

            for sec in 0..=4 {
                let x = track.left() + (sec as f32 / 4.0) * track.width();
                p.line_segment(
                    [pos2(x, track.top()), pos2(x, track.bottom())],
                    Stroke::new(1.0, LINE_STRONG),
                );
                let align = if sec == 4 {
                    Align2::RIGHT_BOTTOM
                } else if sec == 0 {
                    Align2::LEFT_BOTTOM
                } else {
                    Align2::CENTER_BOTTOM
                };
                p.text(
                    pos2(x, inner.bottom()),
                    align,
                    format!("{sec}s"),
                    FontId::monospace(10.0),
                    LABEL,
                );
            }
        });
    }
}

fn draw_spectrum_meter(ui: &mut Ui, audio: &AudioSnapshot, width: f32) {
    ui.spacing_mut().item_spacing.x = 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), BG);

    let bar_count = audio.bands.len().max(1);
    let inner = rect.shrink(3.0);
    let step_w = inner.width() / bar_count as f32;

    for (i, &val) in audio.bands.iter().enumerate() {
        let h = (val * inner.height()).max(1.5);
        let x0 = inner.left() + i as f32 * step_w + 1.0;
        let x1 = inner.left() + (i + 1) as f32 * step_w - 1.0;
        let bar_rect = Rect::from_min_max(pos2(x0, inner.bottom() - h), pos2(x1, inner.bottom()));
        let col = if i < 3 {
            BASS
        } else if i < 8 {
            MID
        } else {
            HIGH
        };
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(1), col);
    }

    let beat_col = if audio.beat_pulse > 0.25 {
        BASS
    } else {
        LINE_STRONG
    };
    let (beat_rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter()
        .circle_filled(beat_rect.center(), 4.0, beat_col);
    ui.label(egui::RichText::new("Beat").size(11.0).color(MUTED));
}

fn alloc_dock_columns(ui: &mut Ui, count: usize, gap: f32, height: f32) -> Vec<Ui> {
    let n = count.max(1);
    let avail_w = ui.available_width().max(80.0);
    let (row_rect, _) = ui.allocate_exact_size(vec2(avail_w, height), Sense::hover());
    let col_w = ((row_rect.width() - gap * (n - 1) as f32) / n as f32).max(40.0);

    (0..n)
        .map(|i| {
            let x0 = row_rect.left() + i as f32 * (col_w + gap);
            let x1 = if i + 1 == n {
                row_rect.right()
            } else {
                x0 + col_w
            };
            let rect = Rect::from_min_max(pos2(x0, row_rect.top()), pos2(x1, row_rect.bottom()));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.shrink_clip_rect(rect);
            child
        })
        .collect()
}

fn dock_card(ui: &mut Ui, m: Metrics, add: impl FnOnce(&mut Ui)) {
    let target = ui.available_rect_before_wrap();
    let pad_y = if m.short { 9 } else { 11 };
    let pad_x = if m.narrow { 12 } else { 14 };
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::symmetric(pad_x, pad_y))
        .show(ui, |ui| {
            let inner_w = (target.width() - pad_x as f32 * 2.0 - 2.0).max(40.0);
            let inner_h = (target.height() - pad_y as f32 * 2.0 - 2.0).max(40.0);
            ui.set_min_size(vec2(inner_w, inner_h));
            ui.set_max_size(vec2(inner_w, inner_h));
            add(ui);
        });
}

fn draw_band_reactor_card(
    ui: &mut Ui,
    m: Metrics,
    title: &str,
    level: f32,
    cfg: &mut BandReactorConfig,
    accent: Color32,
) {
    let reacted = cfg.evaluate(level);
    let zone_label = if level <= cfg.cutoff {
        "Avoided".to_string()
    } else if level <= cfg.high {
        format!("Mid {:.0}%", reacted * 100.0)
    } else {
        format!("High {:.0}%", reacted * 100.0)
    };

    dock_card(ui, m, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;

        egui::Sides::new().shrink_left().truncate().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (sq, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().rect_filled(sq, CornerRadius::same(2), accent);
                    ui.label(
                        egui::RichText::new(title)
                            .font(FontId::new(11.5, semibold()))
                            .color(TEXT),
                    );
                });
            },
            |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{:.0}/50 · {zone_label}",
                        level.clamp(0.0, 50.0)
                    ))
                    .font(FontId::monospace(11.0))
                    .color(if reacted > 0.0 { TEXT } else { MUTED }),
                );
            },
        );

        ui.add_space(if m.short { 6.0 } else { 10.0 });
        let bar_w = ui.available_width().max(80.0);
        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 10.0), Sense::hover());
        let cutoff_x = bar_rect.left() + (cfg.cutoff.clamp(0.0, 50.0) / 50.0) * bar_rect.width();
        let high_x = bar_rect.left() + (cfg.high.clamp(0.0, 50.0) / 50.0) * bar_rect.width();
        let lvl_x = bar_rect.left() + (level.clamp(0.0, 50.0) / 50.0) * bar_rect.width();

        let p = ui.painter();
        p.rect_filled(bar_rect, CornerRadius::same(3), BG);
        p.rect_filled(
            Rect::from_min_max(pos2(cutoff_x, bar_rect.top()), pos2(high_x, bar_rect.bottom())),
            CornerRadius::ZERO,
            with_alpha(accent, 32),
        );
        p.rect_filled(
            Rect::from_min_max(pos2(high_x, bar_rect.top()), bar_rect.right_bottom()),
            CornerRadius::ZERO,
            with_alpha(accent, 64),
        );

        if lvl_x > bar_rect.left() + 1.0 {
            let fill_col = if level <= cfg.cutoff {
                BORDER_HOVER
            } else if level <= cfg.high {
                with_alpha(accent, 185)
            } else {
                accent
            };
            p.rect_filled(
                Rect::from_min_max(bar_rect.min, pos2(lvl_x, bar_rect.bottom())),
                CornerRadius::same(3),
                fill_col,
            );
        }

        p.line_segment(
            [pos2(cutoff_x, bar_rect.top()), pos2(cutoff_x, bar_rect.bottom())],
            Stroke::new(1.5, TEXT),
        );
        p.line_segment(
            [pos2(high_x, bar_rect.top()), pos2(high_x, bar_rect.bottom())],
            Stroke::new(1.5, SCANNING),
        );

        let slider_gap = (ui.available_height() - 36.0).max(4.0);
        ui.add_space(slider_gap);
        ui.columns(2, |cols| {
            if widgets::param_slider(
                &mut cols[0],
                "Cutoff",
                &mut cfg.cutoff,
                0.0..=48.0,
                1.0,
                |v| format!("{v:.0}"),
            )
            .changed()
                && cfg.high <= cfg.cutoff
            {
                cfg.high = (cfg.cutoff + 1.0).min(50.0);
            }

            let min_h = (cfg.cutoff + 1.0).min(49.0);
            widgets::param_slider(
                &mut cols[1],
                "High",
                &mut cfg.high,
                min_h..=50.0,
                1.0,
                |v| format!("{v:.0}"),
            );
        });
    });
}

fn draw_voice_model_card(
    ui: &mut Ui,
    m: Metrics,
    audio: &AudioSnapshot,
    voice_model: &mut VoiceModelKind,
    orb_radius: f32,
) {
    dock_card(ui, m, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let combo_w = if m.narrow { 96.0 } else { 142.0 };

        egui::Sides::new().shrink_left().truncate().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (sq, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().rect_filled(sq, CornerRadius::same(2), LIVE);
                    ui.label(
                        egui::RichText::new("Voice Model")
                            .font(FontId::new(11.5, semibold()))
                            .color(TEXT),
                    );
                    egui::ComboBox::from_id_salt("voice_model_combo")
                        .selected_text(voice_model.label())
                        .width(combo_w)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for kind in [
                                VoiceModelKind::Hybrid,
                                VoiceModelKind::Earshot,
                                VoiceModelKind::Rnnoise,
                            ] {
                                ui.selectable_value(voice_model, kind, kind.label());
                            }
                        });
                });
            },
            |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Voice {:.0}/50 · Orb {:.2}u",
                        audio.voice_level.clamp(0.0, 50.0),
                        orb_radius
                    ))
                    .font(FontId::monospace(11.0))
                    .color(TEXT),
                );
            },
        );

        ui.add_space(if m.short { 6.0 } else { 10.0 });
        let bar_w = ui.available_width().max(80.0);
        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 10.0), Sense::hover());
        let fill_w = audio.voice_energy.clamp(0.0, 1.0) * bar_rect.width();
        let p = ui.painter();
        p.rect_filled(bar_rect, CornerRadius::same(3), BG);
        if fill_w > 1.0 {
            p.rect_filled(
                Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height())),
                CornerRadius::same(3),
                LIVE,
            );
        }

        let stats_gap = (ui.available_height() - 36.0).max(4.0);
        ui.add_space(stats_gap);
        let earshot_lbl = if m.narrow { "Earshot" } else { "Earshot minGRU" };
        let rnnoise_lbl = if m.narrow { "RNNoise" } else { "RNNoise GRU" };
        let vad_lbl = if m.narrow { "VAD" } else { "Active VAD" };
        ui.columns(3, |cols| {
            draw_voice_stat_bar(&mut cols[0], earshot_lbl, audio.earshot_prob, INFO);
            draw_voice_stat_bar(&mut cols[1], rnnoise_lbl, audio.rnnoise_prob, MID);
            draw_voice_stat_bar(&mut cols[2], vad_lbl, audio.voice_prob, LIVE);
        });
    });
}

fn draw_voice_stat_bar(ui: &mut Ui, label: &str, prob: f32, accent: Color32) {
    let width = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let track = Rect::from_min_size(
        pos2(rect.left() + 4.0, rect.bottom() - 9.0),
        vec2((width - 8.0).max(12.0), 4.0),
    );
    let p = ui.painter();
    p.text(
        pos2(rect.left() + 4.0, rect.top()),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(11.5),
        TEXT_2,
    );
    p.text(
        pos2(rect.right() - 4.0, rect.top()),
        Align2::RIGHT_TOP,
        format!("{:.0}%", prob.clamp(0.0, 1.0) * 100.0),
        FontId::monospace(11.0),
        if prob > 0.05 { TEXT } else { MUTED },
    );
    p.rect_filled(track, 2.0, LINE_STRONG);
    let fill = prob.clamp(0.0, 1.0) * track.width();
    if fill > 1.0 {
        p.rect_filled(
            Rect::from_min_size(track.min, vec2(fill, track.height())),
            2.0,
            accent,
        );
    }
}
