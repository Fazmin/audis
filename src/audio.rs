//! Microphone capture. A dedicated thread owns the cpal stream. The stream is built ahead of
//! time and left paused ("warm"), so pressing the talk key starts recording at once and the
//! first syllable is not lost.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 16_000;
const LEVEL_BINS: usize = 240;

/// Finished recording: 16 kHz mono 16-bit WAV bytes.
pub struct Recording {
    pub wav: Vec<u8>,
    pub secs: f64,
}

/// Recent input peaks (0..1), oldest first, about 50 per second while recording.
#[derive(Default)]
pub struct Levels {
    ring: Mutex<VecDeque<f32>>,
}

impl Levels {
    pub fn recent(&self, n: usize) -> Vec<f32> {
        let r = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let skip = r.len().saturating_sub(n);
        r.iter().skip(skip).copied().collect()
    }

    fn push(&self, v: f32) {
        let mut r = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        if r.len() >= LEVEL_BINS {
            r.pop_front();
        }
        r.push_back(v);
    }

    fn clear(&self) {
        self.ring.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

enum Cmd {
    Start(String, Sender<Result<String, String>>),
    Stop(Sender<Option<Recording>>),
    Cancel,
    Warm(String),
    List(Sender<Vec<String>>),
}

#[derive(Clone)]
pub struct Audio {
    tx: Sender<Cmd>,
    pub levels: Arc<Levels>,
}

impl Audio {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel();
        let levels = Arc::new(Levels::default());
        let lv = levels.clone();
        std::thread::Builder::new()
            .name("audis-audio".into())
            .spawn(move || run(rx, lv))
            .expect("spawn audio thread");
        Self { tx, levels }
    }

    /// Start recording from `mic` (empty = system default). Returns a note if it fell back.
    pub fn start(&self, mic: &str) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Cmd::Start(mic.to_string(), tx)).map_err(|_| "audio thread stopped".to_string())?;
        rx.recv().map_err(|_| "audio thread stopped".to_string())?
    }

    pub fn stop(&self) -> Option<Recording> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Cmd::Stop(tx)).ok()?;
        rx.recv().ok().flatten()
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(Cmd::Cancel);
    }

    /// Open `mic` now, paused, so the next recording starts instantly.
    pub fn warm(&self, mic: &str) {
        let _ = self.tx.send(Cmd::Warm(mic.to_string()));
    }

    pub fn list_mics(&self) -> Vec<String> {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(Cmd::List(tx)).is_err() {
            return Vec::new();
        }
        rx.recv().unwrap_or_default()
    }
}

struct Capture {
    recording: AtomicBool,
    broken: AtomicBool,
    samples: Mutex<Vec<f32>>,
    levels: Arc<Levels>,
    bin: Mutex<(f32, usize)>,
    bin_len: usize,
}

struct Live {
    mic: String,
    stream: cpal::Stream,
    rate: u32,
    cap: Arc<Capture>,
    note: String,
}

fn run(rx: Receiver<Cmd>, levels: Arc<Levels>) {
    let mut live: Option<Live> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Warm(mic) => {
                if let Err(e) = ensure(&mut live, &mic, &levels) {
                    eprintln!("audis: could not open microphone: {e}");
                }
            }
            Cmd::Start(mic, reply) => {
                let res = ensure(&mut live, &mic, &levels).and_then(|_| {
                    let l = live.as_ref().expect("stream just opened");
                    l.cap.samples.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    *l.cap.bin.lock().unwrap_or_else(|e| e.into_inner()) = (0.0, 0);
                    levels.clear();
                    l.cap.recording.store(true, Ordering::SeqCst);
                    l.stream.play().map_err(|e| e.to_string())?;
                    Ok(l.note.clone())
                });
                if res.is_err() {
                    live = None;
                }
                let _ = reply.send(res);
            }
            Cmd::Stop(reply) => {
                let rec = live.as_ref().map(|l| {
                    l.cap.recording.store(false, Ordering::SeqCst);
                    let _ = l.stream.pause();
                    let samples = std::mem::take(&mut *l.cap.samples.lock().unwrap_or_else(|e| e.into_inner()));
                    to_wav(&resample(&samples, l.rate, RATE))
                });
                let _ = reply.send(rec);
            }
            Cmd::Cancel => {
                if let Some(l) = &live {
                    l.cap.recording.store(false, Ordering::SeqCst);
                    let _ = l.stream.pause();
                    l.cap.samples.lock().unwrap_or_else(|e| e.into_inner()).clear();
                }
            }
            Cmd::List(reply) => {
                let host = cpal::default_host();
                let names = host
                    .input_devices()
                    .map(|ds| ds.map(|d| d.to_string()).collect::<Vec<_>>())
                    .unwrap_or_default();
                let _ = reply.send(names);
            }
        }
    }
}

/// Make sure a paused stream for `mic` exists, rebuilding it if the mic changed or broke.
fn ensure(live: &mut Option<Live>, mic: &str, levels: &Arc<Levels>) -> Result<(), String> {
    if let Some(l) = live {
        if l.mic == mic && !l.cap.broken.load(Ordering::SeqCst) {
            return Ok(());
        }
    }
    *live = None;
    *live = Some(open(mic, levels)?);
    Ok(())
}

fn open(mic: &str, levels: &Arc<Levels>) -> Result<Live, String> {
    let host = cpal::default_host();
    let mut note = String::new();
    let device = if mic.is_empty() {
        None
    } else {
        let found = host.input_devices().ok().and_then(|mut ds| ds.find(|d| d.to_string() == mic));
        if found.is_none() {
            note = "Selected microphone not found, using the default.".into();
        }
        found
    };
    let device = match device {
        Some(d) => d,
        None => host.default_input_device().ok_or("No microphone found.")?,
    };
    let supported = device.default_input_config().map_err(|e| e.to_string())?;
    let config = supported.config();
    let rate = config.sample_rate;
    let channels = usize::from(config.channels.max(1));
    let cap = Arc::new(Capture {
        recording: AtomicBool::new(false),
        broken: AtomicBool::new(false),
        samples: Mutex::new(Vec::with_capacity(rate as usize * 30)),
        levels: levels.clone(),
        bin: Mutex::new((0.0, 0)),
        bin_len: (rate as usize / 50).max(1),
    });
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, channels, &cap),
        SampleFormat::F64 => build::<f64>(&device, config, channels, &cap),
        SampleFormat::I8 => build::<i8>(&device, config, channels, &cap),
        SampleFormat::I16 => build::<i16>(&device, config, channels, &cap),
        SampleFormat::I32 => build::<i32>(&device, config, channels, &cap),
        SampleFormat::U8 => build::<u8>(&device, config, channels, &cap),
        SampleFormat::U16 => build::<u16>(&device, config, channels, &cap),
        SampleFormat::U32 => build::<u32>(&device, config, channels, &cap),
        other => return Err(format!("unsupported microphone sample format {other:?}")),
    }?;
    // Some backends start streams on creation.
    let _ = stream.pause();
    Ok(Live { mic: mic.to_string(), stream, rate, cap, note })
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, cap: &Arc<Capture>) -> Result<cpal::Stream, String>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let data_cap = cap.clone();
    let err_cap = cap.clone();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                if !data_cap.recording.load(Ordering::Relaxed) {
                    return;
                }
                let mut peak = 0f32;
                let mut out = data_cap.samples.lock().unwrap_or_else(|e| e.into_inner());
                for frame in data.chunks(channels) {
                    let v = frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / frame.len() as f32;
                    peak = peak.max(v.abs());
                    out.push(v);
                }
                drop(out);
                let mut bin = data_cap.bin.lock().unwrap_or_else(|e| e.into_inner());
                bin.0 = bin.0.max(peak);
                bin.1 += data.len() / channels;
                if bin.1 >= data_cap.bin_len {
                    data_cap.levels.push(bin.0.min(1.0));
                    *bin = (0.0, 0);
                }
            },
            move |e| {
                eprintln!("audis: microphone stream error: {e}");
                err_cap.broken.store(true, Ordering::SeqCst);
            },
            None,
        )
        .map_err(|e| e.to_string())
}

/// Convert to 16 kHz: box-filter when downsampling, linear interpolation when upsampling.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if input.is_empty() || from == 0 {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let n = (input.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if ratio >= 1.0 {
            let a = (i as f64 * ratio) as usize;
            let z = (((i + 1) as f64 * ratio) as usize).clamp(a + 1, input.len());
            out.push(input[a..z].iter().sum::<f32>() / (z - a) as f32);
        } else {
            let pos = i as f64 * ratio;
            let a = pos as usize;
            let b = (a + 1).min(input.len() - 1);
            let f = (pos - a as f64) as f32;
            out.push(input[a] * (1.0 - f) + input[b] * f);
        }
    }
    out
}

fn to_wav(samples: &[f32]) -> Recording {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    Recording { wav: b, secs: samples.len() as f64 / f64::from(RATE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_lengths() {
        assert_eq!(resample(&vec![0.5; 48_000], 48_000, RATE).len(), 16_000);
        assert_eq!(resample(&vec![0.5; 44_100], 44_100, RATE).len(), 16_000);
        let up = resample(&vec![0.25; 8_000], 8_000, RATE);
        assert_eq!(up.len(), 16_000);
        assert!(up.iter().all(|v| (*v - 0.25).abs() < 1e-6), "upsampling keeps the signal");
    }

    #[test]
    fn wav_header() {
        let r = to_wav(&vec![0.0; 16_000]);
        assert_eq!(r.wav.len(), 44 + 32_000);
        assert_eq!(&r.wav[0..4], b"RIFF");
        assert!((r.secs - 1.0).abs() < 1e-9);
    }
}
