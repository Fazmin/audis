//! Put text into the focused app (clipboard + Ctrl/Cmd+V) and read the current selection.

use crate::hook;
use arboard::Clipboard;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

// One long-lived clipboard handle: on Linux the text only stays available while it is alive.
static CLIP: LazyLock<Mutex<Option<Clipboard>>> = LazyLock::new(|| Mutex::new(None));

fn with_clipboard<R>(mut f: impl FnMut(&mut Clipboard) -> Result<R, arboard::Error>) -> Result<R, String> {
    let mut guard = CLIP.lock().unwrap_or_else(|e| e.into_inner());
    let mut last = String::new();
    // Another app may hold the clipboard open for a moment; retry like the old build did.
    for _ in 0..5 {
        if guard.is_none() {
            match Clipboard::new() {
                Ok(c) => *guard = Some(c),
                Err(e) => {
                    last = e.to_string();
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                }
            }
        }
        match f(guard.as_mut().expect("clipboard just created")) {
            Ok(r) => return Ok(r),
            Err(e) => {
                last = e.to_string();
                *guard = None;
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
    Err(format!("clipboard unavailable: {last}"))
}

pub fn set_clipboard(text: &str) -> Result<(), String> {
    with_clipboard(|c| c.set_text(text.to_string()))
}

/// Paste `text` at the cursor of whatever app is focused. The text stays on the clipboard.
pub fn paste(text: &str) -> Result<(), String> {
    set_clipboard(text)?;
    std::thread::sleep(Duration::from_millis(40));
    hook::send_paste()
}

pub fn press_enter() -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(60));
    hook::send_enter()
}

/// The text selected in the focused app, or "" if nothing is selected.
pub fn copy_selection() -> String {
    if set_clipboard(" ").is_err() || hook::send_copy().is_err() {
        return String::new();
    }
    std::thread::sleep(Duration::from_millis(180));
    with_clipboard(|c| c.get_text()).unwrap_or_default().trim().to_string()
}
