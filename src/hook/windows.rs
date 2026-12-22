//! Windows: a WH_KEYBOARD_LL hook on its own thread with a message loop, and SendInput.

use super::{HookStatus, KeyEvent, MARKER, emit, on_key};
use windows_sys::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

pub fn start() {
    let spawned = std::thread::Builder::new().name("audis-keyhook".into()).spawn(|| unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), module, 0);
        if hook.is_null() {
            let code = GetLastError();
            emit(KeyEvent::Status(HookStatus::Failed(format!("keyboard hook failed (error {code})"))));
            return;
        }
        emit(KeyEvent::Status(HookStatus::Ready));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    if let Err(e) = spawned {
        emit(KeyEvent::Status(HookStatus::Failed(e.to_string())));
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a KBDLLHOOKSTRUCT.
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let ours = kb.flags & LLKHF_INJECTED != 0 && kb.dwExtraInfo == MARKER as usize;
        if !ours {
            let msg = wparam as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if (down || up) && on_key(kb.vkCode, down) {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: MARKER as usize,
            },
        },
    }
}

fn send(seq: &[(u16, bool)]) -> Result<(), String> {
    let inputs: Vec<INPUT> = seq.iter().map(|&(vk, up)| key(vk, up)).collect();
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows blocked the key press. If the app you are typing into runs as administrator, run Audis as administrator too.".into())
    }
}

pub fn send_shortcut(letter: char) -> Result<(), String> {
    let vk = letter.to_ascii_uppercase() as u16;
    send(&[(VK_CONTROL, false), (vk, false), (vk, true), (VK_CONTROL, true)])
}

pub fn send_enter() -> Result<(), String> {
    send(&[(VK_RETURN, false), (VK_RETURN, true)])
}
