//! Tray / menu-bar icon: pick a style, open the window, quit.

use crate::text::MODES;
use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum Action {
    Open,
    Quit,
    Mode(&'static str),
}

pub struct Tray {
    _icon: TrayIcon,
    modes: Vec<(&'static str, CheckMenuItem)>,
    rx: Receiver<Action>,
}

impl Tray {
    /// Must be called on the main thread, after the event loop has started.
    pub fn new(mode: &str, ctx: &egui::Context) -> Result<Self, String> {
        let menu = Menu::new();
        let mut modes = Vec::new();
        for m in &MODES {
            let item = CheckMenuItem::with_id(m.id, m.name, true, m.id == mode, None);
            menu.append(&item).map_err(|e| e.to_string())?;
            modes.push((m.id, item));
        }
        menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
        menu.append(&MenuItem::with_id("open", "Open Audis", true, None)).map_err(|e| e.to_string())?;
        menu.append(&MenuItem::with_id("quit", "Quit", true, None)).map_err(|e| e.to_string())?;

        let (tx, rx) = mpsc::channel();
        let (menu_tx, menu_ctx) = (tx.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let action = match e.id.0.as_str() {
                "open" => Action::Open,
                "quit" => Action::Quit,
                id => match MODES.iter().find(|m| m.id == id) {
                    Some(m) => Action::Mode(m.id),
                    None => return,
                },
            };
            let _ = menu_tx.send(action);
            menu_ctx.request_repaint();
        })));

        let b = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Audis: hold your talk key to dictate");
        #[cfg(target_os = "macos")]
        let b = {
            let _ = tx;
            b.with_icon_templated(template_icon()?)
        };
        #[cfg(windows)]
        let b = {
            use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
            let click_ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    let _ = tx.send(Action::Open);
                    click_ctx.request_repaint();
                }
            }));
            b.with_icon(colour_icon()?).with_menu_on_left_click(false)
        };
        Ok(Self { _icon: b.build().map_err(|e| e.to_string())?, modes, rx })
    }

    pub fn actions(&self) -> Vec<Action> {
        self.rx.try_iter().collect()
    }

    /// Show `mode` as the checked item. (Clicking a check item toggles it natively, so always compare.)
    pub fn sync(&self, mode: &str) {
        for (id, item) in &self.modes {
            if item.is_checked() != (*id == mode) {
                item.set_checked(*id == mode);
            }
        }
    }
}

#[cfg(windows)]
fn colour_icon() -> Result<Icon, String> {
    let img = image::load_from_memory(include_bytes!("../build/tray.png")).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
}

/// The logo's bars in black with alpha, which macOS tints to match the menu bar.
#[cfg(target_os = "macos")]
fn template_icon() -> Result<Icon, String> {
    const N: u32 = 36;
    const HALF: f32 = 2.3; // half a bar's width
    // The logo's grid, without the tile around it, scaled to fill the icon.
    let at = |v: f32, centre: f32| (v - centre) * 0.46 + N as f32 / 2.0;
    let mut px = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cover = crate::ui::LOGO_BARS.iter().fold(0f32, |best, &(bx, top, bottom)| {
                let dy = (at(top, 51.0) - fy).max(fy - at(bottom, 51.0)).max(0.0);
                let d = (fx - at(bx, 50.0)).hypot(dy) - HALF;
                best.max((0.5 - d).clamp(0.0, 1.0))
            });
            px.extend_from_slice(&[0, 0, 0, (cover * 255.0) as u8]);
        }
    }
    Icon::from_rgba(px, N, N).map_err(|e| e.to_string())
}
