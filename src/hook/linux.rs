//! Linux (X11): poll the keyboard state, and use `xdotool` for synthetic keys.
//! Wayland sessions do not allow either; there the on-screen button still works.

use super::{HookStatus, KeyEvent, emit, on_key};
use std::collections::HashMap;
use std::process::Command;
use std::time::Duration;
use x11_dl::xlib::Xlib;

pub fn start() {
    let spawned = std::thread::Builder::new().name("audis-keypoll".into()).spawn(|| {
        let xlib = match Xlib::open() {
            Ok(x) => x,
            Err(e) => {
                emit(KeyEvent::Status(HookStatus::Failed(format!("X11 is not available: {e}"))));
                return;
            }
        };
        let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
        if display.is_null() {
            emit(KeyEvent::Status(HookStatus::Failed(
                "no X11 display (Wayland is not supported for the talk key)".into(),
            )));
            return;
        }
        // X keycode -> keysym from the table, for every key Audis knows.
        let mut by_keycode: HashMap<u8, u32> = HashMap::new();
        for code in KNOWN_CODES {
            if let Some(sym) = crate::keys::platform_code(code) {
                let kc = unsafe { (xlib.XKeysymToKeycode)(display, u64::from(sym) as _) };
                if kc != 0 {
                    by_keycode.entry(kc).or_insert(sym);
                }
            }
        }
        emit(KeyEvent::Status(HookStatus::Ready));
        let mut prev = [0 as std::os::raw::c_char; 32];
        loop {
            let mut now = [0 as std::os::raw::c_char; 32];
            unsafe { (xlib.XQueryKeymap)(display, now.as_mut_ptr()) };
            for byte in 0..32 {
                let changed = (now[byte] ^ prev[byte]) as u8;
                if changed == 0 {
                    continue;
                }
                for bit in 0..8 {
                    if changed & (1 << bit) != 0 {
                        let kc = (byte * 8 + bit) as u8;
                        if let Some(&sym) = by_keycode.get(&kc) {
                            on_key(sym, (now[byte] as u8) & (1 << bit) != 0);
                        }
                    }
                }
            }
            prev = now;
            std::thread::sleep(Duration::from_millis(8));
        }
    });
    if let Err(e) = spawned {
        emit(KeyEvent::Status(HookStatus::Failed(e.to_string())));
    }
}

/// Polling reads the real key state, so a key can never get stuck.
pub fn physically_down(_keys: &[u32]) -> bool {
    true
}

const KNOWN_CODES: &[&str] = &[
    "ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft",
    "MetaRight", "Space", "Tab", "Enter", "Backspace", "Escape", "Delete", "Insert", "Home", "End",
    "PageUp", "PageDown", "ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown", "CapsLock",
    "ScrollLock", "Pause", "NumLock", "ContextMenu", "Semicolon", "Equal", "Comma", "Minus",
    "Period", "Slash", "Backquote", "BracketLeft", "Backslash", "BracketRight", "Quote",
    "NumpadMultiply", "NumpadAdd", "NumpadSubtract", "NumpadDecimal", "NumpadDivide", "NumpadEnter",
    "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK", "KeyL",
    "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR", "KeyS", "KeyT", "KeyU", "KeyV", "KeyW", "KeyX",
    "KeyY", "KeyZ", "Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7",
    "Digit8", "Digit9", "Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6",
    "Numpad7", "Numpad8", "Numpad9", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10",
    "F11", "F12", "F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];

fn xdotool(args: &[&str]) -> Result<(), String> {
    let out = Command::new("xdotool")
        .args(args)
        .output()
        .map_err(|e| format!("xdotool is needed to paste on Linux ({e})"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn send_shortcut(letter: char) -> Result<(), String> {
    xdotool(&["key", "--clearmodifiers", &format!("ctrl+{letter}")])
}

pub fn send_enter() -> Result<(), String> {
    xdotool(&["key", "--clearmodifiers", "Return"])
}
