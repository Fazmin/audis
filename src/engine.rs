//! The dictation engine. A controller thread turns talk-key events into recordings
//! (hold to talk, double-tap to lock hands-free), and a worker thread turns each recording into
//! text: transcribe, clean up, save to history, paste.

use crate::audio::{Audio, Levels, Recording};
use crate::hook::{self, HookStatus, KeyEvent};
use crate::store::{self, Config, DictEntry, HistEntry, Snippet, Store, Usage};
use crate::{groq, keys, paste, text};
use eframe::egui;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Rec,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Key,
    Button,
}

/// Everything the UI shows. Locked briefly by both the UI and the engine threads.
pub struct Shared {
    pub store: Store,
    pub phase: Phase,
    pub status: String,
    pub live: String,
    pub log: VecDeque<String>,
    pub mics: Vec<String>,
    pub hook: HookStatus,
    /// Keys pressed so far while recording a new talk key in Settings.
    pub capture: Option<Vec<String>>,
    pub toast: Option<(String, Instant)>,
    /// Short message for the overlay pill ("Pasted 12 words").
    pub flash: Option<(String, Instant)>,
    pub rec_started: Option<Instant>,
    pub hands_free: bool,
    pub dir: PathBuf,
}

pub const READY: &str = "Ready to listen";
pub const IDLE_HINT: &str = "Hold your talk key, speak, let go. Clean text lands wherever your cursor is.";

enum Msg {
    Key(KeyEvent),
    Toggle,
    Cancel,
    StartCapture,
    CancelCapture,
}

struct Inner {
    shared: Mutex<Shared>,
    tx: Sender<Msg>,
    audio: Audio,
    saver: Sender<()>,
    ctx: OnceLock<egui::Context>,
    fails: Mutex<HashMap<&'static str, (u32, Instant)>>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

pub fn engine_ok(cfg: &Config) -> bool {
    match cfg.engine.as_str() {
        "local" => !cfg.local_cmd.trim().is_empty(),
        _ => groq::key_looks_valid(&cfg.groq_key),
    }
}

pub fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Engine {
    pub fn start(store: Store, dir: PathBuf, load_error: Option<String>) -> Self {
        let (tx, rx) = mpsc::channel();
        let hold_keys = store.cfg.hold_keys.clone();
        let mic = store.cfg.mic.clone();
        let saver_slot: Arc<OnceLock<Engine>> = Arc::new(OnceLock::new());
        let slot = saver_slot.clone();
        let saver = store::spawn_saver(move || {
            if let Some(e) = slot.get() {
                e.write_now();
            }
        });
        let eng = Engine(Arc::new(Inner {
            shared: Mutex::new(Shared {
                store,
                phase: Phase::Idle,
                status: READY.into(),
                live: IDLE_HINT.into(),
                log: VecDeque::new(),
                mics: Vec::new(),
                hook: HookStatus::Starting,
                capture: None,
                toast: None,
                flash: None,
                rec_started: None,
                hands_free: false,
                dir: dir.clone(),
            }),
            tx: tx.clone(),
            audio: Audio::spawn(),
            saver,
            ctx: OnceLock::new(),
            fails: Mutex::new(HashMap::new()),
        }));
        let _ = saver_slot.set(eng.clone());
        eng.log(format!("data folder {}", dir.display()));
        if let Some(e) = load_error {
            eng.log(e);
        }

        let key_tx = tx;
        hook::start(&hold_keys, move |e| {
            let _ = key_tx.send(Msg::Key(e));
        });

        let ctl = eng.clone();
        std::thread::Builder::new()
            .name("audis-controller".into())
            .spawn(move || Controller::new(ctl).run(rx))
            .expect("spawn controller");

        let warm = eng.clone();
        std::thread::spawn(move || {
            warm.0.audio.warm(&mic);
            warm.refresh_mics();
        });
        eng
    }

    pub fn set_ctx(&self, ctx: egui::Context) {
        let _ = self.0.ctx.set(ctx);
    }

    pub fn repaint(&self) {
        if let Some(c) = self.0.ctx.get() {
            c.request_repaint();
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn levels(&self) -> Arc<Levels> {
        self.0.audio.levels.clone()
    }

    /// Persist soon (debounced).
    pub fn save(&self) {
        let _ = self.0.saver.send(());
    }

    pub fn write_now(&self) {
        let (store, dir) = {
            let s = self.lock();
            (s.store.clone(), s.dir.clone())
        };
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| store.write(&dir)) {
            self.log(format!("could not save: {e}"));
        }
    }

    pub fn log(&self, msg: impl Into<String>) {
        let msg = msg.into();
        let stamp = clock();
        eprintln!("audis: {msg}");
        let mut s = self.lock();
        s.log.push_front(format!("{stamp}  {}", msg.trim()));
        s.log.truncate(60);
    }

    pub fn toast(&self, msg: impl Into<String>) {
        let msg = msg.into();
        self.log(&msg);
        {
            let mut s = self.lock();
            if s.phase == Phase::Idle {
                s.live = msg.clone();
            }
            s.toast = Some((msg, Instant::now()));
        }
        self.repaint();
    }

    // ----- commands from the UI -----

    pub fn toggle(&self) {
        let _ = self.0.tx.send(Msg::Toggle);
    }

    pub fn cancel(&self) {
        let _ = self.0.tx.send(Msg::Cancel);
    }

    pub fn start_capture(&self) {
        let _ = self.0.tx.send(Msg::StartCapture);
    }

    pub fn cancel_capture(&self) {
        let _ = self.0.tx.send(Msg::CancelCapture);
    }

    pub fn mic_changed(&self) {
        let mic = self.lock().store.cfg.mic.clone();
        self.0.audio.warm(&mic);
    }

    pub fn refresh_mics(&self) {
        let mics = self.0.audio.list_mics();
        self.log(format!("{} microphones found", mics.len()));
        self.lock().mics = mics;
        self.repaint();
    }

    pub fn test_paste(&self) {
        self.toast("Click into another app. Pasting in 3 seconds…");
        let eng = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            match paste::paste("Hello from Audis 👋") {
                Ok(()) => eng.log("test paste sent"),
                Err(e) => eng.toast(format!("Paste failed: {e}")),
            }
        });
    }

    // ----- phase changes -----

    fn set_rec(&self, source: Source, note: &str) {
        {
            let mut s = self.lock();
            s.phase = Phase::Rec;
            s.status = "Listening…".into();
            s.rec_started = Some(Instant::now());
            s.hands_free = false;
            s.live = match source {
                Source::Key => "Keep holding while you talk. Let go to paste.".into(),
                Source::Button => "Listening. Click the button again to finish, or press Esc to cancel.".into(),
            };
            if !note.is_empty() {
                s.live = format!("{note} {}", s.live);
            }
        }
        self.repaint();
    }

    fn set_hands_free(&self, on: bool) {
        {
            let mut s = self.lock();
            s.hands_free = on;
            if on {
                s.live = "Hands-free is on. Talk as long as you like, then tap your talk key to finish.".into();
            }
        }
        self.repaint();
    }

    fn set_busy(&self, status: &str) {
        {
            let mut s = self.lock();
            s.phase = Phase::Busy;
            s.status = status.into();
            s.rec_started = None;
            s.hands_free = false;
        }
        self.repaint();
    }

    fn set_idle(&self) {
        {
            let mut s = self.lock();
            s.phase = Phase::Idle;
            s.status = READY.into();
            s.rec_started = None;
            s.hands_free = false;
        }
        self.repaint();
    }

    fn phase(&self) -> Phase {
        self.lock().phase
    }

    // ----- processing -----

    fn spawn_process(&self, rec: Recording) {
        self.set_busy("Transcribing…");
        let eng = self.clone();
        std::thread::Builder::new()
            .name("audis-process".into())
            .spawn(move || {
                let t1 = Instant::now();
                if let Err(e) = eng.process(rec, t1) {
                    eng.set_idle();
                    eng.toast(format!("Something went wrong: {e}"));
                }
            })
            .expect("spawn worker");
    }

    fn process(&self, rec: Recording, t1: Instant) -> Result<(), String> {
        let (cfg, dict, snips, dir) = {
            let s = self.lock();
            (s.store.cfg.clone(), s.store.dict.clone(), s.store.snips.clone(), s.dir.clone())
        };
        self.log(format!("recorded {:.1}s", rec.secs));
        let raw = if cfg.engine == "local" {
            let path = dir.join("rec.wav");
            crate::store::write_private(&path, &rec.wav).map_err(|e| format!("could not write the recording: {e}"))?;
            groq::transcribe_local(&cfg.local_cmd, &path)?
        } else {
            groq::transcribe(&cfg.groq_key, &rec.wav, &cfg.lang, &text::whisper_hint(&cfg.wake, &dict))?
        };
        self.log(format!("heard in {} ms: {raw}", t1.elapsed().as_millis()));
        if raw.trim().is_empty() {
            self.set_idle();
            self.toast("Heard nothing. Check your microphone.");
            return Ok(());
        }
        self.finish(&raw, rec.secs, t1, &cfg, &dict, &snips);
        Ok(())
    }

    fn finish(&self, raw: &str, secs: f64, t1: Instant, cfg: &Config, dict: &[DictEntry], snips: &[Snippet]) {
        let tf = Instant::now();
        let mut enter = false;
        let out = if let Some(instruction) = text::wake_instruction(raw, &cfg.wake) {
            self.set_busy("Thinking…");
            let selection = paste::copy_selection();
            match self.ai(cfg, &text::command_prompt(&instruction, &selection), true) {
                Some(t) => t,
                None => {
                    self.set_idle();
                    self.toast(if cfg.engine == "groq" {
                        "Command Mode could not reach Groq. Check your key and try again."
                    } else {
                        "Command Mode needs the Groq engine. Pick it in Settings."
                    });
                    return;
                }
            }
        } else {
            let (s, e) = text::voice_cmds(raw);
            enter = e;
            let s = text::apply_snips(&text::apply_dict(&s, dict), snips);
            let (s, trail) = text::split_trailing_breaks(&s);
            let mode = cfg.mode.as_str();
            let cleaned = if mode == "raw" {
                s.clone()
            } else if !cfg.ai_clean || (mode == "clean" && text::words(&s) < 7 && !text::needs_ai(&s)) {
                text::basic(&s)
            } else {
                self.set_busy("Polishing…");
                let instructions = if mode == "custom" {
                    cfg.custom.clone()
                } else {
                    text::mode(mode).map_or("", |m| m.prompt).to_string()
                };
                let big = mode == "email" || mode == "custom";
                let o = self
                    .ai(cfg, &text::clean_prompt(&instructions, dict, &s), big)
                    .unwrap_or_else(|| text::basic(&s));
                text::apply_dict(&o, dict)
            };
            format!("{}{trail}", text::fix_tokens(&cleaned))
        };

        let t = unix_ms();
        let words = text::words(&out);
        {
            let mut s = self.lock();
            s.store.hist.insert(
                0,
                HistEntry {
                    t,
                    raw: raw.to_string(),
                    out: out.clone(),
                    words,
                    rw: text::words(raw),
                    secs,
                    mode: cfg.mode.clone(),
                },
            );
            s.store.hist.truncate(store::MAX_HISTORY);
            if cfg.engine == "groq" {
                s.store.usage.retain(|u| u.t > t - 86_400_000);
                s.store.usage.push(Usage { t, secs });
            }
        }
        self.save();

        if cfg.auto_paste {
            self.set_busy("Pasting…");
            let tp = Instant::now();
            match paste::paste(&out) {
                Ok(()) => {
                    if enter {
                        if let Err(e) = paste::press_enter() {
                            self.log(format!("enter failed: {e}"));
                        }
                    }
                    self.log(format!(
                        "pasted {} chars (cleanup {} ms, paste {} ms, total {} ms)",
                        out.chars().count(),
                        tp.duration_since(tf).as_millis(),
                        tp.elapsed().as_millis(),
                        t1.elapsed().as_millis()
                    ));
                    if cfg.notify {
                        self.lock().flash = Some((format!("Pasted {words} words"), Instant::now()));
                    }
                }
                Err(e) => self.toast(format!("Saved to history, but paste failed: {e}")),
            }
        }
        self.set_idle();
        self.lock().live = out;
        self.repaint();
    }

    /// Ask Groq's LLM. `None` if Groq is not the engine, has no key, or keeps failing.
    fn ai(&self, cfg: &Config, prompt: &str, big: bool) -> Option<String> {
        if cfg.engine != "groq" || !groq::key_looks_valid(&cfg.groq_key) {
            return None;
        }
        let model = if big { groq::BIG_MODEL } else { groq::SMALL_MODEL };
        {
            let f = self.0.fails.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((n, at)) = f.get(model) {
                if *n >= 2 && at.elapsed() < Duration::from_secs(300) {
                    return None;
                }
            }
        }
        match groq::chat(&cfg.groq_key, model, prompt) {
            Ok(t) => {
                self.0.fails.lock().unwrap_or_else(|e| e.into_inner()).remove(model);
                Some(t)
            }
            Err(e) => {
                let mut f = self.0.fails.lock().unwrap_or_else(|e| e.into_inner());
                let entry = f.entry(model).or_insert((0, Instant::now()));
                entry.0 += 1;
                entry.1 = Instant::now();
                drop(f);
                self.log(format!("AI clean-up failed: {e}"));
                None
            }
        }
    }
}

fn clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

/// Talk-key state machine, ported from the old PowerShell loop:
/// hold to record; a quick tap followed by a second quick tap locks recording on
/// (hands-free); one more tap stops it.
struct Controller {
    eng: Engine,
    active: bool,
    on: bool,
    locked: bool,
    stop_next: bool,
    skip: bool,
    t0: Instant,
    last_tap: Option<Instant>,
    source: Option<Source>,
    capture: Option<Vec<&'static str>>,
    capture_due: Option<Instant>,
}

const TAP: Duration = Duration::from_millis(300);
const DOUBLE_TAP: Duration = Duration::from_millis(700);
const MAX_LOCKED: Duration = Duration::from_secs(600);

impl Controller {
    fn new(eng: Engine) -> Self {
        Self {
            eng,
            active: false,
            on: false,
            locked: false,
            stop_next: false,
            skip: false,
            t0: Instant::now(),
            last_tap: None,
            source: None,
            capture: None,
            capture_due: None,
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            let wait = if let Some(due) = self.capture_due {
                due.saturating_duration_since(Instant::now())
            } else if self.active && self.on && !self.locked {
                Duration::from_millis(150)
            } else if self.locked {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(30)
            };
            match rx.recv_timeout(wait) {
                Ok(m) => self.handle(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.tick();
        }
    }

    fn tick(&mut self) {
        if self.capture_due.is_some_and(|d| Instant::now() >= d) {
            self.finish_capture(true);
        }
        if self.active && self.on && !self.locked && hook::combo_stuck() {
            self.eng.log("talk key looked stuck; treating it as released");
            hook::reset();
            self.combo(false);
        }
        if self.locked && !self.stop_next && self.t0.elapsed() > MAX_LOCKED {
            self.fin();
        }
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Key(KeyEvent::Combo(down)) => self.combo(down),
            Msg::Key(KeyEvent::Raw { code, down }) => self.raw(code, down),
            Msg::Key(KeyEvent::Status(st)) => self.status(st),
            Msg::Toggle => self.toggle(),
            Msg::Cancel => self.cancel(),
            Msg::StartCapture => {
                hook::set_capture(true);
                self.active = false;
                self.capture = Some(Vec::new());
                self.capture_due = None;
                self.eng.lock().capture = Some(Vec::new());
                self.eng.repaint();
            }
            Msg::CancelCapture => {
                if self.capture.is_some() {
                    self.finish_capture(false);
                }
            }
        }
    }

    fn status(&mut self, st: HookStatus) {
        match &st {
            HookStatus::Ready => {
                let keys = self.eng.lock().store.cfg.hold_keys.clone();
                self.eng.log(format!("key listener ready: hold {}", keys::combo_name(&keys)));
            }
            HookStatus::NeedsPermission => self.eng.log("waiting for Accessibility access to watch the talk key"),
            HookStatus::Failed(e) => self.eng.toast(format!("The key listener stopped: {e}")),
            HookStatus::Starting => {}
        }
        self.eng.lock().hook = st;
        self.eng.repaint();
    }

    fn combo(&mut self, down: bool) {
        if down == self.active {
            return;
        }
        self.active = down;
        let now = Instant::now();
        if down {
            if self.locked {
                self.stop_next = true;
                return;
            }
            self.on = true;
            self.t0 = now;
            if self.eng.phase() != Phase::Idle {
                self.skip = true;
                return;
            }
            let cfg_ok = engine_ok(&self.eng.lock().store.cfg);
            if !cfg_ok {
                self.skip = true;
                self.eng.toast("Finish engine setup first: add your Groq key in Settings.");
                return;
            }
            self.skip = false;
            self.begin(Source::Key);
        } else {
            if self.locked {
                if self.stop_next {
                    self.fin();
                }
                return;
            }
            if !self.on {
                return;
            }
            let held = now.duration_since(self.t0);
            let hands = self.eng.lock().store.cfg.hands;
            let double = self.last_tap.is_some_and(|t| now.duration_since(t) < DOUBLE_TAP);
            if hands && !self.skip && self.source.is_some() && held < TAP && double {
                self.locked = true;
                self.last_tap = None;
                self.eng.set_hands_free(true);
                self.eng.log("hands-free on");
                return;
            }
            if held < TAP {
                self.last_tap = Some(now);
            }
            self.fin();
        }
    }

    fn begin(&mut self, source: Source) {
        let mic = self.eng.lock().store.cfg.mic.clone();
        match self.eng.0.audio.start(&mic) {
            Ok(note) => {
                if !note.is_empty() {
                    self.eng.log(&note);
                }
                self.source = Some(source);
                self.eng.set_rec(source, &note);
            }
            Err(e) => {
                self.source = None;
                self.eng.toast(format!("Microphone unavailable: {e}"));
            }
        }
    }

    /// Stop recording and process it.
    fn fin(&mut self) {
        self.on = false;
        self.locked = false;
        self.stop_next = false;
        if self.skip {
            self.skip = false;
            return;
        }
        let Some(source) = self.source.take() else { return };
        match self.eng.0.audio.stop() {
            Some(rec) if rec.secs >= 0.4 => self.eng.spawn_process(rec),
            Some(rec) => {
                self.eng.set_idle();
                if source == Source::Button {
                    self.eng.toast("Too short. Hold on a moment longer.");
                } else {
                    self.eng.log(format!("tap ({:.1}s), nothing to transcribe", rec.secs));
                }
            }
            None => self.eng.set_idle(),
        }
    }

    fn toggle(&mut self) {
        match self.eng.phase() {
            Phase::Busy => {}
            Phase::Rec => {
                if self.source == Some(Source::Button) || self.locked {
                    self.skip = false;
                    self.fin();
                }
            }
            Phase::Idle => {
                if !engine_ok(&self.eng.lock().store.cfg) {
                    self.eng.toast("Finish engine setup first.");
                    return;
                }
                self.skip = false;
                self.begin(Source::Button);
            }
        }
    }

    fn cancel(&mut self) {
        if self.eng.phase() != Phase::Rec {
            return;
        }
        self.eng.0.audio.cancel();
        self.source = None;
        self.on = false;
        self.locked = false;
        self.stop_next = false;
        self.eng.set_idle();
        self.eng.toast("Cancelled.");
    }

    fn raw(&mut self, code: &'static str, down: bool) {
        let Some(list) = self.capture.as_mut() else { return };
        if down {
            if code == "Escape" {
                list.clear();
                self.finish_capture(false);
                return;
            }
            if !list.contains(&code) {
                list.push(code);
            }
            if !keys::is_modifier(code) && self.capture_due.is_none() {
                self.capture_due = Some(Instant::now() + Duration::from_millis(120));
            }
            let shown = list.iter().map(|c| (*c).to_string()).collect();
            self.eng.lock().capture = Some(shown);
            self.eng.repaint();
        } else if !list.is_empty() && list.iter().all(|c| keys::is_modifier(c)) {
            self.finish_capture(true);
        }
    }

    fn finish_capture(&mut self, ok: bool) {
        hook::set_capture(false);
        self.capture_due = None;
        self.active = false;
        let list = self.capture.take().unwrap_or_default();
        if ok {
            let chosen: Vec<String> = list
                .iter()
                .filter(|c| keys::platform_code(c).is_some())
                .take(3)
                .map(|c| (*c).to_string())
                .collect();
            if chosen.is_empty() {
                self.eng.toast("That key can't be used. Try another.");
            } else {
                self.eng.log(format!("talk key set to {}", keys::combo_name(&chosen)));
                self.eng.lock().store.cfg.hold_keys = chosen;
                self.eng.save();
            }
        }
        let keys = {
            let mut s = self.eng.lock();
            s.capture = None;
            s.store.cfg.hold_keys.clone()
        };
        hook::set_keys(&keys);
        self.eng.repaint();
    }
}
