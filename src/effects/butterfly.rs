use std::f32::consts::TAU;

use crate::audio::AudioSnapshot;
use crate::device::layout::KeyboardLayout;
use crate::effects::{ColorMode, EffectConfig, MagicState, hsv_to_rgb, lerp_rgb, scale_rgb};

pub const MAX_PARTICLES: usize = 52;

#[derive(Debug, Clone, Copy)]
pub enum ParticleKind {
    BassEmber,
    TrebleSpark,
}

#[derive(Debug, Clone, Copy)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub lifetime: f32,
    pub radius: f32,
    pub intensity: f32,
    pub kind: ParticleKind,
    pub hue_offset: f32,
}

impl Particle {
    pub fn alpha(&self) -> f32 {
        let t = (self.age / self.lifetime.max(0.01)).clamp(0.0, 1.0);
        let attack = (t / 0.12).min(1.0);
        let tail = (1.0 - t).powf(1.45);
        attack * tail * self.intensity
    }
}

pub(crate) struct ButterflyState {
    flap_phase: f32,
    wave_phase: f32,
    particle_spawn_acc: f32,
    beat_cooldown: f32,
}

impl ButterflyState {
    pub fn new() -> Self {
        Self {
            flap_phase: 0.0,
            wave_phase: 0.0,
            particle_spawn_acc: 0.0,
            beat_cooldown: 0.0,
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
        particles: &mut Vec<Particle>,
        key_colors: &mut [[u8; 3]],
        hardware_leds: &mut [[u8; 3]; 128],
    ) {
        let bass_react = cfg.reactors.bass.evaluate(audio.bass_level);
        let mid_react = cfg.reactors.mid.evaluate(audio.mid_level);
        let high_react = cfg.reactors.high.evaluate(audio.high_level);

        let beat_drive = if bass_react > 0.0 {
            audio.beat_pulse * (0.35 + 0.65 * bass_react)
        } else {
            0.0
        };
        let treble_drive = if high_react > 0.0 {
            audio.treble_pulse * (0.35 + 0.65 * high_react)
        } else {
            0.0
        };
        let reacted_overall =
            (bass_react * 0.45 + mid_react * 0.30 + high_react * 0.25).clamp(0.0, 1.0);

        magic.on_audio(audio, dt, cfg.magic_reactivity);
        magic.step_smooth(dt);

        // Idle butterfly gently flaps; music above cutoff accelerates & widens the flap proportionally.
        let flap_rate = cfg.flap_speed * (2.2 + bass_react * 4.2 + beat_drive * 3.0);
        self.flap_phase = (self.flap_phase + dt * flap_rate) % TAU;
        self.wave_phase = (self.wave_phase + dt * (5.2 + high_react * 13.0)) % TAU;
        self.beat_cooldown = (self.beat_cooldown - dt).max(0.0);

        let flap_wave = 0.5 + 0.5 * self.flap_phase.sin();
        let audio_flare = bass_react * 0.38 + beat_drive * 0.28 + mid_react * 0.16;

        for p in particles.iter_mut() {
            p.x += p.vx * dt;
            p.y += p.vy * dt;
            p.vx *= 1.0 - (1.1 * dt).min(0.3);
            p.vy *= 1.0 - (1.1 * dt).min(0.3);
            p.age += dt;
        }
        particles.retain(|p| {
            p.age < p.lifetime
                && p.x >= -1.0
                && p.x <= layout.width_u + 1.0
                && p.y >= -1.0
                && p.y <= layout.height_u + 1.0
        });

        // Only emit particles when audio components exceed their configured cutoffs.
        if audio.is_playing && cfg.particle_spread > 0.01 && reacted_overall > 0.005 {
            if bass_react > 0.0
                && (beat_drive > 0.18 || bass_react > 0.45)
                && self.beat_cooldown <= 0.0
            {
                self.beat_cooldown = 0.11;
                let burst_count = (1.0 + bass_react * 7.0 + beat_drive * 3.0).round() as usize;
                for _ in 0..burst_count.min(10) {
                    spawn_particle(
                        particles,
                        magic,
                        layout,
                        ParticleKind::BassEmber,
                        cfg.particle_spread,
                        bass_react,
                        high_react,
                    );
                }
            }

            let spark_drive = (high_react * 26.0 + treble_drive * 30.0 + mid_react * 10.0)
                * cfg.particle_spread;
            self.particle_spawn_acc += spark_drive * dt;
            while self.particle_spawn_acc >= 1.0 {
                self.particle_spawn_acc -= 1.0;
                spawn_particle(
                    particles,
                    magic,
                    layout,
                    ParticleKind::TrebleSpark,
                    cfg.particle_spread,
                    bass_react,
                    high_react,
                );
            }
        } else {
            self.particle_spawn_acc = 0.0;
        }

        let (body_col, wing_inner_col, wing_outer_col, accent_col) = palette_roles(cfg, magic);

        key_colors.fill([0, 0, 0]);
        hardware_leds.fill([0, 0, 0]);
        let master_bright = cfg.brightness.clamp(0.0, 1.0);

        let stereo_balance = if audio.left_energy + audio.right_energy > 0.02 {
            (audio.left_energy - audio.right_energy) / (audio.left_energy + audio.right_energy)
        } else {
            0.0
        };

        let (center_x, center_y) = layout.visual_center_u;
        let (half_w, half_h) = layout.half_extents_u;

        for (idx, key) in layout.keys.iter().enumerate() {
            let (kx, ky) = key.center();
            let rel_x = kx - center_x;
            let rel_y = ky - center_y;
            let abs_x = rel_x.abs();

            let side_react = if cfg.stereo_wings && mid_react > 0.0 {
                let bias = if rel_x < 0.0 { stereo_balance } else { -stereo_balance };
                (mid_react * (1.0 + bias * 0.40)).clamp(0.0, 1.2)
            } else {
                mid_react
            };

            // 1) Butterfly Spine / Thorax / Abdomen
            let spine_width = 0.66 + bass_react * 0.26;
            let body_h = 2.25 + bass_react * 0.40;
            let body_weight = if abs_x < spine_width && rel_y.abs() < body_h {
                let x_fall = 1.0 - (abs_x / spine_width);
                let y_fall = 1.0 - (rel_y.abs() / body_h) * 0.45;
                let base_body = 0.56 + bass_react * 0.36 + beat_drive * 0.22;
                ((x_fall * y_fall).powf(0.85) * base_body).clamp(0.0, 1.0)
            } else {
                0.0
            };

            // 2) Flapping Left & Right Wings (Upper Forewing + Lower Hindwing)
            let wing_span_scale =
                (0.72 + 0.34 * flap_wave + audio_flare + side_react * 0.16).clamp(0.62, 1.65);

            let fore_d = elliptical_lobe_dist(
                abs_x,
                rel_y,
                2.45 * wing_span_scale,
                -0.82,
                2.05 * wing_span_scale,
                1.22,
                -0.24,
            );
            let hind_d = elliptical_lobe_dist(
                abs_x,
                rel_y,
                1.95 * wing_span_scale,
                1.08,
                1.55 * wing_span_scale,
                1.02,
                0.22,
            );

            let wing_d = fore_d.min(hind_d);
            let wing_intensity = if wing_d < 1.06 && abs_x > 0.32 {
                let core = (1.0 - (wing_d / 1.06)).clamp(0.0, 1.0).powf(1.20);
                let flap_shimmer = 0.72 + 0.28 * flap_wave;
                let music_boost =
                    0.55 + side_react * 0.30 + bass_react * 0.20 + beat_drive * 0.15;
                (core * flap_shimmer * music_boost).clamp(0.0, 1.0)
            } else {
                0.0
            };

            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;

            if wing_intensity > 0.005 {
                let tip_t = (wing_d / 1.12).clamp(0.0, 1.0);
                let wing_col = lerp_rgb(wing_inner_col, wing_outer_col, tip_t);
                acc_r += f32::from(wing_col[0]) * wing_intensity;
                acc_g += f32::from(wing_col[1]) * wing_intensity;
                acc_b += f32::from(wing_col[2]) * wing_intensity;
            }

            if body_weight > 0.005 {
                acc_r += f32::from(body_col[0]) * body_weight;
                acc_g += f32::from(body_col[1]) * body_weight;
                acc_b += f32::from(body_col[2]) * body_weight;
            }

            // 3) Spreading Audio Particles
            for p in particles.iter() {
                let dist = key.distance_to_rect(p.x, p.y);
                if dist < p.radius {
                    let falloff = (1.0 - dist / p.radius).powf(1.65);
                    let w = p.alpha() * falloff;
                    if w > 0.005 {
                        let p_col = particle_color(cfg, magic, accent_col, body_col, p);
                        acc_r += f32::from(p_col[0]) * w;
                        acc_g += f32::from(p_col[1]) * w;
                        acc_b += f32::from(p_col[2]) * w;
                    }
                }
            }

            // 4) Outer Disturbance on Sound Elements
            let sound_drive = (high_react * 0.85 + treble_drive * 0.55 + mid_react * 0.30)
                * cfg.outer_disturbance;
            if audio.is_playing && sound_drive > 0.005 {
                let radial_norm = ((abs_x / half_w.max(1.0)).powi(2) + (rel_y / half_h.max(1.0)).powi(2)).sqrt();
                if radial_norm > 0.62 {
                    let outer_mask = ((radial_norm - 0.62) / 0.55).clamp(0.0, 1.0);
                    let angle = rel_y.atan2(rel_x);
                    let key_hash = ((key.led_index as f32) * 1.731).sin();

                    let ripple =
                        0.5 + 0.5 * (angle * 4.0 - self.wave_phase + radial_norm * 3.5).sin();
                    let jitter = 0.5 + 0.5 * (self.wave_phase * 2.3 + key_hash * 5.0).cos();

                    let dist_w = (outer_mask * (0.45 * ripple + 0.55 * jitter) * sound_drive)
                        .clamp(0.0, 0.96);
                    if dist_w > 0.01 {
                        let d_col = match cfg.color_mode {
                            ColorMode::Magic => hsv_to_rgb(
                                (magic.current_hue + 140.0 + angle.to_degrees() * 0.35)
                                    .rem_euclid(360.0),
                                magic.current_sat,
                                1.0,
                            ),
                            _ => accent_col,
                        };
                        acc_r += f32::from(d_col[0]) * dist_w;
                        acc_g += f32::from(d_col[1]) * dist_w;
                        acc_b += f32::from(d_col[2]) * dist_w;
                    }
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

fn spawn_particle(
    particles: &mut Vec<Particle>,
    magic: &mut MagicState,
    layout: &KeyboardLayout,
    kind: ParticleKind,
    spread: f32,
    bass_react: f32,
    high_react: f32,
) {
    if particles.len() >= MAX_PARTICLES
        && let Some((oldest_idx, _)) = particles
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| (a.age / a.lifetime).total_cmp(&(b.age / b.lifetime)))
    {
        particles.swap_remove(oldest_idx);
    }

    let (center_x, center_y) = layout.visual_center_u;
    let side = if magic.next_f32() < 0.5 { -1.0 } else { 1.0 };
    let lobe_y = if magic.next_f32() < 0.58 {
        -0.3 - magic.next_f32() * 1.65
    } else {
        0.35 + magic.next_f32() * 1.45
    };

    let start_x = center_x + side * (2.1 + magic.next_f32() * 1.4);
    let start_y = center_y + lobe_y;

    let dir_x = start_x - center_x;
    let dir_y = (start_y - center_y) * 0.72 + (magic.next_f32() - 0.5) * 0.8;
    let len = (dir_x * dir_x + dir_y * dir_y).sqrt().max(0.1);

    let (speed, lifetime, radius, intensity) = match kind {
        ParticleKind::BassEmber => (
            (4.0 + bass_react * 5.2 + magic.next_f32() * 2.0) * spread,
            0.50 + magic.next_f32() * 0.35,
            0.95 + bass_react * 0.45,
            0.35 + bass_react * 0.65,
        ),
        ParticleKind::TrebleSpark => (
            (5.6 + high_react * 6.5 + magic.next_f32() * 2.5) * spread,
            0.35 + magic.next_f32() * 0.28,
            0.72 + high_react * 0.28,
            0.30 + high_react * 0.70,
        ),
    };

    particles.push(Particle {
        x: start_x,
        y: start_y,
        vx: (dir_x / len) * speed,
        vy: (dir_y / len) * speed,
        age: 0.0,
        lifetime,
        radius,
        intensity,
        kind,
        hue_offset: (magic.next_f32() - 0.5) * 55.0,
    });
}

fn palette_roles(
    cfg: &EffectConfig,
    magic: &MagicState,
) -> ([u8; 3], [u8; 3], [u8; 3], [u8; 3]) {
    match cfg.color_mode {
        ColorMode::Static => {
            let c = cfg.static_color;
            let core = lerp_rgb(c, [255, 255, 255], 0.35);
            let outer = scale_rgb(c, 0.85);
            let accent = lerp_rgb(c, [255, 255, 255], 0.20);
            (core, c, outer, accent)
        }
        ColorMode::MultiColor => {
            let p = &cfg.multi_colors;
            let c0 = *p.first().unwrap_or(&[255, 175, 40]);
            let c1 = *p.get(1).unwrap_or(&c0);
            let c2 = *p.get(2).unwrap_or(&c1);
            let accent = *p.last().unwrap_or(&c2);
            (c0, c1, c2, accent)
        }
        ColorMode::Magic => {
            let h = magic.current_hue;
            let s = magic.current_sat;
            let body = hsv_to_rgb((h - 32.0).rem_euclid(360.0), (s * 0.85).min(1.0), 1.0);
            let wing_in = hsv_to_rgb(h, s, 1.0);
            let wing_out = hsv_to_rgb((h + 52.0).rem_euclid(360.0), s, 1.0);
            let accent = hsv_to_rgb((h + 145.0).rem_euclid(360.0), 1.0, 1.0);
            (body, wing_in, wing_out, accent)
        }
    }
}

fn particle_color(
    cfg: &EffectConfig,
    magic: &MagicState,
    accent_col: [u8; 3],
    body_col: [u8; 3],
    p: &Particle,
) -> [u8; 3] {
    match cfg.color_mode {
        ColorMode::Static | ColorMode::MultiColor => match p.kind {
            ParticleKind::BassEmber => body_col,
            ParticleKind::TrebleSpark => accent_col,
        },
        ColorMode::Magic => hsv_to_rgb(
            (magic.current_hue + 135.0 + p.hue_offset).rem_euclid(360.0),
            1.0,
            1.0,
        ),
    }
}

fn elliptical_lobe_dist(
    abs_x: f32,
    rel_y: f32,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    angle_rad: f32,
) -> f32 {
    let dx = abs_x - cx;
    let dy = rel_y - cy;
    let (s, c) = angle_rad.sin_cos();
    let u = dx * c + dy * s;
    let v = -dx * s + dy * c;
    ((u / rx.max(0.1)).powi(2) + (v / ry.max(0.1)).powi(2)).sqrt()
}
