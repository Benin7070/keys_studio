use eframe::egui::{self, Align, Color32, FontId, Layout, Rect, Sense, Ui, pos2, vec2};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::effects::ActiveEffect;

impl RgbStudioApp {
    pub fn draw_status_bar(&self, ui: &mut Ui, _m: Metrics) {
        let area = ui.available_rect_before_wrap();
        let row_rect = Rect::from_center_size(
            area.center(),
            vec2(area.width(), area.height().min(20.0)),
        );

        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        right_ui.shrink_clip_rect(row_rect);
        if let Some(err) = &self.status.last_error {
            right_ui
                .label(
                    egui::RichText::new(widgets::truncate_text(err, 56))
                        .font(FontId::monospace(11.0))
                        .color(ERROR),
                )
                .on_hover_text(err);
        } else if self.status.connected {
            let mode_badge = if self.status.dynamic_active {
                format!(
                    "TX {:.1} ms · {} ({} keys)",
                    self.status.last_tx_ms,
                    self.snap.layout.spec.form_factor_badge(),
                    self.snap.layout.keys.len()
                )
            } else {
                match self.status.hardware_mode {
                    Some(mode) => format!("Hardware Mode 0x{mode:02X}"),
                    None => "Hardware Mode".to_string(),
                }
            };
            right_ui.label(
                egui::RichText::new(mode_badge)
                    .font(FontId::monospace(11.0))
                    .color(MUTED),
            );
        } else if self.status.capabilities.is_modifiable {
            right_ui.label(
                egui::RichText::new(format!(
                    "{} · {} ({} keys)",
                    self.status.capabilities.granularity.label(),
                    self.snap.layout.spec.form_factor_badge(),
                    self.snap.layout.keys.len()
                ))
                .font(FontId::monospace(11.0))
                .color(LIVE),
            );
        } else if self.status.preview_only {
            right_ui.label(
                egui::RichText::new(format!(
                    "Preview Mode · {} ({} keys)",
                    self.snap.layout.spec.form_factor_badge(),
                    self.snap.layout.keys.len()
                ))
                .font(FontId::monospace(11.0))
                .color(PREVIEW),
            );
        }

        let right_edge = right_ui.min_rect().left();
        let left_max_x = (right_edge - 12.0).max(row_rect.left() + 80.0);
        let left_rect = Rect::from_min_max(row_rect.min, pos2(left_max_x, row_rect.bottom()));
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        left_ui.shrink_clip_rect(left_rect);

        let (dot_col, state_text) = self.status_left_summary();
        let (dot_rect, _) = left_ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        left_ui
            .painter()
            .circle_filled(dot_rect.center(), 3.2, dot_col);

        left_ui.add(
            egui::Label::new(
                egui::RichText::new(state_text)
                    .font(FontId::monospace(11.0))
                    .color(TEXT_2),
            )
            .truncate(),
        );

        if self.config.active_effect == ActiveEffect::DragHover
            && let Some((_, label, led_idx)) = self.last_hovered_key
        {
            left_ui.label(
                egui::RichText::new(format!("· Key: {label} (LED #{led_idx})"))
                    .font(FontId::monospace(11.0))
                    .color(INFO),
            );
        }
    }

    fn status_left_summary(&self) -> (Color32, String) {
        if !self.config.enabled {
            return (MUTED, "Effect OFF · Hardware running onboard RGB".to_string());
        }

        match self.config.active_effect {
            ActiveEffect::DragHover => {
                if self.snap.is_actively_moving {
                    (LIVE, "Drag-Hover Active · Streaming live LEDs".to_string())
                } else if self.snap.motion_energy > 0.01 {
                    (INFO, "Hold Fade-Out · Releasing glow".to_string())
                } else {
                    (
                        MUTED,
                        "Idle / Hold Hover · Move pointer across keys to light".to_string(),
                    )
                }
            }
            ActiveEffect::ButterflyEqualizer => {
                if let Some(err) = &self.snap.audio.last_error {
                    (ERROR, format!("Audio Error: {err}"))
                } else if self.snap.audio.is_playing {
                    (
                        LIVE,
                        format!(
                            "Background 60Hz ({}) · {} particles",
                            self.snap.audio.source_label,
                            self.snap.particles.len()
                        ),
                    )
                } else if self.snap.audio.capturing {
                    (
                        INFO,
                        format!(
                            "Background 60Hz ({}) · Idle Butterfly Flap",
                            self.snap.audio.source_label
                        ),
                    )
                } else {
                    (SCANNING, "Connecting audio stream...".to_string())
                }
            }
            ActiveEffect::VoiceOrbBassOuter => {
                if let Some(err) = &self.snap.audio.last_error {
                    (ERROR, format!("Audio Error: {err}"))
                } else if self.snap.audio.capturing {
                    let (_, _, orb_r, _) = self.snap.orb_visual;
                    (
                        LIVE,
                        format!(
                            "Background 60Hz · {} ({}) · VAD {:.0}% · Orb {:.2}u",
                            self.config.voice_model.label(),
                            self.snap.audio.source_label,
                            self.snap.audio.voice_prob * 100.0,
                            orb_r
                        ),
                    )
                } else {
                    (SCANNING, "Connecting audio stream...".to_string())
                }
            }
            ActiveEffect::AmbientBacklight => {
                if let Some(err) = &self.snap.audio.last_error {
                    (ERROR, format!("Audio Error: {err}"))
                } else if self.snap.audio.is_playing {
                    (
                        LIVE,
                        format!(
                            "Ambient Backlight ({}) · Beat Reactive",
                            self.snap.audio.source_label
                        ),
                    )
                } else {
                    (INFO, "Ambient Backlight · Gentle Idle Breathe".to_string())
                }
            }
            ActiveEffect::BeatStrobe => {
                if let Some(err) = &self.snap.audio.last_error {
                    (ERROR, format!("Audio Error: {err}"))
                } else if self.snap.audio.is_playing {
                    (
                        LIVE,
                        format!(
                            "Audio Beat Flash ({}) · On/Off Trigger Active",
                            self.snap.audio.source_label
                        ),
                    )
                } else {
                    (
                        INFO,
                        format!(
                            "Audio Beat Flash ({}) · Waiting for beat",
                            self.snap.audio.source_label
                        ),
                    )
                }
            }
            ActiveEffect::TempoFlash => {
                if self.config.blink_duty >= 0.99 {
                    (LIVE, "Backlight Switch · Steady ON".to_string())
                } else {
                    (
                        LIVE,
                        format!(
                            "Rhythm Blink · {:.1} Hz ({:.0}% on-duty)",
                            self.config.blink_rate_hz,
                            self.config.blink_duty * 100.0
                        ),
                    )
                }
            }
        }
    }
}
