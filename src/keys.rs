//! Talk keys are stored as web `KeyboardEvent.code` names ("ControlLeft", "KeyA", "F9"),
//! the same format the Electron build used. This module maps them to each platform's key codes:
//! Windows virtual-key codes, macOS virtual keycodes and X11 keysyms.

use std::sync::LazyLock;

pub fn is_modifier(code: &str) -> bool {
    code == "Fn"
        || ["Control", "Alt", "Shift", "Meta"]
            .iter()
            .any(|m| code.strip_prefix(m).is_some_and(|r| r == "Left" || r == "Right"))
}

/// Human-readable key name, e.g. "Left Ctrl", "F9", "[".
pub fn display_name(code: &str) -> String {
    for (prefix, name) in [
        ("Control", "Ctrl"),
        ("Alt", if cfg!(target_os = "macos") { "Option" } else { "Alt" }),
        ("Shift", "Shift"),
        ("Meta", if cfg!(target_os = "macos") { "Cmd" } else if cfg!(windows) { "Win" } else { "Super" }),
    ] {
        if let Some(side) = code.strip_prefix(prefix) {
            if side == "Left" || side == "Right" {
                return format!("{side} {name}");
            }
        }
    }
    let sym = match code {
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" => "\\",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        "Fn" => "Fn",
        _ => "",
    };
    if !sym.is_empty() {
        return sym.to_string();
    }
    code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")).unwrap_or(code).to_string()
}

pub fn combo_name(codes: &[String]) -> String {
    codes.iter().map(|c| display_name(c)).collect::<Vec<_>>().join(" + ")
}

/// Platform key code for a web code name.
pub fn platform_code(code: &str) -> Option<u32> {
    TABLE.iter().find(|(c, _)| c == code).map(|(_, v)| *v)
}

/// Web code name for a platform key code.
pub fn code_name(platform: u32) -> Option<&'static str> {
    TABLE.iter().find(|(_, v)| *v == platform).map(|(c, _)| c.as_str())
}

pub fn platform_codes(codes: &[String]) -> Vec<u32> {
    codes.iter().filter_map(|c| platform_code(c)).collect()
}

static TABLE: LazyLock<Vec<(String, u32)>> = LazyLock::new(build_table);

fn named(list: &[(&str, u32)]) -> Vec<(String, u32)> {
    list.iter().map(|(c, v)| ((*c).to_string(), *v)).collect()
}

#[cfg(windows)]
fn build_table() -> Vec<(String, u32)> {
    let mut t = named(&[
        ("ControlLeft", 0xA2), ("ControlRight", 0xA3), ("AltLeft", 0xA4), ("AltRight", 0xA5),
        ("ShiftLeft", 0xA0), ("ShiftRight", 0xA1), ("MetaLeft", 0x5B), ("MetaRight", 0x5C),
        ("Space", 0x20), ("CapsLock", 0x14), ("Tab", 0x09), ("Enter", 0x0D), ("Backspace", 0x08),
        ("Escape", 0x1B), ("Delete", 0x2E), ("Insert", 0x2D), ("Home", 0x24), ("End", 0x23),
        ("PageUp", 0x21), ("PageDown", 0x22), ("ArrowLeft", 0x25), ("ArrowUp", 0x26),
        ("ArrowRight", 0x27), ("ArrowDown", 0x28), ("ScrollLock", 0x91), ("Pause", 0x13),
        ("NumLock", 0x90), ("ContextMenu", 0x5D), ("Semicolon", 0xBA), ("Equal", 0xBB),
        ("Comma", 0xBC), ("Minus", 0xBD), ("Period", 0xBE), ("Slash", 0xBF), ("Backquote", 0xC0),
        ("BracketLeft", 0xDB), ("Backslash", 0xDC), ("BracketRight", 0xDD), ("Quote", 0xDE),
        ("IntlBackslash", 0xE2), ("NumpadMultiply", 0x6A), ("NumpadAdd", 0x6B),
        ("NumpadSubtract", 0x6D), ("NumpadDecimal", 0x6E), ("NumpadDivide", 0x6F),
    ]);
    for (i, c) in ('A'..='Z').enumerate() {
        t.push((format!("Key{c}"), 0x41 + i as u32));
    }
    for d in 0..10u32 {
        t.push((format!("Digit{d}"), 0x30 + d));
        t.push((format!("Numpad{d}"), 0x60 + d));
    }
    for f in 1..=24u32 {
        t.push((format!("F{f}"), 0x6F + f));
    }
    t
}

#[cfg(target_os = "macos")]
fn build_table() -> Vec<(String, u32)> {
    let mut t = named(&[
        ("ControlLeft", 59), ("ControlRight", 62), ("AltLeft", 58), ("AltRight", 61),
        ("ShiftLeft", 56), ("ShiftRight", 60), ("MetaLeft", 55), ("MetaRight", 54), ("Fn", 63),
        ("Space", 49), ("Tab", 48), ("Enter", 36), ("Backspace", 51), ("Escape", 53),
        ("Delete", 117), ("Insert", 114), ("Home", 115), ("End", 119), ("PageUp", 116),
        ("PageDown", 121), ("ArrowLeft", 123), ("ArrowRight", 124), ("ArrowDown", 125),
        ("ArrowUp", 126), ("Semicolon", 41), ("Equal", 24), ("Comma", 43), ("Minus", 27),
        ("Period", 47), ("Slash", 44), ("Backquote", 50), ("BracketLeft", 33), ("Backslash", 42),
        ("BracketRight", 30), ("Quote", 39), ("IntlBackslash", 10), ("NumpadMultiply", 67),
        ("NumpadAdd", 69), ("NumpadSubtract", 78), ("NumpadDecimal", 65), ("NumpadDivide", 75),
        ("NumpadEnter", 76), ("NumpadEqual", 81), ("NumLock", 71),
        ("F1", 122), ("F2", 120), ("F3", 99), ("F4", 118), ("F5", 96), ("F6", 97), ("F7", 98),
        ("F8", 100), ("F9", 101), ("F10", 109), ("F11", 103), ("F12", 111), ("F13", 105),
        ("F14", 107), ("F15", 113), ("F16", 106), ("F17", 64), ("F18", 79), ("F19", 80), ("F20", 90),
        ("KeyA", 0), ("KeyS", 1), ("KeyD", 2), ("KeyF", 3), ("KeyH", 4), ("KeyG", 5), ("KeyZ", 6),
        ("KeyX", 7), ("KeyC", 8), ("KeyV", 9), ("KeyB", 11), ("KeyQ", 12), ("KeyW", 13),
        ("KeyE", 14), ("KeyR", 15), ("KeyY", 16), ("KeyT", 17), ("KeyO", 31), ("KeyU", 32),
        ("KeyI", 34), ("KeyP", 35), ("KeyL", 37), ("KeyJ", 38), ("KeyK", 40), ("KeyN", 45),
        ("KeyM", 46), ("Digit1", 18), ("Digit2", 19), ("Digit3", 20), ("Digit4", 21),
        ("Digit6", 22), ("Digit5", 23), ("Digit9", 25), ("Digit7", 26), ("Digit8", 28),
        ("Digit0", 29),
    ]);
    for (d, kc) in [82u32, 83, 84, 85, 86, 87, 88, 89, 91, 92].iter().enumerate() {
        t.push((format!("Numpad{d}"), *kc));
    }
    t
}

/// On Linux the "platform code" is an X11 keysym; the hook turns it into a keycode.
#[cfg(target_os = "linux")]
fn build_table() -> Vec<(String, u32)> {
    let mut t = named(&[
        ("ControlLeft", 0xFFE3), ("ControlRight", 0xFFE4), ("ShiftLeft", 0xFFE1),
        ("ShiftRight", 0xFFE2), ("AltLeft", 0xFFE9), ("AltRight", 0xFFEA), ("MetaLeft", 0xFFEB),
        ("MetaRight", 0xFFEC), ("Space", 0x20), ("Tab", 0xFF09), ("Enter", 0xFF0D),
        ("Backspace", 0xFF08), ("Escape", 0xFF1B), ("Delete", 0xFFFF), ("Insert", 0xFF63),
        ("Home", 0xFF50), ("End", 0xFF57), ("PageUp", 0xFF55), ("PageDown", 0xFF56),
        ("ArrowLeft", 0xFF51), ("ArrowUp", 0xFF52), ("ArrowRight", 0xFF53), ("ArrowDown", 0xFF54),
        ("CapsLock", 0xFFE5), ("ScrollLock", 0xFF14), ("Pause", 0xFF13), ("NumLock", 0xFF7F),
        ("ContextMenu", 0xFF67), ("Semicolon", 0x3B), ("Equal", 0x3D), ("Comma", 0x2C),
        ("Minus", 0x2D), ("Period", 0x2E), ("Slash", 0x2F), ("Backquote", 0x60),
        ("BracketLeft", 0x5B), ("Backslash", 0x5C), ("BracketRight", 0x5D), ("Quote", 0x27),
        ("NumpadMultiply", 0xFFAA), ("NumpadAdd", 0xFFAB), ("NumpadSubtract", 0xFFAD),
        ("NumpadDecimal", 0xFFAE), ("NumpadDivide", 0xFFAF), ("NumpadEnter", 0xFF8D),
    ]);
    for (i, c) in ('A'..='Z').enumerate() {
        t.push((format!("Key{c}"), 0x61 + i as u32));
    }
    for d in 0..10u32 {
        t.push((format!("Digit{d}"), 0x30 + d));
        t.push((format!("Numpad{d}"), 0xFFB0 + d));
    }
    for f in 1..=24u32 {
        t.push((format!("F{f}"), 0xFFBD + f));
    }
    t
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn build_table() -> Vec<(String, u32)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(display_name("BracketLeft"), "[");
        assert_eq!(display_name("KeyA"), "A");
        assert_eq!(display_name("Digit7"), "7");
        assert!(display_name("ControlLeft").starts_with("Left "));
        assert!(is_modifier("AltRight") && is_modifier("Fn") && !is_modifier("Alt") && !is_modifier("F9"));
    }

    #[test]
    fn round_trip() {
        for code in ["ControlLeft", "AltLeft", "KeyQ", "F9", "Space", "BracketLeft", "Digit3"] {
            let p = platform_code(code).unwrap();
            assert_eq!(code_name(p), Some(code));
        }
    }
}
