use std::f32::consts::TAU;
use std::ops::ControlFlow;

use evofox_ronin_rgb::audio::analyzer::{FFT_SIZE, HOP_SIZE, SAMPLE_RATE, SpectralProcessor};
use evofox_ronin_rgb::audio::backend::Stereo48kConverter;
use evofox_ronin_rgb::audio::VoiceModelKind;

fn synth_sine(freq_hz: f32, amp: f32, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / SAMPLE_RATE as f32;
        let s = (TAU * freq_hz * t).sin() * amp;
        out.push(s);
        out.push(s);
    }
    out
}

#[test]
fn silence_keeps_playing_false_and_energies_zero() {
    let mut proc = SpectralProcessor::new();
    let zeros = vec![0.0f32; FFT_SIZE * 2];
    let snap = proc.push_stereo_chunk(&zeros, false, 1.0).unwrap();
    assert!(!snap.is_playing);
    assert!(snap.overall < 0.01);
    assert_eq!(snap.voice_level, 0.0);
}

#[test]
fn fft_distinguishes_bass_mid_and_high_frequencies() {
    let mut bass_proc = SpectralProcessor::new();
    let bass_pcm = synth_sine(70.0, 0.5, FFT_SIZE * 2);
    let bass_snap = bass_proc.push_stereo_chunk(&bass_pcm, false, 1.0).unwrap();
    assert!(bass_snap.is_playing);
    assert!(bass_snap.bass_level > bass_snap.mid_level && bass_snap.bass_level > bass_snap.high_level);

    let mut mid_proc = SpectralProcessor::new();
    let mid_pcm = synth_sine(800.0, 0.5, FFT_SIZE * 2);
    let mid_snap = mid_proc.push_stereo_chunk(&mid_pcm, false, 1.0).unwrap();
    assert!(mid_snap.mid_level > mid_snap.bass_level && mid_snap.mid_level > mid_snap.high_level);

    let mut high_proc = SpectralProcessor::new();
    let high_pcm = synth_sine(6500.0, 0.5, FFT_SIZE * 2);
    let high_snap = high_proc.push_stereo_chunk(&high_pcm, false, 1.0).unwrap();
    assert!(high_snap.high_level > high_snap.bass_level && high_snap.high_level > high_snap.mid_level);
}

#[test]
fn volume_changes_cancel_out_while_bass_drops_spike_above_baseline() {
    let run_at_volume = |vol: f32| {
        let mut proc = SpectralProcessor::new();
        let steady = synth_sine(70.0, 0.4 * vol, FFT_SIZE * 6);
        let steady_snap = proc.push_stereo_chunk(&steady, false, 1.0).unwrap();
        let drop = synth_sine(70.0, 1.28 * vol, HOP_SIZE * 3);
        let drop_snap = proc.push_stereo_chunk(&drop, false, 1.0).unwrap();
        (steady_snap.bass_level, drop_snap.bass_level)
    };

    let (steady_low_vol, drop_low_vol) = run_at_volume(0.15);
    let (steady_mid_vol, drop_mid_vol) = run_at_volume(0.50);
    let (steady_high_vol, drop_high_vol) = run_at_volume(1.00);

    assert!(steady_low_vol < 30.0 && steady_mid_vol < 30.0 && steady_high_vol < 30.0);
    assert!(
        (steady_low_vol - steady_high_vol).abs() < 2.5,
        "levels should be volume-independent: {steady_low_vol} vs {steady_high_vol}"
    );
    assert!(drop_low_vol > 34.0 && drop_mid_vol > 34.0 && drop_high_vol > 34.0);
    assert!(
        (drop_low_vol - drop_high_vol).abs() < 3.0,
        "drop levels should be volume-independent: {drop_low_vol} vs {drop_high_vol}"
    );
}

#[test]
fn rnnoise_voice_model_detects_harmonic_speech_vs_pure_subbass() {
    let mut bass_proc = SpectralProcessor::new();
    let sub_bass = synth_sine(55.0, 0.5, FFT_SIZE * 3);
    let bass_snap = bass_proc.push_stereo_chunk(&sub_bass, false, 1.0).unwrap();

    let frames = FFT_SIZE * 4;
    let mut speech_like = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env = 0.5 + 0.5 * (TAU * 4.0 * t).sin();
        let s = env
            * 0.35
            * ((TAU * 165.0 * t).sin()
                + 0.7 * (TAU * 330.0 * t).sin()
                + 0.5 * (TAU * 495.0 * t).sin()
                + 0.4 * (TAU * 990.0 * t).sin()
                + 0.25 * (TAU * 1485.0 * t).sin());
        speech_like.push(s);
        speech_like.push(s);
    }
    for model in [
        VoiceModelKind::Hybrid,
        VoiceModelKind::Earshot,
        VoiceModelKind::Rnnoise,
    ] {
        let mut voice_proc_m = SpectralProcessor::new();
        let v_snap = voice_proc_m
            .push_stereo_chunk_with_model(&speech_like, false, 1.0, model)
            .unwrap();
        assert!(
            v_snap.voice_level > bass_snap.voice_level + 3.0,
            "{:?} voice level ({}) should exceed pure sub-bass ({}) [earshot={}, rnnoise={}]",
            model,
            v_snap.voice_level,
            bass_snap.voice_level,
            v_snap.earshot_prob,
            v_snap.rnnoise_prob
        );
    }
}

#[test]
fn converter_upsamples_mono_44100_to_stereo_48000() {
    let mut conv = Stereo48kConverter::new(44_100, 1);
    let input: Vec<f32> = (0..44_100)
        .map(|i| (i as f32 / 44_100.0 * 440.0 * TAU).sin())
        .collect();

    let mut total_stereo_frames = 0usize;
    let _ = conv.push_f32(&input, |hop| {
        assert_eq!(hop.len(), HOP_SIZE * 2);
        for &[l, r] in hop.as_chunks::<2>().0 {
            assert!((l - r).abs() < 1e-5, "mono should duplicate cleanly to L/R");
        }
        total_stereo_frames += hop.len() / 2;
        ControlFlow::Continue(())
    });

    assert!(
        (total_stereo_frames as isize - 48_000).abs() <= HOP_SIZE as isize,
        "expected ~48000 stereo frames, got {total_stereo_frames}"
    );
}
