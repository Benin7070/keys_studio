use std::time::{Duration, Instant};

use crate::device::layout::{KeyDef, KeyboardLayout};
use crate::effects::{ColorMode, EffectConfig, MagicState, hsv_to_rgb, sample_palette, scale_rgb};

pub(crate) struct DragHoverState {
    pub prev_cursor_u: Option<(f32, f32)>,
    pub last_motion_at: Option<Instant>,
    pub motion_energy: f32,
    pub is_actively_moving: bool,
    pub cumulative_distance_u: f32,
}

impl DragHoverState {
    pub fn new() -> Self {
        Self {
            prev_cursor_u: None,
            last_motion_at: None,
            motion_energy: 0.0,
            is_actively_moving: false,
            cumulative_distance_u: 0.0,
        }
    }

    pub fn reset(&mut self, cursor_u: Option<(f32, f32)>) {
        self.motion_energy = 0.0;
        self.is_actively_moving = false;
        self.prev_cursor_u = cursor_u;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        layout: &KeyboardLayout,
        cfg: &EffectConfig,
        magic: &mut MagicState,
        cursor_u: Option<(f32, f32)>,
        now: Instant,
        dt: f32,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        const MOVE_THRESHOLD_U: f32 = 0.014;
        const HOLD_GRACE: Duration = Duration::from_millis(55);

        let mut moved_this_tick = false;

        match (cursor_u, self.prev_cursor_u) {
            (Some((cx, cy)), Some((px, py))) => {
                let dx = cx - px;
                let dy = cy - py;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > MOVE_THRESHOLD_U {
                    moved_this_tick = true;
                    self.last_motion_at = Some(now);
                    self.cumulative_distance_u += dist;
                    magic.on_motion(dx, dy, dist, dt, cfg.magic_reactivity);
                }
            }
            (Some(_), None) => {
                moved_this_tick = true;
                self.last_motion_at = Some(now);
            }
            (None, _) => {}
        }

        self.prev_cursor_u = cursor_u;
        magic.step_smooth(dt);

        let hold_elapsed = self
            .last_motion_at
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or(Duration::MAX);

        if cursor_u.is_some() && (moved_this_tick || hold_elapsed <= HOLD_GRACE) {
            self.is_actively_moving = true;
            let attack = 1.0 - (-dt * 34.0).exp();
            self.motion_energy += (1.0 - self.motion_energy) * attack;
        } else {
            self.is_actively_moving = false;
            let fade_tau = (cfg.hold_fade_secs.max(0.04)) * 0.45;
            let decay = (-dt / fade_tau).exp();
            self.motion_energy *= decay;
            if self.motion_energy < 0.008 {
                self.motion_energy = 0.0;
            }
        }

        key_colors.fill([0, 0, 0]);
        hardware_leds.fill([0, 0, 0]);

        if self.motion_energy <= 0.0 {
            return;
        }

        let Some((cx, cy)) = cursor_u else {
            return;
        };

        let radius = cfg.glow_radius_u.max(0.5);
        let neighbor_dim = cfg.neighbor_dim.clamp(0.0, 1.0);
        let master_scale = (self.motion_energy * cfg.brightness).clamp(0.0, 1.0);

        for (idx, key) in layout.keys.iter().enumerate() {
            let weight = key_glow_weight(key, cx, cy, radius, neighbor_dim);
            if weight <= 0.001 {
                continue;
            }

            let rect_dist = key.distance_to_rect(cx, cy);
            let base_rgb = self.sample_color(cfg, magic, key, cx, cy, rect_dist);
            let scale = (weight * master_scale).clamp(0.0, 1.0);

            let final_rgb = scale_rgb(base_rgb, scale);
            key_colors[idx] = final_rgb;
            hardware_leds[key.led_index] = final_rgb;
        }
    }

    fn sample_color(
        &self,
        cfg: &EffectConfig,
        magic: &MagicState,
        key: &KeyDef,
        cx: f32,
        cy: f32,
        rect_dist: f32,
    ) -> [u8; 3] {
        match cfg.color_mode {
            ColorMode::Static => cfg.static_color,
            ColorMode::MultiColor => {
                let phase = self.cumulative_distance_u * 0.22 + rect_dist * 0.38;
                sample_palette(&cfg.multi_colors, phase)
            }
            ColorMode::Magic => {
                let (kx, ky) = key.center();
                let dir_bias = (kx - cx) * magic.last_dir.0 + (ky - cy) * magic.last_dir.1;
                let hue = (magic.current_hue + rect_dist * magic.hue_spread + dir_bias * 14.0)
                    .rem_euclid(360.0);
                hsv_to_rgb(hue, magic.current_sat, 1.0)
            }
        }
    }
}

fn key_glow_weight(key: &KeyDef, cx: f32, cy: f32, radius: f32, neighbor_dim: f32) -> f32 {
    if key.contains(cx, cy) {
        return 1.0;
    }
    let dist = key.distance_to_rect(cx, cy);
    if dist >= radius {
        return 0.0;
    }
    let norm = (1.0 - dist / radius).clamp(0.0, 1.0);
    neighbor_dim * norm.powf(1.55)
}
