//! Audis: hold a key, speak, release. Clean text pastes at your cursor.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod engine;
mod groq;
mod hook;
mod keys;
mod paste;
mod platform;
mod single;
mod store;
mod text;
#[cfg(any(windows, target_os = "macos"))]
mod tray;
mod ui;

use eframe::egui::{IconData, ViewportBuilder};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

fn main() -> eframe::Result {
    let show = Arc::new(AtomicBool::new(false));
    let slot: Arc<OnceLock<engine::Engine>> = Arc::default();
    let (flag, running) = (show.clone(), slot.clone());
    let first = single::acquire(move || {
        flag.store(true, Ordering::SeqCst);
        if let Some(e) = running.get() {
            e.repaint();
        }
    });
    if !first && !ui::previewing() {
        return Ok(());
    }

    let dir = store::data_dir();
    let mkdir_error = std::fs::create_dir_all(&dir).err().map(|e| format!("could not create {}: {e}", dir.display()));
    let imported = store::Store::import_voxa(&dir, &store::voxa_dir());
    let (data, load_error) = store::Store::load(&dir);
    let eng = engine::Engine::start(data, dir, load_error.or(mkdir_error));
    if let Some(note) = imported {
        eng.log(note);
    }
    let _ = slot.set(eng.clone());

    let icon = Arc::new(app_icon());
    // The root window is the overlay pill; see `ui`.
    let viewport = ViewportBuilder::default()
        .with_title("Audis overlay")
        .with_inner_size(ui::OVERLAY_SIZE)
        .with_position([0.0, 0.0])
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_active(false)
        .with_icon(icon.clone());
    let open = !std::env::args().any(|a| a == "--hidden");
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if !open || ui::previewing() {
        // Starting in the background must not take the keyboard from the app in front.
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native(
        "Audis",
        options,
        Box::new(move |cc| Ok(Box::new(ui::AudisApp::new(cc, eng, show, icon, open)))),
    )
}

fn app_icon() -> IconData {
    // On macOS this replaces the bundle's icon in the Dock, so it needs the same margin around it
    // as other Mac icons. Windows and Linux icons fill their square.
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../build/icon-macos.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../build/icon.png");
    let img = image::load_from_memory(png).expect("bundled icon is valid").to_rgba8();
    let (width, height) = img.dimensions();
    IconData { rgba: img.into_raw(), width, height }
}
