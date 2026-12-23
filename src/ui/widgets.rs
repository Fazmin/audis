//! Small custom widgets shared by the views.

use super::theme::{self, W, font};
use crate::engine::Phase;
use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, CursorIcon, Margin, Mesh, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, Role, pos2, vec2,
};

pub fn text(s: impl Into<String>, size: f32, w: W, color: Color32) -> RichText {
    RichText::new(s).font(font(size, w)).color(color)
}

pub fn mute(ui: &mut Ui, s: impl Into<String>, size: f32) -> Response {
    ui.add(egui::Label::new(text(s, size, W::Regular, theme::mute())).wrap())
}

/// Vertical padding that makes a button as tall as a text field. Padding rather than a minimum
/// height, because top-aligned rows would otherwise leave the label above centre.
const BUTTON_PAD: f32 = 10.0;

pub fn button(ui: &mut Ui, label: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.y = BUTTON_PAD;
        ui.add(Button::new(text(label, 15.0, W::Medium, theme::ink())))
    })
    .inner
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn small_button(ui: &mut Ui, label: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(10.0, 7.0);
        ui.add(Button::new(text(label, 14.0, W::Regular, theme::ink())))
    })
    .inner
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn accent_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.y = BUTTON_PAD;
        ui.add_enabled(
            enabled,
            Button::new(text(label, 15.0, W::Semi, Color32::WHITE))
                .fill(theme::accent())
                .stroke(Stroke::new(1.0, theme::accent())),
        )
    })
    .inner
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn chip(ui: &mut Ui, label: &str, on: bool) -> Response {
    let (fill, stroke) = if on {
        (theme::accent(), theme::accent())
    } else {
        (Color32::TRANSPARENT, theme::chip_border())
    };
    ui.add(
        Button::new(text(label, 14.0, if on { W::Semi } else { W::Regular }, if on { Color32::WHITE } else { theme::ink() }))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(17)
            .min_size(vec2(0.0, 34.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn input(ui: &mut Ui, value: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .hint_text(text(hint, 16.0, W::Regular, theme::mute().gamma_multiply(0.75)))
            .margin(Margin::symmetric(12, 9))
            .desired_width(f32::INFINITY),
    )
}

pub fn password(ui: &mut Ui, value: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .password(true)
            .hint_text(text(hint, 16.0, W::Regular, theme::mute().gamma_multiply(0.75)))
            .margin(Margin::symmetric(12, 9))
            .desired_width(f32::INFINITY),
    )
}

pub fn area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> Response {
    ui.add(
        TextEdit::multiline(value)
            .hint_text(text(hint, 16.0, W::Regular, theme::mute().gamma_multiply(0.75)))
            .margin(Margin::symmetric(12, 9))
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    )
}

/// Label, optional help text, then the control.
pub fn field(ui: &mut Ui, label: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(8.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(text(label, 16.0, W::Medium, theme::ink()));
        if !help.is_empty() {
            mute(ui, help, 14.0);
        }
        add(ui);
    });
    ui.add_space(8.0);
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let size = vec2(38.0, 22.0);
    let gap = 12.0;
    let galley = ui.painter().layout(
        label.to_string(),
        font(16.0, W::Medium),
        theme::ink(),
        (ui.available_width() - size.x - gap).max(80.0),
    );
    let h = galley.size().y.max(size.y) + 10.0;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(size.x + gap + galley.size().x, h), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (enabled, state) = (ui.is_enabled(), *on);
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, state, label));
    let k = ui.ctx().animate_bool(resp.id, *on);
    let track = Rect::from_center_size(pos2(rect.left() + size.x / 2.0, rect.center().y), size);
    let p = ui.painter();
    p.rect(
        track,
        CornerRadius::same(11),
        theme::line().lerp_to_gamma(theme::accent(), k),
        if resp.has_focus() { Stroke::new(2.0, theme::ink()) } else { Stroke::NONE },
        StrokeKind::Outside,
    );
    let x = egui::lerp(track.left() + 11.0..=track.right() - 11.0, k);
    p.circle_filled(pos2(x, track.center().y), 8.0, theme::mute().lerp_to_gamma(Color32::WHITE, k));
    p.galley(pos2(track.right() + gap, rect.center().y - galley.size().y / 2.0), galley, theme::ink());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Sun or moon button that flips between light and dark mode.
pub fn theme_button(ui: &mut Ui, light: bool) -> Response {
    let label = if light { "Switch to dark mode" } else { "Switch to light mode" };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    let fill = if hot { theme::hover() } else { theme::plane() };
    p.rect(rect, 10, fill, Stroke::new(1.0, theme::line()), StrokeKind::Inside);
    let c = rect.center();
    if light {
        // Moon: a disc with a bite taken out of it.
        p.circle_filled(c + vec2(-0.5, 0.5), 7.0, theme::ink());
        p.circle_filled(c + vec2(3.0, -2.5), 6.0, fill);
    } else {
        p.circle_filled(c, 4.0, theme::ink());
        for i in 0..8 {
            let d = Vec2::angled(i as f32 * std::f32::consts::TAU / 8.0);
            p.line_segment([c + 6.5 * d, c + 9.0 * d], Stroke::new(1.5, theme::ink()));
        }
    }
    resp.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Copy,
    /// A check mark, shown for a moment after copying.
    Copied,
    Delete,
}

/// A borderless icon button for list rows. `label` is its tooltip and its name for screen readers.
pub fn icon_button(ui: &mut Ui, glyph: Glyph, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        p.rect_filled(rect, 8, theme::hover());
    }
    if resp.has_focus() {
        p.rect_stroke(rect, 8, Stroke::new(1.5, theme::ink()), StrokeKind::Inside);
    }
    let color = match glyph {
        Glyph::Copied => theme::accent(),
        Glyph::Delete if hot => theme::red(),
        _ if hot => theme::ink(),
        _ => theme::mute(),
    };
    let s = Stroke::new(1.5, color);
    let c = rect.center();
    let at = |x: f32, y: f32| c + vec2(x, y);
    match glyph {
        Glyph::Copy => {
            // Two sheets: the back one shows only where the front one does not cover it.
            p.add(Shape::line(vec![at(-2.0, 2.5), at(-6.0, 2.5), at(-6.0, -6.0), at(2.5, -6.0), at(2.5, -2.0)], s));
            p.rect_stroke(Rect::from_min_max(at(-2.0, -2.0), at(6.0, 6.0)), 2.0, s, StrokeKind::Middle);
        }
        Glyph::Copied => {
            p.add(Shape::line(vec![at(-5.5, 0.5), at(-1.5, 4.5), at(5.5, -4.0)], Stroke::new(2.0, color)));
        }
        Glyph::Delete => {
            // A bin: lid with a handle, a slightly tapered body and two ribs.
            p.line_segment([at(-6.5, -4.0), at(6.5, -4.0)], s);
            p.add(Shape::line(vec![at(-2.0, -4.0), at(-2.0, -6.5), at(2.0, -6.5), at(2.0, -4.0)], s));
            p.add(Shape::line(vec![at(-4.5, -4.0), at(-3.8, 6.5), at(3.8, 6.5), at(4.5, -4.0)], s));
            p.line_segment([at(-1.3, -1.0), at(-1.3, 3.5)], s);
            p.line_segment([at(1.3, -1.0), at(1.3, 3.5)], s);
        }
    }
    resp.on_hover_text(label).on_hover_cursor(CursorIcon::PointingHand)
}

/// Dashed placeholder shown when a list has nothing in it.
pub fn empty(ui: &mut Ui, msg: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let r = rect.shrink(1.0);
    let rad = 12.0;
    let mut path = Vec::new();
    for (c, start) in [
        (pos2(r.right() - rad, r.top() + rad), -90.0f32),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 90.0),
        (pos2(r.left() + rad, r.top() + rad), 180.0),
    ] {
        for i in 0..=8 {
            path.push(c + rad * Vec2::angled((start + 90.0 * i as f32 / 8.0).to_radians()));
        }
    }
    path.push(path[0]);
    ui.painter().extend(Shape::dashed_line(&path, Stroke::new(1.0, theme::chip_border()), 5.0, 4.0));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, msg, font(15.0, W::Regular), theme::mute());
}

pub fn page_head(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(text(title, 38.0, W::Title, theme::ink()));
    if !sub.is_empty() {
        mute(ui, sub, 14.0);
    }
    ui.add_space(10.0);
}

/// A vertical line with round ends.
pub fn capsule(p: &egui::Painter, x: f32, cy: f32, half: f32, width: f32, color: Color32) {
    let r = Rect::from_center_size(pos2(x, cy), vec2(width, (half * 2.0).max(width)));
    p.rect_filled(r, width / 2.0, color);
}

/// The logo's bars on a 100-unit grid: x, then the top and bottom of the bar's centre line.
/// Same numbers as `assets/logo.svg`.
pub const LOGO_BARS: [(f32, f32, f32); 5] =
    [(19.0, 63.0, 78.0), (34.5, 45.0, 68.0), (50.0, 24.0, 57.0), (65.5, 45.0, 68.0), (81.0, 63.0, 78.0)];

/// The logo: sound bars that form a letter A, on a rounded tile.
pub fn logo(p: &egui::Painter, rect: Rect, tile: Color32, bars: Color32) {
    let s = rect.width() / 100.0;
    p.rect_filled(rect, 23.0 * s, tile);
    for (x, top, bottom) in LOGO_BARS {
        let c = rect.min + vec2(x, (top + bottom) / 2.0) * s;
        capsule(p, c.x, c.y, ((bottom - top) / 2.0 + 5.25) * s, 10.5 * s, bars);
    }
}

/// The big round talk key. White with a pulsing ring while recording.
pub fn talk_button(ui: &mut Ui, d: f32, phase: Phase) -> Response {
    let (outer, resp) = ui.allocate_exact_size(Vec2::splat(d + 24.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            enabled,
            if phase == Phase::Rec { "Stop dictation" } else { "Start dictation" },
        )
    });
    let press = ui.ctx().animate_bool(resp.id.with("press"), resp.is_pointer_button_down_on());
    let r = d / 2.0 * (1.0 - 0.03 * press);
    let c = outer.center();
    let p = ui.painter();
    let time = ui.input(|i| i.time);

    match phase {
        Phase::Rec => {
            let k = (0.5 - 0.5 * (time * std::f64::consts::TAU / 1.4).cos()) as f32;
            p.circle_filled(c, r + 6.0 + 6.0 * k, theme::accent().gamma_multiply(0.38 - 0.2 * k));
        }
        _ => {
            p.circle_filled(c, r + 10.0, theme::accent().gamma_multiply(0.18));
        }
    }

    let (fill, icon) = match phase {
        Phase::Rec => (Color32::WHITE, theme::accent()),
        Phase::Busy => (theme::accent().lerp_to_gamma(theme::bg(), 0.35), Color32::WHITE),
        Phase::Idle if resp.hovered() => (theme::accent().lerp_to_gamma(Color32::WHITE, 0.08), Color32::WHITE),
        Phase::Idle => (theme::accent(), Color32::WHITE),
    };
    p.circle_filled(c, r, fill);
    p.add(crescent(c, r - 0.5, 8.0, Color32::from_black_alpha(46)));
    if phase == Phase::Busy {
        let a0 = time as f32 * 4.5;
        let pts = (0..=24).map(|i| c + (r + 5.0) * Vec2::angled(a0 + i as f32 / 24.0 * 1.6)).collect();
        p.add(Shape::line(pts, Stroke::new(3.0, theme::wave_busy())));
    }
    if resp.has_focus() {
        p.circle_stroke(c, r + 11.0, Stroke::new(2.0, theme::ink()));
    }
    mic(p, c, r * 0.84, icon);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Microphone glyph, drawn on the original icon's 24-unit grid.
fn mic(p: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let s = size / 24.0;
    let at = |x: f32, y: f32| c + vec2(x - 12.0, y - 12.0) * s;
    let stroke = Stroke::new(2.0 * s, color);
    p.rect_stroke(Rect::from_min_max(at(9.0, 3.0), at(15.0, 14.0)), 3.0 * s, stroke, StrokeKind::Middle);
    let arc: Vec<Pos2> = (0..=28)
        .map(|i| at(12.0, 11.0) + 7.0 * s * Vec2::angled(std::f32::consts::PI * (1.0 - i as f32 / 28.0)))
        .collect();
    let ends = [arc[0], arc[28], at(12.0, 21.0)];
    p.add(Shape::line(arc, stroke));
    p.line_segment([at(12.0, 18.0), at(12.0, 21.0)], stroke);
    for e in ends {
        p.circle_filled(e, s, color);
    }
}

/// Shading along the bottom edge of a circle: the part not covered by the same circle moved up.
fn crescent(c: Pos2, r: f32, depth: f32, color: Color32) -> Shape {
    let half = (r * r - depth * depth / 4.0).max(0.0).sqrt();
    let y = |x: f32| (r * r - x * x).max(0.0).sqrt();
    let mut m = Mesh::default();
    let n = 48u32;
    for i in 0..=n {
        let x = half * -(std::f32::consts::PI * i as f32 / n as f32).cos();
        m.colored_vertex(c + vec2(x, y(x) - depth), color);
        m.colored_vertex(c + vec2(x, y(x)), color);
        if i > 0 {
            let b = i * 2;
            m.add_triangle(b - 2, b - 1, b);
            m.add_triangle(b - 1, b, b + 1);
        }
    }
    Shape::mesh(m)
}

/// Level bars across the console: live input while recording, a slow ripple while working.
pub fn waveform(ui: &mut Ui, phase: Phase, levels: &[f32]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let n = wave_bars(rect.width());
    let t = ui.input(|i| i.time) as f32;
    let color = match phase {
        Phase::Rec => theme::accent(),
        Phase::Busy => theme::wave_busy(),
        Phase::Idle => theme::wave_idle(),
    };
    for i in 0..n {
        let v = match phase {
            Phase::Idle => 0.0,
            Phase::Busy => 0.08 + 0.1 * (t * 3.3 - i as f32 * 0.3).sin().abs(),
            Phase::Rec => (levels.len() + i).checked_sub(n).map_or(0.0, |j| levels[j]),
        };
        let h = (v * rect.height()).max(3.0);
        capsule(ui.painter(), rect.left() + 2.0 + i as f32 * WAVE_STEP, rect.center().y, h / 2.0, 3.0, color);
    }
}

/// Distance between the console's level bars.
const WAVE_STEP: f32 = 6.0;

pub fn wave_bars(width: f32) -> usize {
    ((width / WAVE_STEP) as usize).max(16)
}

pub fn usage_row(ui: &mut Ui, label: &str, used: f64, limit: f64, note: &str) {
    let pct = (used / limit).clamp(0.0, 1.0) as f32;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let p = ui.painter();
    let f = font(13.0, W::Regular);
    p.text(rect.left_center(), Align2::LEFT_CENTER, label, f.clone(), theme::mute());
    let tr = p.text(rect.right_center(), Align2::RIGHT_CENTER, note, f, theme::ink());
    let left = rect.left() + 104.0;
    let right = tr.left().min(rect.right() - 210.0) - 12.0;
    if right - left > 24.0 {
        let bar = Rect::from_min_max(pos2(left, rect.center().y - 5.0), pos2(right, rect.center().y + 5.0));
        p.rect_filled(bar, 5.0, theme::line());
        let k = ui.ctx().animate_value_with_time(resp.id, pct, 0.4);
        if k > 0.0 {
            let fill = Rect::from_min_size(bar.min, vec2((bar.width() * k).max(10.0), bar.height()));
            p.rect_filled(fill, 5.0, if pct >= 0.8 { theme::red() } else { theme::accent() });
        }
    }
}

/// Equal-width cells that wrap to new rows. `add` gets the item index.
pub fn grid(ui: &mut Ui, count: usize, min_w: f32, gap: f32, mut add: impl FnMut(&mut Ui, usize, f32)) {
    let avail = ui.available_width();
    let cols = (((avail + gap) / (min_w + gap)) as usize).clamp(1, count.max(1));
    let w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for row in 0..count.div_ceil(cols) {
            ui.horizontal_top(|ui| {
                for i in (row * cols)..((row + 1) * cols).min(count) {
                    add(ui, i, w);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};

    /// Draws the light/dark button in a windowless egui context and clicks it.
    #[test]
    fn theme_button_clicks_and_colours_switch() {
        let ctx = Context::default();
        theme::install_fonts(&ctx, false);
        theme::set_light(&ctx, false);
        let mut rect = Rect::NOTHING;
        let mut clicks = 0;
        let mut frame = |events: Vec<Event>| {
            let input = RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let r = theme_button(ui, false);
                rect = r.rect;
                clicks += usize::from(r.clicked());
            });
            out.textures_delta.clear(); // nothing to upload them to
            rect.center()
        };
        frame(vec![]);
        let pos = frame(vec![]);
        let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(vec![Event::PointerMoved(pos)]);
        frame(vec![press(true)]);
        frame(vec![press(false)]);
        assert_eq!(clicks, 1);

        assert_eq!(theme::bg(), theme::DARK.bg);
        theme::set_light(&ctx, true);
        assert_eq!(theme::bg(), theme::LIGHT.bg);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        theme::set_light(&ctx, false);
        assert_eq!(theme::bg(), theme::DARK.bg);
    }
}
