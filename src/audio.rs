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

// Level meter tuning, in dB below full scale, for the peak of each 20 ms of input.
/// Quietest level the meter considers, so digital silence does not stretch the scale.
const ABS_FLOOR_DB: f32 = -70.0;
/// Input this close to the measured room noise reads as silence.
const NOISE_MARGIN_DB: f32 = 6.0;
/// How fast the room-noise estimate creeps up per bin (7.5 dB a second); it drops at once.
const NOISE_RISE_DB: f32 = 0.15;
/// The meter never spans less than this above the floor, so noise is not blown up to full height.
const MIN_SPAN_DB: f32 = 18.0;
/// Where the top of the scale starts, before any speech has been heard.
const START_TOP_DB: f32 = -22.0;
/// How fast the top sinks back after a loud moment, per bin (5 dB a second).
const TOP_FALL_DB: f32 = 0.1;
/// Per bin: how far bars move toward a louder level (most of the way within 60 ms).
const ATTACK: f32 = 0.55;
/// Per bin: bars fall back to a tenth in about 200 ms.
const RELEASE: f32 = 0.8;

/// Recent input loudness for the level meters (0..1), oldest first, about 50 per second while
/// recording. The scale adapts to the microphone: room noise reads as silence and the top follows
/// the loudest recent speech, so quiet and loud mics both move the bars.
#[derive(Default)]
pub struct Levels {
    meter: Mutex<Meter>,
}

impl Levels {
    pub fn recent(&self, n: usize) -> Vec<f32> {
        let m = self.meter.lock().unwrap_or_else(|e| e.into_inner());
        let skip = m.ring.len().saturating_sub(n);
        m.ring.iter().skip(skip).copied().collect()
    }

    fn push(&self, peak: f32) {
        let mut m = self.meter.lock().unwrap_or_else(|e| e.into_inner());
        let v = m.level(peak);
        if m.ring.len() >= LEVEL_BINS {
            m.ring.pop_front();
        }
        m.ring.push_back(v);
    }

    /// Start a new recording. The noise and loudness estimates carry over, so the next
    /// recording's first syllable is already on the right scale.
    fn clear(&self) {
        let mut m = self.meter.lock().unwrap_or_else(|e| e.into_inner());
        m.ring.clear();
        m.env = 0.0;
    }
}

struct Meter {
    ring: VecDeque<f32>,
    /// Room noise in dB, tracked as the recent minimum. `None` until real input arrives.
    noise_db: Option<f32>,
    top_db: f32,
    /// Last level shown, for the fall-off.
    env: f32,
}

impl Default for Meter {
    fn default() -> Self {
        Self { ring: VecDeque::new(), noise_db: None, top_db: START_TOP_DB, env: 0.0 }
    }
}

impl Meter {
    /// Turn one bin's peak (0..1) into a bar height (0..1).
    fn level(&mut self, peak: f32) -> f32 {
        let db = 20.0 * peak.max(1e-7).log10();
        // Exact zeros are a muted or starting stream, not the room: leave the noise estimate alone.
        if peak > 1e-5 {
            self.noise_db = Some(self.noise_db.map_or(db, |n| (n + NOISE_RISE_DB).min(db)));
        }
        let floor = self.noise_db.map_or(ABS_FLOOR_DB, |n| n + NOISE_MARGIN_DB).max(ABS_FLOOR_DB);
        self.top_db = (self.top_db - TOP_FALL_DB).max(db).max(floor + MIN_SPAN_DB);
        let v = ((db - floor) / (self.top_db - floor)).clamp(0.0, 1.0).powf(1.5);
        self.env = if v > self.env { self.env + (v - self.env) * ATTACK } else { v.max(self.env * RELEASE) };
        self.env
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
                let mut out = data_cap.samples.lock().unwrap_or_else(|e| e.into_inner());
                let mut bin = data_cap.bin.lock().unwrap_or_else(|e| e.into_inner());
                for frame in data.chunks(channels) {
                    let v = frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / frame.len() as f32;
                    out.push(v);
                    // Close a level bin every 20 ms of audio, even inside one large buffer.
                    bin.0 = bin.0.max(v.abs());
                    bin.1 += 1;
                    if bin.1 >= data_cap.bin_len {
                        data_cap.levels.push(bin.0.min(1.0));
                        *bin = (0.0, 0);
                    }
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

    /// Feed `bins` bins at a level in dB below full scale; return the last bar height.
    fn feed(m: &mut Meter, db: f32, bins: usize) -> f32 {
        (0..bins).map(|_| m.level(10f32.powf(db / 20.0))).last().unwrap_or(0.0)
    }

    #[test]
    fn meter_shows_speech_not_room_noise() {
        // A loud and a quiet microphone: the same voice, 20 dB apart.
        for gain in [0.0, -20.0] {
            let mut m = Meter::default();
            let noise = feed(&mut m, -50.0 + gain, 50);
            assert!(noise < 0.05, "room noise at {gain} dB gain shows as {noise}");
            let speech = feed(&mut m, -18.0 + gain, 10);
            assert!(speech > 0.5, "speech at {gain} dB gain shows as {speech}");
            let softer = feed(&mut m, -28.0 + gain, 1);
            assert!(softer < speech, "a softer syllable is lower");
        }
    }

    #[test]
    fn meter_rises_quickly_and_falls_smoothly() {
        let mut m = Meter::default();
        feed(&mut m, -50.0, 50);
        let first = feed(&mut m, -15.0, 1);
        assert!(first > 0.3 && first < 0.7, "the first loud bin eases in: {first}");
        let up = feed(&mut m, -15.0, 2);
        assert!(up > 0.85, "60 ms of speech shows almost fully: {up}");
        let after = feed(&mut m, -50.0, 1);
        assert!(after > 0.5 && after < up, "one bin later it is falling, not gone: {after}");
        let gone = feed(&mut m, -50.0, 12);
        assert!(gone < 0.1, "250 ms of quiet brings it down: {gone}");
    }

    #[test]
    fn meter_ignores_digital_silence() {
        let mut m = Meter::default();
        for _ in 0..50 {
            m.level(0.0);
        }
        let noise = feed(&mut m, -45.0, 20);
        assert!(noise < 0.05, "room noise after a silent start shows as {noise}");
    }

    #[test]
    fn wav_header() {
        let r = to_wav(&vec![0.0; 16_000]);
        assert_eq!(r.wav.len(), 44 + 32_000);
        assert_eq!(&r.wav[0..4], b"RIFF");
        assert!((r.secs - 1.0).abs() < 1e-9);
    }
}
