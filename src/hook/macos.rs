//! macOS: a Quartz event tap on its own run-loop thread, and CGEventPost for synthetic keys.
//! Both need Accessibility access for the app (or for the terminal that launched it).

use super::{HookStatus, KeyEvent, MARKER, emit, on_key};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::time::Duration;

type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFTypeRef = *const c_void;
type TapCallback = unsafe extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventCreateKeyboardEvent(source: *mut c_void, keycode: u16, down: bool) -> CGEventRef;
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn CGEventSourceCreate(state: i32) -> *mut c_void;
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFMachPortCreateRunLoopSource(alloc: CFTypeRef, port: CFMachPortRef, order: isize) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: CFTypeRef);
    fn CFRunLoopRun();
    fn CFRelease(cf: CFTypeRef);
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFTypeRef;
    static kCFRunLoopCommonModes: CFTypeRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFTypeRef;
}

const SESSION_TAP: u32 = 1;
const HID_TAP: u32 = 0;
const HEAD_INSERT: u32 = 0;
const TAP_DEFAULT: u32 = 0;
const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_BY_USER: u32 = 0xFFFF_FFFF;
const FIELD_KEYCODE: u32 = 9;
const FIELD_USER_DATA: u32 = 42;
const STATE_HID: i32 = 1;
const FLAG_COMMAND: u64 = 0x0010_0000;

static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Device-dependent flag bit for each modifier keycode, so left and right are told apart.
fn modifier_mask(keycode: u32) -> u64 {
    match keycode {
        59 => 0x0000_0001, // left control
        62 => 0x0000_2000, // right control
        56 => 0x0000_0002, // left shift
        60 => 0x0000_0004, // right shift
        55 => 0x0000_0008, // left command
        54 => 0x0000_0010, // right command
        58 => 0x0000_0020, // left option
        61 => 0x0000_0040, // right option
        63 => 0x0080_0000, // fn / globe
        _ => 0,
    }
}

pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

pub fn prompt_trust() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        AXIsProcessTrustedWithOptions(dict);
        if !dict.is_null() {
            CFRelease(dict);
        }
    }
}

pub fn start() {
    let spawned = std::thread::Builder::new().name("audis-keytap".into()).spawn(|| unsafe {
        let mask = (1u64 << KEY_DOWN) | (1u64 << KEY_UP) | (1u64 << FLAGS_CHANGED);
        let mut told = false;
        let tap = loop {
            let tap = CGEventTapCreate(SESSION_TAP, HEAD_INSERT, TAP_DEFAULT, mask, tap_callback, std::ptr::null_mut());
            if !tap.is_null() {
                break tap;
            }
            if !told {
                emit(KeyEvent::Status(HookStatus::NeedsPermission));
                told = true;
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        TAP.store(tap, Ordering::SeqCst);
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        emit(KeyEvent::Status(HookStatus::Ready));
        CFRunLoopRun();
        emit(KeyEvent::Status(HookStatus::Failed("the key listener stopped".into())));
    });
    if let Err(e) = spawned {
        emit(KeyEvent::Status(HookStatus::Failed(e.to_string())));
    }
}

unsafe extern "C" fn tap_callback(_proxy: *mut c_void, kind: u32, event: CGEventRef, _user: *mut c_void) -> CGEventRef {
    unsafe {
        if kind == TAP_DISABLED_BY_TIMEOUT || kind == TAP_DISABLED_BY_USER {
            let tap = TAP.load(Ordering::SeqCst);
            if !tap.is_null() {
                CGEventTapEnable(tap, true);
            }
            return event;
        }
        if event.is_null() || CGEventGetIntegerValueField(event, FIELD_USER_DATA) == i64::from(MARKER) {
            return event;
        }
        let keycode = CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u32;
        let down = match kind {
            KEY_DOWN => true,
            KEY_UP => false,
            FLAGS_CHANGED => {
                let m = modifier_mask(keycode);
                if m == 0 {
                    return event;
                }
                CGEventGetFlags(event) & m != 0
            }
            _ => return event,
        };
        if on_key(keycode, down) { std::ptr::null_mut() } else { event }
    }
}

/// Ask the hardware state, which the tap cannot hide, whether every talk key is still down.
pub fn physically_down(keys: &[u32]) -> bool {
    unsafe {
        let flags = CGEventSourceFlagsState(STATE_HID);
        keys.iter().all(|&k| match modifier_mask(k) {
            0 => CGEventSourceKeyState(STATE_HID, k as u16),
            m => flags & m != 0,
        })
    }
}

fn post(keycode: u16, down: bool, flags: u64) -> Result<(), String> {
    unsafe {
        let source = CGEventSourceCreate(STATE_HID);
        let ev = CGEventCreateKeyboardEvent(source, keycode, down);
        if ev.is_null() {
            if !source.is_null() {
                CFRelease(source);
            }
            return Err("macOS refused to create a key event".into());
        }
        CGEventSetFlags(ev, flags);
        CGEventSetIntegerValueField(ev, FIELD_USER_DATA, i64::from(MARKER));
        CGEventPost(HID_TAP, ev);
        CFRelease(ev);
        if !source.is_null() {
            CFRelease(source);
        }
    }
    Ok(())
}

pub fn send_shortcut(letter: char) -> Result<(), String> {
    if !trusted() {
        return Err("Audis needs Accessibility access to paste. Allow it in System Settings → Privacy & Security → Accessibility.".into());
    }
    let key = match letter {
        'v' => 9,
        'c' => 8,
        _ => return Err(format!("no keycode for {letter}")),
    };
    post(55, true, FLAG_COMMAND)?;
    post(key, true, FLAG_COMMAND)?;
    post(key, false, FLAG_COMMAND)?;
    post(55, false, 0)
}

pub fn send_enter() -> Result<(), String> {
    post(36, true, 0)?;
    post(36, false, 0)
}
