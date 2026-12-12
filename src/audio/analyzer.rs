use std::f32::consts::TAU;
use std::ops::ControlFlow;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use nnnoiseless::DenoiseState;
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::audio::backend::run_capture_session;

pub const SAMPLE_RATE: usize = 48_000;
pub const FFT_SIZE: usize = 2048;
pub const HOP_SIZE: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSourceMode {
    SystemLoopback,
    Microphone,
}

impl AudioSourceMode {
    pub fn label(self) -> &'static str {
        match self {
            AudioSourceMode::SystemLoopback => "System Audio (Loopback)",
            AudioSourceMode::Microphone => "Microphone",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceModelKind {
    Hybrid,
    Earshot,
    Rnnoise,
}

impl VoiceModelKind {
    pub fn label(self) -> &'static str {
        match self {
            VoiceModelKind::Hybrid => "Hybrid (Earshot + RNNoise)",
            VoiceModelKind::Earshot => "Earshot minGRU (pykeio)",
            VoiceModelKind::Rnnoise => "RNNoise GRU (jneem)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub high: f32,
    /// Calibrated `0.0..=50.0` volume-independent level readouts for Bass, Mid, and High bands.
    pub bass_level: f32,
    pub mid_level: f32,
    pub high_level: f32,
    pub overall: f32,
    pub left_energy: f32,
    pub right_energy: f32,
    pub beat_pulse: f32,
    pub treble_pulse: f32,
    /// Neural voice probability (`0.0..=1.0`) from `earshot` (`pykeio/earshot`).
    pub earshot_prob: f32,
    /// Neural voice probability (`0.0..=1.0`) from `nnnoiseless` (RNNoise).
    pub rnnoise_prob: f32,
    /// Active selected model voice probability (`0.0..=1.0`).
    pub voice_prob: f32,
    /// Normalized real-time voice amplitude (`0.0..=1.0`).
    pub voice_energy: f32,
    /// Calibrated `0.0..=50.0` voice level readout.
    pub voice_level: f32,
    pub bands: [f32; 12],
    pub is_playing: bool,
    pub capturing: bool,
    pub source_label: String,
    pub last_error: Option<String>,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            high: 0.0,
            bass_level: 0.0,
            mid_level: 0.0,
            high_level: 0.0,
            overall: 0.0,
            left_energy: 0.0,
            right_energy: 0.0,
            beat_pulse: 0.0,
            treble_pulse: 0.0,
            earshot_prob: 0.0,
            rnnoise_prob: 0.0,
            voice_prob: 0.0,
            voice_energy: 0.0,
            voice_level: 0.0,
            bands: [0.0; 12],
            is_playing: false,
            capturing: false,
            source_label: "Idle".to_string(),
            last_error: None,
        }
    }
}

struct ControlState {
    active: bool,
    source_mode: AudioSourceMode,
    voice_model: VoiceModelKind,
    auto_gain: bool,
    sensitivity: f32,
    shutdown: bool,
}

pub struct AudioAnalyzer {
    ctrl: Arc<(Mutex<ControlState>, Condvar)>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
    worker: Option<JoinHandle<()>>,
}

impl AudioAnalyzer {
    pub fn start() -> Self {
        let ctrl = Arc::new((
            Mutex::new(ControlState {
                active: false,
                source_mode: AudioSourceMode::SystemLoopback,
                voice_model: VoiceModelKind::Hybrid,
                auto_gain: false,
                sensitivity: 1.0,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let snapshot = Arc::new(Mutex::new(AudioSnapshot::default()));

        let ctrl_c = Arc::clone(&ctrl);
        let snap_c = Arc::clone(&snapshot);
        let worker = thread::Builder::new()
            .name("audio-fft-analyzer".to_string())
            .spawn(move || audio_worker_loop(ctrl_c, snap_c))
            .expect("failed to spawn audio worker thread");

        Self {
            ctrl,
            snapshot,
            worker: Some(worker),
        }
    }

    pub fn configure(
        &self,
        active: bool,
        source_mode: AudioSourceMode,
        voice_model: VoiceModelKind,
        auto_gain: bool,
        sensitivity: f32,
    ) {
        let (lock, cvar) = &*self.ctrl;
        let mut g = lock.lock().unwrap();
        let changed = g.active != active || g.source_mode != source_mode;
        g.active = active;
        g.source_mode = source_mode;
        g.voice_model = voice_model;
        g.auto_gain = auto_gain;
        g.sensitivity = sensitivity;
        if changed {
            cvar.notify_all();
        }
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.snapshot.lock().unwrap().clone()
    }
}

impl Drop for AudioAnalyzer {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.ctrl;
            let mut g = lock.lock().unwrap();
            g.shutdown = true;
            g.active = false;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

pub struct SpectralProcessor {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    mono_ring: Vec<f32>,
    left_ring: Vec<f32>,
    right_ring: Vec<f32>,
    ring_pos: usize,
    samples_since_hop: usize,
    fft_buf: Vec<Complex<f32>>,
    // Slow loudness baseline so frequency levels stay independent of playback volume.
    long_rms: f32,
    norm_bass_avg: f32,
    norm_mid_avg: f32,
    norm_high_avg: f32,
    smooth_bass: f32,
    smooth_mid: f32,
    smooth_high: f32,
    smooth_left: f32,
    smooth_right: f32,
    beat_pulse: f32,
    treble_pulse: f32,
    smooth_bands: [f32; 12],
    last_nonzero_at: Option<Instant>,
    // Real-time RNNoise neural voice detector & denoiser (48 kHz, 480 samples = 10 ms).
    denoise: Box<DenoiseState<'static>>,
    voice_chunk: Vec<f32>,
    voice_out: [f32; DenoiseState::FRAME_SIZE],
    voice_primed: bool,
    smooth_rnnoise_prob: f32,
    last_rnnoise_rms: f32,
    // Real-time Earshot minGRU neural VAD (16 kHz, 256 samples = 16 ms, 3:1 decimation from 48 kHz).
    earshot: Box<earshot::Detector>,
    decim_acc: f32,
    decim_count: usize,
    earshot_buf: [f32; earshot::FRAME_SIZE],
    earshot_pos: usize,
    smooth_earshot_prob: f32,
    vocal_band_norm: f32,
    voice_model: VoiceModelKind,
    smooth_voice_prob: f32,
    smooth_voice_energy: f32,
}

impl SpectralProcessor {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (TAU * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();

        Self {
            fft,
            window,
            mono_ring: vec![0.0; FFT_SIZE],
            left_ring: vec![0.0; FFT_SIZE],
            right_ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            samples_since_hop: 0,
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            long_rms: 0.0,
            norm_bass_avg: 0.0,
            norm_mid_avg: 0.0,
            norm_high_avg: 0.0,
            smooth_bass: 0.0,
            smooth_mid: 0.0,
            smooth_high: 0.0,
            smooth_left: 0.0,
            smooth_right: 0.0,
            beat_pulse: 0.0,
            treble_pulse: 0.0,
            smooth_bands: [0.0; 12],
            last_nonzero_at: None,
            denoise: DenoiseState::new(),
            voice_chunk: Vec::with_capacity(DenoiseState::FRAME_SIZE),
            voice_out: [0.0; DenoiseState::FRAME_SIZE],
            voice_primed: false,
            smooth_rnnoise_prob: 0.0,
            last_rnnoise_rms: 0.0,
            earshot: earshot::Detector::default_boxed(),
            decim_acc: 0.0,
            decim_count: 0,
            earshot_buf: [0.0; earshot::FRAME_SIZE],
            earshot_pos: 0,
            smooth_earshot_prob: 0.0,
            vocal_band_norm: 0.0,
            voice_model: VoiceModelKind::Hybrid,
            smooth_voice_prob: 0.0,
            smooth_voice_energy: 0.0,
        }
    }

    pub fn push_stereo_chunk(
        &mut self,
        interleaved: &[f32],
        auto_gain: bool,
        sensitivity: f32,
    ) -> Option<AudioSnapshot> {
        self.push_stereo_chunk_with_model(interleaved, auto_gain, sensitivity, self.voice_model)
    }

    pub fn push_stereo_chunk_with_model(
        &mut self,
        interleaved: &[f32],
        auto_gain: bool,
        sensitivity: f32,
        voice_model: VoiceModelKind,
    ) -> Option<AudioSnapshot> {
        self.voice_model = voice_model;
        let mut latest = None;
        for &[l, r] in interleaved.as_chunks::<2>().0 {
            let mono = 0.5 * (l + r);
            self.left_ring[self.ring_pos] = l;
            self.right_ring[self.ring_pos] = r;
            self.mono_ring[self.ring_pos] = mono;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
            self.samples_since_hop += 1;

            self.voice_chunk.push(mono);
            if self.voice_chunk.len() == DenoiseState::FRAME_SIZE {
                self.process_rnnoise_frame();
                self.voice_chunk.clear();
            }

            // 3:1 integer decimation from 48 kHz -> 16 kHz for Earshot minGRU.
            self.decim_acc += mono;
            self.decim_count += 1;
            if self.decim_count == 3 {
                self.earshot_buf[self.earshot_pos] = self.decim_acc / 3.0;
                self.earshot_pos += 1;
                self.decim_acc = 0.0;
                self.decim_count = 0;
                if self.earshot_pos == earshot::FRAME_SIZE {
                    self.process_earshot_frame();
                    self.earshot_pos = 0;
                }
            }

            if self.samples_since_hop >= HOP_SIZE {
                self.samples_since_hop = 0;
                self.update_voice_fusion(sensitivity);
                latest = Some(self.analyze_window(auto_gain, sensitivity));
            }
        }
        latest
    }

    fn process_rnnoise_frame(&mut self) {
        let n = self.voice_chunk.len() as f32;
        let frame_rms = (self.voice_chunk.iter().map(|&s| s * s).sum::<f32>() / n).sqrt();
        if frame_rms < 0.00012 {
            self.smooth_rnnoise_prob *= 0.80;
            self.last_rnnoise_rms *= 0.80;
            return;
        }

        let ref_rms = if self.long_rms > 0.00015 {
            self.long_rms
        } else {
            frame_rms
        }
        .max(0.0002);

        let mut scaled_in = [0.0f32; DenoiseState::FRAME_SIZE];
        for (dst, &src) in scaled_in.iter_mut().zip(self.voice_chunk.iter()) {
            *dst = (src / ref_rms * 4200.0).clamp(-32767.0, 32767.0);
        }

        let prob = self.denoise.process_frame(&mut self.voice_out, &scaled_in);
        if !self.voice_primed {
            self.voice_primed = true;
            return;
        }

        let voice_rms = (self
            .voice_out
            .iter()
            .map(|&s| {
                let norm = s / 4200.0;
                norm * norm
            })
            .sum::<f32>()
            / DenoiseState::FRAME_SIZE as f32)
            .sqrt();

        self.smooth_rnnoise_prob = smooth_env(self.smooth_rnnoise_prob, prob, 0.45, 0.14);
        self.last_rnnoise_rms = smooth_env(self.last_rnnoise_rms, voice_rms, 0.50, 0.18);
    }

    fn process_earshot_frame(&mut self) {
        let frame_rms = (self.earshot_buf.iter().map(|&s| s * s).sum::<f32>()
            / earshot::FRAME_SIZE as f32)
            .sqrt();
        if frame_rms < 0.00012 {
            self.smooth_earshot_prob *= 0.80;
            return;
        }

        let ref_rms = if self.long_rms > 0.00015 {
            self.long_rms
        } else {
            frame_rms
        }
        .max(0.0002);

        let mut norm_buf = [0.0f32; earshot::FRAME_SIZE];
        for (dst, &src) in norm_buf.iter_mut().zip(self.earshot_buf.iter()) {
            *dst = (src / ref_rms * 0.16).clamp(-1.0, 1.0);
        }

        let score = self.earshot.predict(&norm_buf[..]);
        let prob = score.as_f32();
        self.smooth_earshot_prob = smooth_env(self.smooth_earshot_prob, prob, 0.50, 0.15);
    }

    fn update_voice_fusion(&mut self, sensitivity: f32) {
        let (prob, raw_energy) = match self.voice_model {
            VoiceModelKind::Hybrid => {
                let p = (0.62 * self.smooth_earshot_prob + 0.38 * self.smooth_rnnoise_prob)
                    .clamp(0.0, 1.0);
                let gate = ((p - 0.15) / 0.55).clamp(0.0, 1.0);
                let e = compress_level(
                    self.last_rnnoise_rms * sensitivity * 0.90 * (0.18 + 0.82 * gate),
                );
                (p, e)
            }
            VoiceModelKind::Earshot => {
                let p = self.smooth_earshot_prob;
                let gate = ((p - 0.20) / 0.55).clamp(0.0, 1.0);
                let amp = (self.vocal_band_norm * 0.72 + 0.28).clamp(0.25, 1.8);
                let e = compress_level(amp * gate * sensitivity);
                (p, e)
            }
            VoiceModelKind::Rnnoise => {
                let p = self.smooth_rnnoise_prob;
                let gate = ((p - 0.14) / 0.56).clamp(0.0, 1.0);
                let e = compress_level(
                    self.last_rnnoise_rms * sensitivity * 0.85 * (0.20 + 0.80 * gate),
                );
                (p, e)
            }
        };
        self.smooth_voice_prob = prob;
        self.smooth_voice_energy = smooth_env(self.smooth_voice_energy, raw_energy, 0.52, 0.18);
    }

    pub fn decay_silence(&mut self) {
        self.smooth_bass *= 0.84;
        self.smooth_mid *= 0.84;
        self.smooth_high *= 0.84;
        self.smooth_left *= 0.84;
        self.smooth_right *= 0.84;
        self.beat_pulse *= 0.80;
        self.treble_pulse *= 0.78;
        self.smooth_rnnoise_prob *= 0.82;
        self.last_rnnoise_rms *= 0.82;
        self.smooth_earshot_prob *= 0.82;
        self.smooth_voice_prob *= 0.82;
        self.smooth_voice_energy *= 0.82;
        for b in &mut self.smooth_bands {
            *b *= 0.84;
        }
    }

    pub fn current_snapshot(
        &self,
        capturing: bool,
        source_label: String,
        last_error: Option<String>,
    ) -> AudioSnapshot {
        let overall = (self.smooth_bass * 0.45 + self.smooth_mid * 0.35 + self.smooth_high * 0.25)
            .clamp(0.0, 1.0);
        let is_playing = self
            .last_nonzero_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
            && (overall > 0.015 || self.smooth_voice_energy > 0.015);

        AudioSnapshot {
            high: self.smooth_high,
            bass_level: self.smooth_bass * 50.0,
            mid_level: self.smooth_mid * 50.0,
            high_level: self.smooth_high * 50.0,
            overall,
            left_energy: self.smooth_left,
            right_energy: self.smooth_right,
            beat_pulse: self.beat_pulse,
            treble_pulse: self.treble_pulse,
            earshot_prob: self.smooth_earshot_prob,
            rnnoise_prob: self.smooth_rnnoise_prob,
            voice_prob: self.smooth_voice_prob,
            voice_energy: self.smooth_voice_energy,
            voice_level: self.smooth_voice_energy * 50.0,
            bands: self.smooth_bands,
            is_playing,
            capturing,
            source_label,
            last_error,
        }
    }

    fn analyze_window(&mut self, auto_gain: bool, sensitivity: f32) -> AudioSnapshot {
        let mut rms_sq = 0.0f32;
        let mut l_sq = 0.0f32;
        let mut r_sq = 0.0f32;

        for i in 0..FFT_SIZE {
            let idx = (self.ring_pos + i) % FFT_SIZE;
            let sample = self.mono_ring[idx];
            let l = self.left_ring[idx];
            let r = self.right_ring[idx];
            rms_sq += sample * sample;
            l_sq += l * l;
            r_sq += r * r;
            self.fft_buf[i] = Complex::new(sample * self.window[i], 0.0);
        }

        self.fft.process(&mut self.fft_buf);

        let rms = (rms_sq / FFT_SIZE as f32).sqrt();
        let l_rms = (l_sq / FFT_SIZE as f32).sqrt();
        let r_rms = (r_sq / FFT_SIZE as f32).sqrt();

        // Low silence gate so even quiet playback volume normalizes cleanly, while paused streams snap to 0.
        if rms < 0.00012 {
            self.decay_silence();
            return self.current_snapshot(true, String::new(), None);
        }

        self.last_nonzero_at = Some(Instant::now());

        // Slow loudness baseline cancels overall playback/player volume while preserving dynamic music drops.
        if self.long_rms <= 0.00001 {
            self.long_rms = rms;
        } else {
            let (up_rate, down_rate) = if auto_gain {
                (0.12, 0.03)
            } else {
                (0.025, 0.006)
            };
            let rate = if rms > self.long_rms { up_rate } else { down_rate };
            self.long_rms += (rms - self.long_rms) * rate;
        }
        let ref_rms = self.long_rms.max(0.00015);

        // Per-bin magnitude normalized for Hann-windowed total RMS band energy (Hann coherent gain = 0.5).
        let norm = 4.0 / FFT_SIZE as f32;
        let bin_hz = SAMPLE_RATE as f32 / FFT_SIZE as f32;

        let raw_bass = band_rms(&self.fft_buf, norm, bin_hz, 24.0, 155.0);
        let raw_mid = band_rms(&self.fft_buf, norm, bin_hz, 155.0, 2200.0);
        let raw_high = band_rms(&self.fft_buf, norm, bin_hz, 2200.0, 14000.0);
        self.vocal_band_norm = band_rms(&self.fft_buf, norm, bin_hz, 250.0, 3400.0) / ref_rms;

        let norm_bass = raw_bass / ref_rms;
        let norm_mid = raw_mid / ref_rms;
        let norm_high = raw_high / ref_rms;

        let bass_flux = (norm_bass - self.norm_bass_avg).max(0.0);
        let mid_flux = (norm_mid - self.norm_mid_avg).max(0.0);
        let high_flux = (norm_high - self.norm_high_avg).max(0.0);

        self.norm_bass_avg = self.norm_bass_avg * 0.86 + norm_bass * 0.14;
        self.norm_mid_avg = self.norm_mid_avg * 0.86 + norm_mid * 0.14;
        self.norm_high_avg = self.norm_high_avg * 0.86 + norm_high * 0.14;

        let bass = compress_level((norm_bass * 0.44 + bass_flux * 0.58) * sensitivity);
        let mid = compress_level((norm_mid * 0.48 + mid_flux * 0.52) * sensitivity);
        let high = compress_level((norm_high * 0.62 + high_flux * 0.68) * sensitivity);

        let lr_sum = (l_rms + r_rms).max(0.00015);
        let left_n = (l_rms / lr_sum * 1.4).clamp(0.0, 1.0);
        let right_n = (r_rms / lr_sum * 1.4).clamp(0.0, 1.0);

        if bass_flux > 0.18 && bass > 0.25 {
            self.beat_pulse = self.beat_pulse.max((bass_flux * 1.15).clamp(0.0, 1.0));
        } else {
            self.beat_pulse *= 0.84;
        }

        if high_flux > 0.12 && high > 0.18 {
            self.treble_pulse = self.treble_pulse.max((high_flux * 1.35).clamp(0.0, 1.0));
        } else {
            self.treble_pulse *= 0.80;
        }

        self.smooth_bass = smooth_env(self.smooth_bass, bass, 0.58, 0.18);
        self.smooth_mid = smooth_env(self.smooth_mid, mid, 0.52, 0.20);
        self.smooth_high = smooth_env(self.smooth_high, high, 0.62, 0.24);
        self.smooth_left = smooth_env(self.smooth_left, left_n, 0.50, 0.20);
        self.smooth_right = smooth_env(self.smooth_right, right_n, 0.50, 0.20);

        const EDGES: [f32; 13] = [
            25.0, 50.0, 90.0, 160.0, 280.0, 500.0, 900.0, 1600.0, 2800.0, 5000.0, 8200.0, 11500.0,
            15000.0,
        ];
        for (idx, bar) in self.smooth_bands.iter_mut().enumerate() {
            let e = band_rms(&self.fft_buf, norm, bin_hz, EDGES[idx], EDGES[idx + 1]);
            let tilt = 1.0 + idx as f32 * 0.16;
            let v = compress_level((e / ref_rms) * 0.55 * sensitivity * tilt);
            *bar = smooth_env(*bar, v, 0.58, 0.22);
        }

        self.current_snapshot(true, String::new(), None)
    }
}

impl Default for SpectralProcessor {
    fn default() -> Self {
        Self::new()
    }
}

fn compress_level(score: f32) -> f32 {
    if score <= 0.0 {
        return 0.0;
    }
    (score / (1.0 + score * 0.45)).powf(0.85).clamp(0.0, 1.0)
}

/// Total RMS amplitude across `[low_hz, high_hz]` compensating for Hann window energy factor.
fn band_rms(fft: &[Complex<f32>], norm: f32, bin_hz: f32, low_hz: f32, high_hz: f32) -> f32 {
    let start = ((low_hz / bin_hz).floor() as usize).clamp(1, fft.len() / 2 - 1);
    let end = ((high_hz / bin_hz).ceil() as usize).clamp(start, fft.len() / 2 - 1);

    let mut sum_sq = 0.0f32;
    for bin in &fft[start..=end] {
        let mag = bin.norm() * norm;
        sum_sq += mag * mag;
    }
    (sum_sq * 0.5).sqrt() * 0.82
}

fn smooth_env(current: f32, target: f32, attack: f32, release: f32) -> f32 {
    let rate = if target > current { attack } else { release };
    current + (target - current) * rate
}

fn audio_worker_loop(
    ctrl: Arc<(Mutex<ControlState>, Condvar)>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
) {
    let mut processor = SpectralProcessor::new();

    loop {
        let (shutdown, active, source_mode) = {
            let (lock, cvar) = &*ctrl;
            let mut g = lock.lock().unwrap();
            while !g.active && !g.shutdown {
                *snapshot.lock().unwrap() = AudioSnapshot::default();
                g = cvar.wait(g).unwrap();
            }
            (g.shutdown, g.active, g.source_mode)
        };

        if shutdown {
            break;
        }
        if !active {
            continue;
        }

        let res = run_capture_session(source_mode, |floats, pretty_label| {
            let (should_stop, voice_model, auto_gain, sensitivity) = {
                let (lock, _) = &*ctrl;
                let g = lock.lock().unwrap();
                (
                    g.shutdown || !g.active || g.source_mode != source_mode,
                    g.voice_model,
                    g.auto_gain,
                    g.sensitivity,
                )
            };

            if should_stop {
                return ControlFlow::Break(());
            }

            if !floats.is_empty()
                && let Some(mut snap) = processor.push_stereo_chunk_with_model(
                    floats,
                    auto_gain,
                    sensitivity,
                    voice_model,
                )
            {
                snap.source_label = pretty_label.to_string();
                snap.capturing = true;
                snap.last_error = None;
                *snapshot.lock().unwrap() = snap;
            }
            ControlFlow::Continue(())
        });

        if let Err(err) = res {
            {
                let mut s = snapshot.lock().unwrap();
                s.capturing = false;
                s.last_error = Some(err);
            }
            let (lock, cvar) = &*ctrl;
            let guard = lock.lock().unwrap();
            if !guard.shutdown && guard.active {
                let _ = cvar.wait_timeout(guard, Duration::from_millis(900));
            }
        }
    }
}
