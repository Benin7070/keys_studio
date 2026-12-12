use std::ops::ControlFlow;
use std::sync::mpsc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, SizedSample, StreamConfig};

use crate::audio::{AudioSourceMode, HOP_SIZE, SAMPLE_RATE};

/// Converts interleaved PCM samples from any channel count and sample rate into
/// `48_000 Hz` interleaved stereo `f32` chunks of `HOP_SIZE * 2` floats (`512` frames).
pub struct Stereo48kConverter {
    in_channels: usize,
    step: f64,
    phase: f64,
    prev_l: f32,
    prev_r: f32,
    has_prev: bool,
    out_buf: Vec<f32>,
}

impl Stereo48kConverter {
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        let ch = usize::from(channels.max(1));
        let sr = sample_rate.max(8_000) as f64;
        Self {
            in_channels: ch,
            step: sr / SAMPLE_RATE as f64,
            phase: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            has_prev: false,
            out_buf: Vec::with_capacity(HOP_SIZE * 2),
        }
    }

    pub fn push_f32(&mut self, samples: &[f32], mut on_hop: impl FnMut(&[f32]) -> ControlFlow<()>) -> ControlFlow<()> {
        for frame in samples.chunks_exact(self.in_channels) {
            let l = frame[0];
            let r = if self.in_channels >= 2 { frame[1] } else { l };

            if !self.has_prev {
                self.prev_l = l;
                self.prev_r = r;
                self.has_prev = true;
                self.out_buf.push(l);
                self.out_buf.push(r);
                if self.out_buf.len() >= HOP_SIZE * 2 {
                    if on_hop(&self.out_buf).is_break() {
                        return ControlFlow::Break(());
                    }
                    self.out_buf.clear();
                }
                continue;
            }

            // Advance output phase across the segment `[prev, cur]`.
            while self.phase <= 1.0 {
                let t = self.phase as f32;
                let ol = self.prev_l + (l - self.prev_l) * t;
                let or = self.prev_r + (r - self.prev_r) * t;
                self.out_buf.push(ol);
                self.out_buf.push(or);
                if self.out_buf.len() >= HOP_SIZE * 2 {
                    if on_hop(&self.out_buf).is_break() {
                        return ControlFlow::Break(());
                    }
                    self.out_buf.clear();
                }
                self.phase += self.step;
            }

            self.phase -= 1.0;
            self.prev_l = l;
            self.prev_r = r;
        }
        ControlFlow::Continue(())
    }
}

/// Captures system audio or microphone until `on_chunk` returns `ControlFlow::Break(())`,
/// outputting `48_000 Hz` interleaved stereo `f32` PCM (`HOP_SIZE * 2` floats per chunk).
pub fn run_capture_session<F>(mode: AudioSourceMode, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[f32], &str) -> ControlFlow<()>,
{
    #[cfg(target_os = "linux")]
    {
        match linux_parec::run_parec_capture(mode, &mut on_chunk) {
            Ok(()) => return Ok(()),
            Err(linux_parec::ParecUnavailable::NotInstalled) => {
                // Fall back to CPAL (ALSA/PipeWire/JACK) on minimal Linux environments without parec.
            }
            Err(linux_parec::ParecUnavailable::StreamError(e)) => return Err(e),
        }
    }

    run_cpal_capture(mode, on_chunk)
}

#[cfg(target_os = "linux")]
mod linux_parec {
    use super::*;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    pub enum ParecUnavailable {
        NotInstalled,
        StreamError(String),
    }

    fn resolve_device(mode: AudioSourceMode) -> (String, String) {
        match mode {
            AudioSourceMode::Microphone => {
                ("@DEFAULT_SOURCE@".to_string(), "Default Microphone".to_string())
            }
            AudioSourceMode::SystemLoopback => {
                if let Ok(out) = Command::new("pactl").arg("get-default-sink").output()
                    && out.status.success()
                {
                    let sink = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !sink.is_empty() {
                        let monitor = format!("{sink}.monitor");
                        return (monitor, sink);
                    }
                }
                (
                    "@DEFAULT_MONITOR@".to_string(),
                    "System Output Monitor".to_string(),
                )
            }
        }
    }

    fn spawn_parec(device: &str) -> Result<Child, ParecUnavailable> {
        Command::new("parec")
            .args([
                "--raw",
                "--format=float32le",
                "--rate=48000",
                "--channels=2",
                "--latency-msec=15",
                "-d",
                device,
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    ParecUnavailable::NotInstalled
                } else {
                    ParecUnavailable::StreamError(format!("Failed to launch parec: {e}"))
                }
            })
    }

    pub fn run_parec_capture<F>(mode: AudioSourceMode, on_chunk: &mut F) -> Result<(), ParecUnavailable>
    where
        F: FnMut(&[f32], &str) -> ControlFlow<()>,
    {
        let (active_device, pretty_label) = resolve_device(mode);
        let mut child = spawn_parec(&active_device)?;
        let mut stdout = child.stdout.take().expect("parec stdout piped");

        let mut raw_bytes = vec![0u8; HOP_SIZE * 2 * 4];
        let mut floats = vec![0.0f32; HOP_SIZE * 2];
        let mut last_sink_check = Instant::now();
        let mut result = Ok(());

        loop {
            if mode == AudioSourceMode::SystemLoopback
                && last_sink_check.elapsed() >= Duration::from_secs(2)
            {
                last_sink_check = Instant::now();
                let (next_dev, _) = resolve_device(AudioSourceMode::SystemLoopback);
                if next_dev != active_device {
                    break;
                }
            }

            match stdout.read_exact(&mut raw_bytes) {
                Ok(()) => {
                    for (i, &chunk) in raw_bytes.as_chunks::<4>().0.iter().enumerate() {
                        floats[i] = f32::from_le_bytes(chunk);
                    }
                    if on_chunk(&floats, &pretty_label).is_break() {
                        break;
                    }
                }
                Err(err) => {
                    result = Err(ParecUnavailable::StreamError(format!(
                        "Audio stream closed: {err}"
                    )));
                    break;
                }
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        result
    }
}

fn select_cpal_device(
    host: &cpal::Host,
    mode: AudioSourceMode,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig, String), String> {
    match mode {
        AudioSourceMode::SystemLoopback => {
            #[cfg(target_os = "windows")]
            {
                // On Windows WASAPI, opening an input stream on an output device captures system loopback.
                let dev = host
                    .default_output_device()
                    .ok_or_else(|| "No default Windows audio output device found".to_string())?;
                let cfg = dev
                    .default_output_config()
                    .map_err(|e| format!("WASAPI loopback config error: {e}"))?;
                let name = format!("{} (WASAPI Loopback)", dev.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "System Output".to_string()));
                return Ok((dev, cfg, name));
            }

            #[cfg(target_os = "macos")]
            {
                if let Ok(devices) = host.input_devices() {
                    for dev in devices {
                        let name = dev
                            .description()
                            .map(|d| d.name().to_string())
                            .unwrap_or_default();
                        let lower = name.to_ascii_lowercase();
                        if (lower.contains("blackhole")
                            || lower.contains("loopback")
                            || lower.contains("soundflower"))
                            && let Ok(cfg) = dev.default_input_config()
                        {
                            return Ok((dev, cfg, name));
                        }
                    }
                }
                let dev = host
                    .default_input_device()
                    .ok_or_else(|| "No macOS audio input/loopback device found".to_string())?;
                let cfg = dev
                    .default_input_config()
                    .map_err(|e| format!("macOS audio config error: {e}"))?;
                let name = dev
                    .description()
                    .map(|d| d.name().to_string())
                    .unwrap_or_else(|_| "macOS Audio Input".to_string());
                return Ok((dev, cfg, name));
            }

            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                let dev = host
                    .default_input_device()
                    .ok_or_else(|| "No audio input device found".to_string())?;
                let cfg = dev
                    .default_input_config()
                    .map_err(|e| format!("Audio input config error: {e}"))?;
                let name = dev
                    .description()
                    .map(|d| d.name().to_string())
                    .unwrap_or_else(|_| "CPAL Input".to_string());
                Ok((dev, cfg, name))
            }
        }
        AudioSourceMode::Microphone => {
            let dev = host
                .default_input_device()
                .ok_or_else(|| "No default microphone input device found".to_string())?;
            let cfg = dev
                .default_input_config()
                .map_err(|e| format!("Microphone config error: {e}"))?;
            let name = dev
                .description()
                .map(|d| d.name().to_string())
                .unwrap_or_else(|_| "Default Microphone".to_string());
            Ok((dev, cfg, name))
        }
    }
}

fn run_cpal_capture<F>(mode: AudioSourceMode, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[f32], &str) -> ControlFlow<()>,
{
    let host = cpal::default_host();
    let (device, supported_cfg, device_name) = select_cpal_device(&host, mode)?;
    let sample_format = supported_cfg.sample_format();
    let stream_cfg = supported_cfg.config();
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(16);
    let (err_tx, err_rx) = mpsc::sync_channel::<String>(2);

    let stream = match sample_format {
        SampleFormat::F32 => build_cpal_stream::<f32>(&device, stream_cfg, tx, err_tx)?,
        SampleFormat::I16 => build_cpal_stream::<i16>(&device, stream_cfg, tx, err_tx)?,
        SampleFormat::U16 => build_cpal_stream::<u16>(&device, stream_cfg, tx, err_tx)?,
        SampleFormat::I32 => build_cpal_stream::<i32>(&device, stream_cfg, tx, err_tx)?,
        other => return Err(format!("Unsupported CPAL sample format: {other:?}")),
    };

    stream
        .play()
        .map_err(|e| format!("Failed to start audio stream: {e}"))?;

    loop {
        if let Ok(err) = err_rx.try_recv() {
            return Err(err);
        }
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(chunk) => {
                if on_chunk(&chunk, &device_name).is_break() {
                    return Ok(());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Periodically probe break signal even when OS callback is silent/idle.
                if on_chunk(&[], &device_name).is_break() {
                    return Ok(());
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Audio capture stream disconnected".to_string());
            }
        }
    }
}

fn build_cpal_stream<T>(
    device: &cpal::Device,
    cfg: StreamConfig,
    tx: mpsc::SyncSender<Vec<f32>>,
    err_tx: mpsc::SyncSender<String>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample,
    f32: cpal::FromSample<T>,
{
    let mut converter = Stereo48kConverter::new(cfg.sample_rate, cfg.channels);
    let mut tmp = Vec::with_capacity(1024);

    device
        .build_input_stream(
            cfg,
            move |data: &[T], _| {
                tmp.clear();
                tmp.extend(data.iter().map(|&s| s.to_sample::<f32>()));
                let _ = converter.push_f32(&tmp, |hop| {
                    let _ = tx.try_send(hop.to_vec());
                    ControlFlow::Continue(())
                });
            },
            move |err| {
                let _ = err_tx.try_send(format!("CPAL stream error: {err}"));
            },
            None,
        )
        .map_err(|e| format!("Failed to open audio stream: {e}"))
}
