//! Small OS integrations: the overlay window's behaviour and position, and opening folders/links.

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Gap between the overlay window and the edges of the usable screen, in points.
const EDGE: f32 = 18.0;

/// Top-left corner of the overlay window, in points, for a spot such as "top-right".
/// Stays clear of the menu bar, Dock and taskbar where the system reports them.
pub fn overlay_position(spot: &str, size: egui::Vec2, monitor: Option<egui::Vec2>, pixels_per_point: f32) -> Option<egui::Pos2> {
    let area = match work_area(pixels_per_point) {
        Some((x, y, w, h)) => egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
        // Unknown: leave room for a panel at the top and bottom.
        None => {
            let m = monitor?;
            egui::Rect::from_min_max(egui::pos2(0.0, 32.0), egui::pos2(m.x, m.y - 64.0))
        }
    };
    Some(place(spot, size, area))
}

fn place(spot: &str, size: egui::Vec2, area: egui::Rect) -> egui::Pos2 {
    let x = if spot.ends_with("left") {
        area.left() + EDGE
    } else if spot.ends_with("right") {
        area.right() - size.x - EDGE
    } else {
        area.center().x - size.x / 2.0
    };
    let y = if spot.starts_with("top") { area.top() + EDGE } else { area.bottom() - size.y - EDGE };
    egui::pos2(x, y)
}

/// Primary-screen work area (x, y, width, height) in points.
#[cfg(windows)]
fn work_area(pixels_per_point: f32) -> Option<(f32, f32, f32, f32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    if ok == 0 || r.right <= r.left {
        return None;
    }
    let p = pixels_per_point.max(0.5);
    Some((r.left as f32 / p, r.top as f32 / p, (r.right - r.left) as f32 / p, (r.bottom - r.top) as f32 / p))
}

#[cfg(target_os = "macos")]
fn work_area(_pixels_per_point: f32) -> Option<(f32, f32, f32, f32)> {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSRect;
    unsafe {
        let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
        if screen.is_null() {
            return None;
        }
        let full: NSRect = msg_send![screen, frame];
        let visible: NSRect = msg_send![screen, visibleFrame];
        // AppKit measures from the bottom-left; egui from the top-left.
        let top = full.size.height - (visible.origin.y + visible.size.height);
        Some((visible.origin.x as f32, top as f32, visible.size.width as f32, visible.size.height as f32))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn work_area(_pixels_per_point: f32) -> Option<(f32, f32, f32, f32)> {
    None
}

/// Make the overlay a true HUD: never focused, not in Alt+Tab, on every Space and above full-screen apps.
pub fn configure_overlay(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else { return };
    match handle.as_raw() {
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            };
            let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let add = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | add);
        },
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(h) => unsafe {
            use objc2::msg_send;
            use objc2::runtime::AnyObject;
            let view = h.ns_view.as_ptr().cast::<AnyObject>();
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return;
            }
            // canJoinAllSpaces | stationary | ignoresCycle | fullScreenAuxiliary
            let behaviour: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);
            let _: () = msg_send![window, setCollectionBehavior: behaviour];
            let _: () = msg_send![window, setLevel: 25isize]; // NSStatusWindowLevel
            let _: () = msg_send![window, setIgnoresMouseEvents: true];
            let _: () = msg_send![window, setHasShadow: false];
        },
        _ => {}
    }
}

/// macOS: match the title bar of the window called `title` to the theme. The window inherits the
/// overlay's transparency, so without a background of its own the title bar shows as blank white.
/// Other systems follow the window theme that egui sets.
#[cfg(target_os = "macos")]
pub fn style_titlebar(title: &str, light: bool, bg: egui::Color32) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;
    let name = NSString::from_str(if light { "NSAppearanceNameAqua" } else { "NSAppearanceNameDarkAqua" });
    let [r, g, b, _] = bg.to_array().map(|c| f64::from(c) / 255.0);
    // Runs on the main thread: it is only called while drawing a frame.
    unsafe {
        let look: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: &*name];
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setAppearance: look];
        let color: *mut AnyObject =
            msg_send![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64];
        let windows: *mut AnyObject = msg_send![app, windows];
        let n: usize = msg_send![windows, count];
        for i in 0..n {
            let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            let t: *mut NSString = msg_send![w, title];
            if !t.is_null() && (*t).to_string() == title {
                let _: () = msg_send![w, setTitlebarAppearsTransparent: true];
                let _: () = msg_send![w, setBackgroundColor: color];
                let _: () = msg_send![w, setOpaque: true];
            }
        }
    }
}

/// macOS: run `f` when the person clicks the Dock icon or opens the app again while it is running.
/// winit does not pass this on, so its application delegate gets the missing method here.
/// Call on the main thread, once the event loop has started.
#[cfg(target_os = "macos")]
pub fn on_reopen(f: impl Fn() + Send + Sync + 'static) {
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{class, ffi, msg_send, sel};
    use std::sync::OnceLock;

    static REOPEN: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    extern "C-unwind" fn reopen(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, _visible: Bool) -> Bool {
        if let Some(f) = REOPEN.get() {
            f();
        }
        Bool::NO // handled; AppKit has nothing left to do
    }

    if REOPEN.set(Box::new(f)).is_err() {
        return;
    }
    // BOOL is encoded differently on Apple silicon and Intel.
    let types = if cfg!(target_arch = "aarch64") { c"B@:@B" } else { c"c@:@c" };
    // SAFETY: the function matches the signature AppKit documents for this selector.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        if delegate.is_null() {
            return;
        }
        let cls: *const AnyClass = (*delegate).class();
        let imp: Imp = std::mem::transmute(reopen as extern "C-unwind" fn(_, _, _, _) -> _);
        ffi::class_addMethod(cls.cast_mut(), sel!(applicationShouldHandleReopen:hasVisibleWindows:), imp, types.as_ptr());
        // AppKit notes which methods a delegate has when it is set, so set it again.
        let _: () = msg_send![app, setDelegate: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![app, setDelegate: delegate];
    }
}

pub fn open_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    let prog = "explorer";
    #[cfg(target_os = "macos")]
    let prog = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let prog = "xdg-open";
    std::process::Command::new(prog).arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// macOS: open the Accessibility pane of System Settings.
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_spots() {
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 30.0), egui::pos2(1000.0, 700.0));
        let at = |spot: &str| {
            let p = place(spot, egui::vec2(200.0, 30.0), area);
            (p.x, p.y)
        };
        assert_eq!(at("top-left"), (18.0, 48.0));
        assert_eq!(at("top-right"), (782.0, 48.0));
        assert_eq!(at("bottom-left"), (18.0, 652.0));
        assert_eq!(at("bottom-right"), (782.0, 652.0));
        assert_eq!(at("bottom-center"), (400.0, 652.0));
        assert_eq!(at("nonsense"), at("bottom-center"));
    }
}
