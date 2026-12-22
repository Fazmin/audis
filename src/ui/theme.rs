//! Colours, fonts and widget styling. Two palettes: neutral greys close to Microsoft Teams in
//! dark mode, warm paper in light mode, both with pink for the talk key and current state. Headings and transcripts are set in a serif, controls in a quiet sans.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Theme, Vec2, epaint::text::{FontTweak, VariationCoords},
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

macro_rules! palette {
    ($($name:ident: $dark:literal, $light:literal;)*) => {
        pub struct Palette { $(pub $name: Color32),* }
        pub const DARK: Palette = Palette { $($name: hex($dark)),* };
        pub const LIGHT: Palette = Palette { $($name: hex($light)),* };
        $(pub fn $name() -> Color32 { pal().$name })*
    };
}

palette! {
    //            dark      light
    bg:           0x1f1f1f, 0xfaf9f5;
    ink:          0xf5f5f5, 0x1f1a1d;
    mute:         0xadadad, 0x6b6065;
    plane:        0x292929, 0xf1eee7;
    line:         0x3d3d3d, 0xdfd9d0;
    accent:       0xff2e93, 0xcc1169;
    red:          0xff8f9c, 0xb42318;
    card:         0x292929, 0xffffff;
    nav_on:       0x402736, 0xf8e3ec;
    console_border: 0x5c4050, 0xebc9d8;
    chip_border:  0x616161, 0xcdb9c1;
    live:         0xdedede, 0x43383d;
    wave_idle:    0x6e5f67, 0xcfb4c0;
    wave_busy:    0xff8cc6, 0xe0679f;
    hover:        0x333333, 0xebe6dd;
}

/// The overlay pill floats over other apps, so it keeps the dark palette in both modes.
pub const PILL: Color32 = hex(0x1f1f1f);
pub const PILL_IDLE_BAR: Color32 = hex(0x969691);

static LIGHT_ON: AtomicBool = AtomicBool::new(false);

fn pal() -> &'static Palette {
    if LIGHT_ON.load(Ordering::Relaxed) { &LIGHT } else { &DARK }
}

/// Switch every colour and the egui widget style. Call between frames, not during one.
pub fn set_light(ctx: &egui::Context, light: bool) {
    LIGHT_ON.store(light, Ordering::Relaxed);
    let theme = if light { Theme::Light } else { Theme::Dark };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| restyle(s, light));
}

const SANS: &[u8] = include_bytes!("../../assets/HankenGrotesk.ttf");
const SERIF: &[u8] = include_bytes!("../../assets/SourceSerif4.ttf");

#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Medium,
    Semi,
    /// Serif for running text: transcripts.
    Read,
    /// Serif for headings and large figures.
    Title,
}

impl W {
    const ALL: [W; 5] = [W::Regular, W::Medium, W::Semi, W::Read, W::Title];

    fn family(self) -> FontFamily {
        match self {
            W::Regular => FontFamily::Proportional,
            W::Medium => FontFamily::Name("sans500".into()),
            W::Semi => FontFamily::Name("sans600".into()),
            W::Read => FontFamily::Name("serif".into()),
            W::Title => FontFamily::Name("title".into()),
        }
    }

    fn data(self) -> FontData {
        let (bytes, coords) = match self {
            W::Regular => (SANS, VariationCoords::new([(b"wght", 400.0)])),
            W::Medium => (SANS, VariationCoords::new([(b"wght", 500.0)])),
            W::Semi => (SANS, VariationCoords::new([(b"wght", 600.0)])),
            W::Read => (SERIF, VariationCoords::new([(b"wght", 400.0), (b"opsz", 16.0)])),
            W::Title => (SERIF, VariationCoords::new([(b"wght", 460.0), (b"opsz", 36.0)])),
        };
        FontData::from_static(bytes).tweak(FontTweak { coords, ..Default::default() })
    }
}

pub fn font(size: f32, w: W) -> FontId {
    FontId::new(size, w.family())
}

/// Chinese, Japanese or Korean text, which the bundled fonts do not cover.
pub fn is_cjk(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

fn system_cjk() -> Vec<(String, FontData)> {
    #[cfg(target_os = "macos")]
    let paths = ["/System/Library/Fonts/Supplemental/Arial Unicode.ttf"];
    #[cfg(windows)]
    let paths = [r"C:\Windows\Fonts\msyh.ttc", r"C:\Windows\Fonts\malgun.ttf", r"C:\Windows\Fonts\YuGothR.ttc"];
    #[cfg(not(any(windows, target_os = "macos")))]
    let paths = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    ];
    paths.iter().filter_map(|p| Some(((*p).to_string(), FontData::from_owned(std::fs::read(p).ok()?)))).collect()
}

/// Load the fonts. `cjk` adds a system font for those scripts; it is large, so only on demand.
pub fn install_fonts(ctx: &egui::Context, cjk: bool) {
    let mut defs = FontDefinitions::default();
    let mut fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if cjk {
        for (name, data) in system_cjk() {
            defs.font_data.insert(name.clone(), Arc::new(data));
            fallback.push(name);
        }
    }
    for w in W::ALL {
        let name = format!("audis-{}", w.family());
        defs.font_data.insert(name.clone(), Arc::new(w.data()));
        let mut chain = vec![name];
        chain.extend(fallback.iter().cloned());
        defs.families.insert(w.family(), chain);
    }
    ctx.set_fonts(defs);
}

fn restyle(style: &mut egui::Style, light: bool) {
    style.text_styles = [
        (TextStyle::Small, font(13.0, W::Regular)),
        (TextStyle::Body, font(16.0, W::Regular)),
        (TextStyle::Button, font(15.0, W::Medium)),
        (TextStyle::Heading, font(22.0, W::Title)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();

    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0, 8.0);
    s.button_padding = Vec2::new(14.0, 9.0);
    s.interact_size = Vec2::new(40.0, 34.0);
    s.combo_height = 320.0;
    s.menu_margin = Margin::same(6);
    s.scroll.floating = true;
    s.scroll.bar_width = 8.0;

    let v = &mut style.visuals;
    v.dark_mode = !light;
    v.override_text_color = None;
    v.panel_fill = bg();
    v.window_fill = card();
    v.window_stroke = Stroke::new(1.0, line());
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = bg();
    v.text_edit_bg_color = Some(bg());
    v.faint_bg_color = plane();
    v.hyperlink_color = accent();
    v.selection.bg_fill = accent().gamma_multiply(if light { 0.22 } else { 0.35 });
    v.selection.stroke = Stroke::new(1.0, ink());
    v.text_cursor.stroke = Stroke::new(2.0, accent());
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if light { 36 } else { 120 }) };
    v.popup_shadow = v.window_shadow;

    let r = CornerRadius::same(10);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = plane();
    w.noninteractive.weak_bg_fill = plane();
    w.noninteractive.bg_stroke = Stroke::new(1.0, line());
    w.noninteractive.fg_stroke = Stroke::new(1.0, ink());
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = plane();
    w.inactive.weak_bg_fill = bg();
    w.inactive.bg_stroke = Stroke::new(1.0, line());
    w.inactive.fg_stroke = Stroke::new(1.0, ink());
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = hover();
    w.hovered.weak_bg_fill = hover();
    w.hovered.bg_stroke = Stroke::new(1.0, chip_border());
    w.hovered.fg_stroke = Stroke::new(1.5, ink());
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = nav_on();
    w.active.weak_bg_fill = nav_on();
    w.active.bg_stroke = Stroke::new(1.0, accent());
    w.active.fg_stroke = Stroke::new(1.5, ink());
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.active;
}
