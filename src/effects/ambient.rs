use std::f32::consts::TAU;

use crate::audio::AudioSnapshot;
use crate::device::layout::KeyboardLayout;
use crate::effects::{ColorMode, EffectConfig, MagicState, hsv_to_rgb, sample_palette, scale_rgb};

/// Universal audio + breathing backlight effect designed to adapt seamlessly across
/// monochrome single-zone backlights, multi-zone laptop RGB, and per-key RGB matrices.
pub(crate) struct AmbientBacklightState {
    phase: f32,
    audio_env: f32,
}

impl AmbientBacklightState {
    pub fn new() -> Self {
        Self {
            phase: 0.0,
            audio_env: 0.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        magic: &mut MagicState,
        audio: &AudioSnapshot,
        dt: f32,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        let bass_react = cfg.reactors.bass.evaluate(audio.bass_level);
        let target_audio = if audio.is_playing {
            (audio.overall * 0.55 + bass_react * 0.65 + audio.beat_pulse * 0.45).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let rate = if target_audio > self.audio_env {
            1.0 - (-dt * 26.0).exp()
        } else {
            1.0 - (-dt * 6.5).exp()
        };
        self.audio_env += (target_audio - self.audio_env) * rate;

        self.phase = (self.phase + dt * (1.2 + self.audio_env * 2.4)) % TAU;
        magic.on_audio(audio, dt, cfg.magic_reactivity);
        magic.step_smooth(dt);

        let breathe = 0.5 + 0.5 * self.phase.sin();
        let master = cfg.brightness.clamp(0.0, 1.0);
        let energy_gain = if audio.is_playing {
            (0.28 + self.audio_env * 0.72).clamp(0.0, 1.0)
        } else {
            (0.45 + 0.55 * breathe).clamp(0.0, 1.0)
        };

        key_colors.fill([0, 0, 0]);
        hardware_leds.fill([0, 0, 0]);

        let deck_w = layout.width_u.max(1.0);

        for (idx, key) in layout.keys.iter().enumerate() {
            let (kx, _) = key.center();
            let norm_x = (kx / deck_w).clamp(0.0, 1.0);
            let wave = 0.85 + 0.15 * (norm_x * TAU + self.phase).sin();

            let base_rgb = match cfg.color_mode {
                ColorMode::Static => cfg.static_color,
                ColorMode::MultiColor => {
                    let pos = norm_x * (cfg.multi_colors.len().max(1) as f32) + self.phase * 0.35;
                    sample_palette(&cfg.multi_colors, pos)
                }
                ColorMode::Magic => {
                    let hue = (magic.current_hue + norm_x * 65.0).rem_euclid(360.0);
                    hsv_to_rgb(hue, magic.current_sat, 1.0)
                }
            };

            let rgb = scale_rgb(base_rgb, (master * energy_gain * wave).clamp(0.0, 1.0));
            key_colors[idx] = rgb;
            hardware_leds[key.led_index] = rgb;
        }
    }
}
