//! Global talk-key listener and synthetic key presses (paste, copy, Enter).
//!
//! Each platform module feeds raw key events into [`on_key`], which tracks whether the whole
//! talk-key combo is held. When the last non-modifier key of the combo goes down it is swallowed,
//! so a key like F9 or `[` does not type into the focused app while it is bound.

use crate::keys;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as imp;
#[cfg(target_os = "macos")]
use macos as imp;
#[cfg(windows)]
use windows as imp;

/// Marks key events Audis injects, so its own hook ignores them ("VOXA", kept from the first version).
pub(crate) const MARKER: u32 = 0x564F_5841;

#[derive(Debug)]
pub enum KeyEvent {
    /// The full talk-key combo went down (`true`) or up (`false`).
    Combo(bool),
    /// Any key, reported only while the talk key is being recorded in Settings.
    Raw { code: &'static str, down: bool },
    Status(HookStatus),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookStatus {
    Starting,
    Ready,
    /// macOS: Accessibility access has not been granted yet. The hook keeps retrying.
    NeedsPermission,
    Failed(String),
}

type Sink = Box<dyn Fn(KeyEvent) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

struct State {
    keys: Vec<u32>,
    capture: bool,
    down: HashSet<u32>,
    swallowed: HashSet<u32>,
    active: bool,
    last_key: Instant,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        keys: Vec::new(),
        capture: false,
        down: HashSet::new(),
        swallowed: HashSet::new(),
        active: false,
        last_key: Instant::now(),
    })
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn emit(e: KeyEvent) {
    if let Some(sink) = SINK.get() {
        sink(e);
    }
}

/// Start listening. `sink` receives every [`KeyEvent`]; it must be quick and must not call back here.
pub fn start(codes: &[String], sink: impl Fn(KeyEvent) + Send + Sync + 'static) {
    set_keys(codes);
    if SINK.set(Box::new(sink)).is_ok() {
        emit(KeyEvent::Status(HookStatus::Starting));
        imp::start();
    }
}

pub fn set_keys(codes: &[String]) {
    let mut s = state();
    s.keys = keys::platform_codes(codes);
    s.down.clear();
    s.swallowed.clear();
    s.active = false;
}

pub fn set_capture(on: bool) {
    let mut s = state();
    s.capture = on;
    s.down.clear();
    s.swallowed.clear();
    s.active = false;
}

/// Forget which keys are held (used when a key-up was missed).
pub fn reset() {
    let mut s = state();
    s.down.clear();
    s.swallowed.clear();
    s.active = false;
}

/// True if the combo is no longer held even though no key-up arrived.
pub fn combo_stuck() -> bool {
    #[cfg(windows)]
    {
        // Held keys auto-repeat on Windows, so silence means a key-up was lost.
        // (A swallowed key never reaches the async key state, so polling it is not an option.)
        state().last_key.elapsed().as_millis() > 2500
    }
    #[cfg(not(windows))]
    {
        let keys = state().keys.clone();
        !imp::physically_down(&keys)
    }
}

/// Feed one physical key event. Returns `true` if the event should be swallowed.
pub(crate) fn on_key(platform_code: u32, down: bool) -> bool {
    let mut s = state();
    if s.capture {
        if let Some(code) = keys::code_name(platform_code) {
            emit(KeyEvent::Raw { code, down });
        }
        return false;
    }
    if !s.keys.contains(&platform_code) {
        return false;
    }
    let mut swallow = false;
    if down {
        s.last_key = Instant::now();
        s.down.insert(platform_code);
        let is_mod = keys::code_name(platform_code).is_some_and(keys::is_modifier);
        if !is_mod && s.keys.iter().all(|k| *k == platform_code || s.down.contains(k)) {
            s.swallowed.insert(platform_code);
            swallow = true;
        }
    } else {
        s.down.remove(&platform_code);
        swallow = s.swallowed.remove(&platform_code);
    }
    let all = !s.keys.is_empty() && s.keys.iter().all(|k| s.down.contains(k));
    if all != s.active {
        s.active = all;
        emit(KeyEvent::Combo(all));
    }
    swallow
}

/// Press Ctrl+V (Cmd+V on macOS) in the focused app.
pub fn send_paste() -> Result<(), String> {
    imp::send_shortcut('v')
}

/// Press Ctrl+C (Cmd+C on macOS) in the focused app.
pub fn send_copy() -> Result<(), String> {
    imp::send_shortcut('c')
}

pub fn send_enter() -> Result<(), String> {
    imp::send_enter()
}

/// macOS: show the system prompt that leads to Accessibility settings.
pub fn request_accessibility() {
    #[cfg(target_os = "macos")]
    macos::prompt_trust();
}
