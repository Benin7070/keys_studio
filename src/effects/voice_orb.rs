use std::f32::consts::TAU;

use crate::audio::AudioSnapshot;
use crate::device::layout::KeyboardLayout;
use crate::effects::{ColorMode, EffectConfig, MagicState, hsv_to_rgb, lerp_rgb, scale_rgb};

pub(crate) struct VoiceOrbState {
    motion_phase: f32,
    smooth_voice: f32,
    outer_bass_env: f32,
    pub orb_x: f32,
    pub orb_y: f32,
    pub orb_radius: f32,
    pub voice_drive: f32,
}

impl VoiceOrbState {
    pub fn new() -> Self {
        Self {
            motion_phase: 0.0,
            smooth_voice: 0.0,
            outer_bass_env: 0.0,
            orb_x: 7.45,
            orb_y: 3.25,
            orb_radius: 1.15,
            voice_drive: 0.0,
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
        let beat_hit = if bass_react > 0.0 {
            bass_react.max(audio.beat_pulse * (0.40 + 0.60 * bass_react))
        } else {
            0.0
        };

        // Fast punch on bass beats, rhythmic decay between hits.
        if beat_hit > self.outer_bass_env {
            self.outer_bass_env += (beat_hit - self.outer_bass_env) * (1.0 - (-dt * 38.0).exp());
        } else {
            self.outer_bass_env *= (-dt * 7.5).exp();
            if self.outer_bass_env < 0.005 {
                self.outer_bass_env = 0.0;
            }
        }

        // Smooth real-time voice envelope from nnnoiseless RNNoise output.
        let target_voice = if audio.is_playing {
            audio.voice_energy
        } else {
            0.0
        };
        let voice_rate = if target_voice > self.smooth_voice {
            1.0 - (-dt * 22.0).exp()
        } else {
            1.0 - (-dt * 8.5).exp()
        };
        self.smooth_voice += (target_voice - self.smooth_voice) * voice_rate;
        self.voice_drive = (self.smooth_voice * cfg.orb_voice_scale).clamp(0.0, 1.4);

        let (center_x, center_y) = layout.visual_center_u;
        let (half_w, half_h) = layout.half_extents_u;

        // Gentle organic floating motion for the center orb.
        self.motion_phase = (self.motion_phase + dt * (1.1 + self.voice_drive * 0.9)) % (TAU * 20.0);
        self.orb_x = center_x
            + 0.55 * (self.motion_phase * 0.85).sin()
            + 0.18 * (self.motion_phase * 1.45).cos();
        self.orb_y = center_y + 0.34 * (self.motion_phase * 1.15).cos();

        // Orb grows larger with real-time voice and shrinks gently back to its base radius.
        let breathe = 0.08 * (self.motion_phase * 1.8).sin();
        self.orb_radius = (cfg.orb_base_radius_u + breathe + self.voice_drive * 2.25).clamp(0.65, 4.4);

        magic.on_audio(audio, dt, cfg.magic_reactivity);
        magic.step_smooth(dt);

        let (orb_core_col, orb_edge_col, bass_outer_col) = orb_palette(cfg, magic);
        let master_bright = cfg.brightness.clamp(0.0, 1.0);
        let orb_brightness = (0.58 + self.voice_drive * 0.42).clamp(0.0, 1.0);

        key_colors.fill([0, 0, 0]);
        hardware_leds.fill([0, 0, 0]);

        for (idx, key) in layout.keys.iter().enumerate() {
            let (kx, ky) = key.center();

            // 1) Center floating Voice Orb
            let orb_dist = key.distance_to_rect(self.orb_x, self.orb_y);
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;

            if orb_dist < self.orb_radius {
                let norm = (1.0 - orb_dist / self.orb_radius).clamp(0.0, 1.0);
                let orb_w = norm.powf(1.35) * orb_brightness;
                let edge_t = (orb_dist / self.orb_radius).clamp(0.0, 1.0);
                let o_col = lerp_rgb(orb_core_col, orb_edge_col, edge_t);
                acc_r += f32::from(o_col[0]) * orb_w;
                acc_g += f32::from(o_col[1]) * orb_w;
                acc_b += f32::from(o_col[2]) * orb_w;
            }

            // 2) Outer keyboard keys reacting to bass beat intensity
            if self.outer_bass_env > 0.005 && cfg.outer_disturbance > 0.01 {
                let radial_norm = (((kx - center_x) / half_w.max(1.0)).powi(2)
                    + ((ky - center_y) / half_h.max(1.0)).powi(2))
                .sqrt();
                let inner_edge = 0.90 - self.outer_bass_env * 0.28;
                if radial_norm > inner_edge {
                    let ring_t =
                        ((radial_norm - inner_edge) / (1.12 - inner_edge).max(0.1)).clamp(0.0, 1.0);
                    let bass_w =
                        (ring_t.powf(0.85) * self.outer_bass_env * cfg.outer_disturbance).clamp(0.0, 1.0);
                    let b_col = match cfg.color_mode {
                        ColorMode::Magic => hsv_to_rgb(
                            (magic.current_hue + 150.0 + radial_norm * 25.0).rem_euclid(360.0),
                            1.0,
                            1.0,
                        ),
                        _ => bass_outer_col,
                    };
                    acc_r += f32::from(b_col[0]) * bass_w;
                    acc_g += f32::from(b_col[1]) * bass_w;
                    acc_b += f32::from(b_col[2]) * bass_w;
                }
            }

            let final_rgb = [
                (acc_r * master_bright).round().clamp(0.0, 255.0) as u8,
                (acc_g * master_bright).round().clamp(0.0, 255.0) as u8,
                (acc_b * master_bright).round().clamp(0.0, 255.0) as u8,
            ];
            key_colors[idx] = final_rgb;
            hardware_leds[key.led_index] = final_rgb;
        }
    }
}

fn orb_palette(cfg: &EffectConfig, magic: &MagicState) -> ([u8; 3], [u8; 3], [u8; 3]) {
    match cfg.color_mode {
        ColorMode::Static => {
            let c = cfg.static_color;
            let core = lerp_rgb(c, [255, 255, 255], 0.35);
            let outer = scale_rgb(c, 0.95);
            (core, c, outer)
        }
        ColorMode::MultiColor => {
            let p = &cfg.multi_colors;
            let c0 = *p.first().unwrap_or(&[0, 212, 255]);
            let c1 = *p.get(1).unwrap_or(&c0);
            let c2 = *p.last().unwrap_or(&c1);
            (c0, c1, c2)
        }
        ColorMode::Magic => {
            let h = magic.current_hue;
            let s = magic.current_sat;
            let core = hsv_to_rgb(h, (s * 0.80).min(1.0), 1.0);
            let edge = hsv_to_rgb((h + 40.0).rem_euclid(360.0), s, 1.0);
            let bass = hsv_to_rgb((h + 150.0).rem_euclid(360.0), 1.0, 1.0);
            (core, edge, bass)
        }
    }
}
