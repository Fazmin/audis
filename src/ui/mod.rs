//! The window layer. The root viewport is the small overlay pill: transparent, click-through and
//! always present, so the event loop keeps running while the main window is closed to the tray.
//! The main window is a second viewport that exists only while it is open.

pub mod theme;
mod views;
mod widgets;

use crate::audio::Levels;
use crate::engine::{Engine, Phase, Shared, engine_ok};
use crate::hook::{self, HookStatus};
use crate::store::Config;
use crate::{keys, platform};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CursorIcon, Frame, IconData, Margin, Panel, Rect, ScrollArea,
    Sense, Stroke, TextureHandle, TextureOptions, Ui, ViewportBuilder, ViewportCommand, ViewportId,
    pos2, vec2,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use theme::{W, font};
#[cfg(target_os = "macos")]
pub use widgets::LOGO_BARS;
use widgets::*;

const WINDOW_SIZE: [f32; 2] = [1040.0, 720.0];

/// Size of the (mostly transparent) overlay window. The pill is drawn inside it, against the side
/// of the screen it is placed on.
pub const OVERLAY_SIZE: egui::Vec2 = egui::Vec2::new(220.0, 32.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Home,
    Features,
    History,
    Style,
    Dictionary,
    Snippets,
    Settings,
}

const NAV: [(View, &str); 7] = [
    (View::Home, "Home"),
    (View::Features, "Features"),
    (View::History, "History"),
    (View::Style, "Style"),
    (View::Dictionary, "Dictionary"),
    (View::Snippets, "Snippets"),
    (View::Settings, "Settings"),
];

/// Work that locks the shared state itself, so it runs once the frame has released it.
pub enum After {
    TestPaste,
    MicChanged,
}

pub struct AudisApp {
    eng: Engine,
    levels: Arc<Levels>,
    show: Arc<AtomicBool>,
    icon: Arc<IconData>,
    gradient: TextureHandle,
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<crate::tray::Tray>,
    open: bool,
    focus: bool,
    theme_frames: u8,
    light: bool,
    cjk: bool,
    view: View,
    cfg_snapshot: Config,
    after: Vec<After>,
    console_h: f32,
    copied: Option<(i64, Instant)>,
    query: String,
    d_from: String,
    d_to: String,
    s_trig: String,
    s_text: String,
    overlay_configured: bool,
    overlay_pos: Option<egui::Pos2>,
    overlay_phase: Phase,
    overlay_flash: String,
}

fn main_id() -> ViewportId {
    ViewportId::from_hash_of("audis-main")
}

/// The console's background: a radial glow from the top-left corner, as in the original CSS.
fn gradient_image(light: bool) -> ColorImage {
    let stops = if light {
        [(0.0f32, [0xfbu8, 0xd9, 0xe7]), (0.55, [0xfd, 0xf0, 0xf3]), (1.0, [0xff, 0xfd, 0xfa])]
    } else {
        [(0.0, [0x4c, 0x26, 0x3a]), (0.55, [0x31, 0x28, 0x2d]), (1.0, [0x29, 0x29, 0x29])]
    };
    let (w, h) = (256usize, 128usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / (w - 1) as f32 / 1.2, y as f32 / (h - 1) as f32 / 1.4);
            let d = fx.hypot(fy).min(1.0);
            let i = usize::from(d > stops[1].0);
            let (a, b) = (stops[i], stops[i + 1]);
            let k = (d - a.0) / (b.0 - a.0);
            let c = |n: usize| (f32::from(a.1[n]) + (f32::from(b.1[n]) - f32::from(a.1[n])) * k).round() as u8;
            px.push(Color32::from_rgb(c(0), c(1), c(2)));
        }
    }
    ColorImage::new([w, h], px)
}

impl AudisApp {
    pub fn new(cc: &eframe::CreationContext<'_>, eng: Engine, show: Arc<AtomicBool>, icon: Arc<IconData>, open: bool) -> Self {
        eng.set_ctx(cc.egui_ctx.clone());
        let (cfg, cjk) = {
            let s = eng.lock();
            let store = &s.store;
            let cjk = cjk_language(&store.cfg.lang) || store.hist.iter().any(|h| h.out.chars().any(theme::is_cjk));
            (store.cfg.clone(), cjk)
        };
        #[cfg(target_os = "macos")]
        {
            let (show, eng) = (show.clone(), eng.clone());
            platform::on_reopen(move || {
                show.store(true, Ordering::SeqCst);
                eng.repaint();
            });
        }
        let light = cfg.light();
        theme::install_fonts(&cc.egui_ctx, cjk);
        theme::set_light(&cc.egui_ctx, light);
        #[cfg(any(windows, target_os = "macos"))]
        let tray = match crate::tray::Tray::new(&cfg.mode, &cc.egui_ctx) {
            Ok(t) => Some(t),
            Err(e) => {
                eng.log(format!("tray icon unavailable: {e}"));
                None
            }
        };
        Self {
            levels: eng.levels(),
            show,
            icon,
            gradient: cc.egui_ctx.load_texture("console", gradient_image(light), TextureOptions::LINEAR),
            #[cfg(any(windows, target_os = "macos"))]
            tray,
            open,
            focus: open && !previewing(),
            theme_frames: 0,
            light,
            cjk,
            view: start_view(),
            cfg_snapshot: cfg,
            after: Vec::new(),
            console_h: 230.0,
            copied: None,
            query: String::new(),
            d_from: String::new(),
            d_to: String::new(),
            s_trig: String::new(),
            s_text: String::new(),
            overlay_configured: false,
            overlay_pos: None,
            overlay_phase: Phase::Idle,
            overlay_flash: String::new(),
            eng,
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn has_tray(&self) -> bool {
        false
    }

    /// Pick up a changed theme or language before anything is drawn this frame.
    fn sync_look(&mut self, ctx: &egui::Context) {
        let (light, cjk) = {
            let s = self.eng.lock();
            (s.store.cfg.light(), cjk_language(&s.store.cfg.lang))
        };
        if light != self.light {
            self.light = light;
            self.theme_frames = 0;
            theme::set_light(ctx, light);
            self.gradient.set(gradient_image(light), TextureOptions::LINEAR);
        }
        if cjk && !self.cjk {
            self.cjk = true;
            theme::install_fonts(ctx, true);
        }
    }

    fn quit(ctx: &egui::Context) {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            use crate::tray::Action;
            let Some(tray) = &mut self.tray else { return };
            let actions = tray.actions();
            let mut mode = None;
            for a in actions {
                match a {
                    Action::Open => self.show.store(true, Ordering::SeqCst),
                    Action::Quit => Self::quit(ctx),
                    Action::Mode(m) => mode = Some(m),
                }
            }
            if let Some(m) = mode {
                self.eng.lock().store.cfg.mode = m.into();
                self.eng.save();
            }
            let current = self.eng.lock().store.cfg.mode.clone();
            tray.sync(&current);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = ctx;
    }

    // ----- overlay pill -----

    fn overlay(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (phase, flash, spot) = {
            let s = self.eng.lock();
            let flash = s.flash.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_millis(1500));
            (s.phase, flash.map(|(m, _)| m.clone()), s.store.cfg.pill.clone())
        };
        let visible = phase != Phase::Idle || flash.is_some();
        if visible {
            // Keep the last content while fading out.
            self.overlay_phase = phase;
            self.overlay_flash = if phase == Phase::Idle { flash.unwrap_or_default() } else { String::new() };
        }

        if !self.overlay_configured {
            platform::configure_overlay(frame);
            self.overlay_configured = true;
        }
        let (monitor, ppp) = ctx.input(|i| (i.viewport().monitor_size, i.pixels_per_point()));
        if let Some(pos) = platform::overlay_position(&spot, OVERLAY_SIZE, monitor, ppp) {
            if self.overlay_pos != Some(pos) {
                self.overlay_pos = Some(pos);
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            }
        }

        let alpha = ctx.animate_bool_with_time(egui::Id::unique("overlay"), visible, 0.1);
        if visible {
            // 60 fps while you talk, so the bars keep up with your voice.
            let ms = if phase == Phase::Rec { 16 } else { 33 };
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        if alpha <= 0.0 {
            return;
        }
        let p = ui.painter();
        let area = ui.max_rect().shrink(1.0);
        let a = |col: Color32| col.gamma_multiply(alpha);
        let label = (self.overlay_phase == Phase::Idle)
            .then(|| p.layout_no_wrap(self.overlay_flash.clone(), font(13.0, W::Medium), a(theme::DARK.ink)));
        // The pill is just the level bars, or a short message, with no logo.
        const PILL_W: f32 = 82.0;
        const BARS: usize = 11;
        const STEP: f32 = 4.2;
        const PAD: f32 = 14.0;
        let bars_w = STEP * (BARS - 1) as f32;
        let w = label.as_ref().map_or(PILL_W, |g| (g.size().x + 2.0 * PAD).min(area.width()));
        let x = if spot.ends_with("left") {
            area.left()
        } else if spot.ends_with("right") {
            area.right() - w
        } else {
            area.center().x - w / 2.0
        };
        let pill = Rect::from_min_size(pos2(x, area.center().y - 14.0), vec2(w, 28.0));
        let c = pill.center();
        p.rect(pill, 14, a(theme::PILL), Stroke::new(1.0, a(theme::DARK.console_border)), egui::StrokeKind::Inside);
        if let Some(g) = label {
            p.galley(pos2(pill.left() + PAD, c.y - g.size().y / 2.0), g, a(theme::DARK.ink));
            return;
        }
        // The newest level drives the middle bar and older ones spread outward, so your voice
        // ripples out from the centre and every bar reacts within about 150 ms.
        let mid = BARS / 2;
        let levels = self.levels.recent(mid + 1);
        let t = ui.input(|i| i.time) as f32;
        let x0 = c.x - bars_w / 2.0;
        for i in 0..BARS {
            let age = i.abs_diff(mid);
            let (v, col) = if self.overlay_phase == Phase::Rec {
                let v = levels.len().checked_sub(1 + age).map_or(0.0, |j| levels[j]);
                (v * (1.0 - 0.05 * age as f32), theme::DARK.accent)
            } else {
                (0.2 + 0.2 * (t * 7.0 - i as f32 * 0.6).sin(), theme::PILL_IDLE_BAR)
            };
            capsule(p, x0 + i as f32 * STEP, c.y, 0.8 + v * 7.0, 1.6, a(col));
        }
    }

    // ----- main window -----

    fn main_window(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ui.input(|i| i.viewport().close_requested()) {
            if self.has_tray() {
                self.open = false;
            } else {
                Self::quit(&ctx);
            }
            return;
        }
        // Matching title bar. The window ignores this until it exists, so repeat it for a few frames.
        if self.theme_frames < 3 {
            self.theme_frames += 1;
            let theme = if self.light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark };
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(theme));
            #[cfg(target_os = "macos")]
            platform::style_titlebar("Audis", self.light, theme::bg());
            ctx.request_repaint();
        }
        let eng = self.eng.clone();
        let mut guard = eng.lock();
        let sh = &mut *guard;
        self.cfg_snapshot = sh.store.cfg.clone();

        if sh.phase == Phase::Rec && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.eng.cancel();
        }

        ui.painter().rect_filled(ui.max_rect(), 0, theme::bg());
        let narrow = ui.available_width() < 720.0;
        let mut toggled = false;
        if narrow {
            Panel::top("top")
                .show_separator_line(false)
                .frame(Frame::NONE.fill(theme::plane()).inner_margin(Margin::symmetric(10, 8)))
                .show(ui, |ui| {
                    ScrollArea::horizontal().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            brand(ui);
                            toggled |= theme_button(ui, self.light).clicked();
                            self.nav(ui, true);
                        });
                    });
                });
        } else {
            Panel::left("side")
                .resizable(false)
                .show_separator_line(false)
                .exact_size(220.0)
                .frame(Frame::NONE.fill(theme::plane()).inner_margin(Margin::symmetric(14, 22)))
                .show(ui, |ui| {
                    brand(ui);
                    ui.add_space(12.0);
                    self.nav(ui, false);
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        Frame::NONE.inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| {
                            foot(ui, sh);
                            ui.add_space(12.0);
                            toggled |= theme_button(ui, self.light).clicked();
                        });
                    });
                });
        }
        if toggled {
            sh.store.cfg.flip_theme();
            self.eng.save();
            ctx.request_repaint();
        }

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let pad = (ui.available_width() * 0.04).clamp(18.0, 40.0);
            ScrollArea::vertical().id_salt(self.view as u8).auto_shrink(false).show(ui, |ui| {
                Frame::NONE.inner_margin(Margin::same(pad as i8)).show(ui, |ui| {
                    let w = ui.available_width().min(960.0);
                    ui.set_width(w);
                    self.banner(ui, sh);
                    match self.view {
                        View::Home => self.home(ui, sh),
                        View::Features => self.features(ui),
                        View::History => self.history(ui, sh),
                        View::Style => self.style(ui, sh),
                        View::Dictionary => self.dictionary(ui, sh),
                        View::Snippets => self.snippets(ui, sh),
                        View::Settings => self.settings(ui, sh),
                    }
                });
            });
        });
        toast(ui, sh);

        // The talk-key picker only makes sense while Settings is on screen.
        if sh.capture.is_some() && self.view != View::Settings {
            self.eng.cancel_capture();
        }
        if sh.phase != Phase::Idle {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_secs(30)); // usage "frees up in" text
        }
    }

    fn nav(&mut self, ui: &mut Ui, inline: bool) {
        ui.spacing_mut().item_spacing.y = 4.0;
        for (v, name) in NAV {
            let on = self.view == v;
            let f = font(16.0, if on { W::Semi } else { W::Medium });
            let g = ui.painter().layout_no_wrap(name.into(), f, Color32::PLACEHOLDER);
            let w = if inline { g.size().x + 24.0 } else { ui.available_width() };
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
            let fill = if on {
                theme::nav_on()
            } else if resp.hovered() || resp.has_focus() {
                theme::hover()
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 10, fill);
            let at = pos2(rect.left() + if inline { 12.0 } else { 14.0 }, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(at, g, if on { theme::accent() } else { theme::ink() });
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.view = v;
            }
        }
    }

    fn banner(&mut self, ui: &mut Ui, sh: &Shared) {
        let (msg, action) = if sh.hook == HookStatus::NeedsPermission {
            ("Allow Accessibility access so Audis can hear your talk key and paste into other apps. Already on? Remove Audis from that list, then allow it again.", "Allow access")
        } else if !engine_ok(&sh.store.cfg) && self.view != View::Settings {
            if sh.store.cfg.engine == "groq" {
                ("Add your free Groq key to turn on fast cloud transcription, or switch to Local Whisper in Settings.", "Open Settings")
            } else {
                ("Local Whisper needs a command to run. Add one in Settings.", "Open Settings")
            }
        } else {
            return;
        };
        let mut clicked = false;
        Frame::NONE
            .fill(theme::card())
            .stroke(Stroke::new(1.0, theme::chip_border()))
            .corner_radius(12)
            .inner_margin(Margin::symmetric(16, 14))
            .show(ui, |ui| {
                let w = ui.available_width();
                ui.set_width(w);
                let label = egui::Label::new(text(msg, 15.0, W::Medium, theme::ink())).wrap();
                if w < 520.0 {
                    ui.add(label);
                    ui.add_space(4.0);
                    clicked = accent_button(ui, action, true).clicked();
                } else {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(w - 160.0);
                            ui.add(label);
                        });
                        clicked = accent_button(ui, action, true).clicked();
                    });
                }
            });
        ui.add_space(12.0);
        if clicked {
            if sh.hook == HookStatus::NeedsPermission {
                hook::request_accessibility();
                platform::open_accessibility_settings();
            } else {
                self.view = View::Settings;
            }
        }
    }
}

/// Languages whose transcripts need a system font ("auto" can produce any of them).
fn cjk_language(lang: &str) -> bool {
    matches!(lang, "ko" | "ja" | "zh" | "auto")
}

/// Debug builds accept `--view <name>` to open on a given page, for screenshots. Such a run does
/// not take the keyboard focus from the app in front.
pub fn previewing() -> bool {
    cfg!(debug_assertions) && std::env::args().any(|a| a == "--view")
}

fn start_view() -> View {
    let mut args = std::env::args().skip_while(|a| a != "--view").skip(1);
    let wanted = if cfg!(debug_assertions) { args.next() } else { None };
    NAV.iter().find(|(_, n)| wanted.as_ref().is_some_and(|w| n.eq_ignore_ascii_case(w))).map_or(View::Home, |(v, _)| *v)
}

fn brand(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(30.0), Sense::hover());
        logo(ui.painter(), r, theme::accent(), Color32::WHITE);
        ui.label(text("Audis", 24.0, W::Title, theme::ink()));
    });
}

/// Engine and talk-key status at the bottom of the sidebar. Laid out bottom-up.
fn foot(ui: &mut Ui, sh: &Shared) {
    let cfg = &sh.store.cfg;
    let key = match &sh.hook {
        HookStatus::Ready => format!("Hold {}", keys::combo_name(&cfg.hold_keys)),
        HookStatus::Starting => "Starting key listener…".into(),
        HookStatus::NeedsPermission => "Needs Accessibility access".into(),
        HookStatus::Failed(_) => "Key listener not running".into(),
    };
    let ok = engine_ok(cfg);
    let engine = match (cfg.engine.as_str(), ok) {
        ("local", true) => "Local Whisper",
        ("local", false) => "Add a local command",
        (_, true) => "Groq Whisper",
        (_, false) => "Add a Groq key",
    };
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.add(egui::Label::new(text(key, 13.0, W::Regular, theme::mute())).wrap());
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
        if ok {
            ui.painter().circle_filled(r.center(), 7.0, theme::accent().gamma_multiply(0.25));
        }
        ui.painter().circle_filled(r.center(), 4.0, if ok { theme::accent() } else { theme::mute() });
        ui.label(text(engine, 13.0, W::Medium, theme::ink()));
    });
}

fn toast(ui: &mut Ui, sh: &mut Shared) {
    let Some((msg, at)) = &sh.toast else { return };
    let life = Duration::from_secs(5);
    let Some(left) = life.checked_sub(at.elapsed()) else {
        sh.toast = None;
        return;
    };
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(theme::card())
                .stroke(Stroke::new(1.0, theme::chip_border()))
                .corner_radius(12)
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.add(egui::Label::new(text(msg, 15.0, W::Medium, theme::ink())).wrap());
                });
        });
    ui.ctx().request_repaint_after(left);
}

impl eframe::App for AudisApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_tray(&ctx);
        self.sync_look(&ctx);
        if self.show.swap(false, Ordering::SeqCst) {
            if !self.open {
                self.theme_frames = 0;
            }
            self.open = true;
            self.focus = true;
        }
        self.overlay(ui, frame);

        if self.open {
            let b = ViewportBuilder::default()
                .with_title("Audis")
                .with_active(!previewing())
                .with_inner_size(WINDOW_SIZE)
                .with_min_inner_size([380.0, 560.0])
                .with_transparent(false)
                .with_icon(self.icon.clone());
            ctx.show_viewport_immediate(main_id(), b, |ui, _| self.main_window(ui));
            if std::mem::take(&mut self.focus) {
                ctx.send_viewport_cmd_to(main_id(), ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(main_id(), ViewportCommand::Focus);
            }
        } else if self.eng.lock().capture.is_some() {
            self.eng.cancel_capture();
        }
        for a in std::mem::take(&mut self.after) {
            match a {
                After::TestPaste => self.eng.test_paste(),
                After::MicChanged => self.eng.mic_changed(),
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.eng.write_now();
    }
}
