//! The seven pages of the main window.

use super::theme::{self, W, font};
use super::widgets::*;
use super::{View, AudisApp};
use crate::engine::{Phase, Shared, unix_ms};
use crate::hook::{self, HookStatus};
use crate::store::{DictEntry, HistEntry, PILL_SPOTS, Snippet, Usage};
use crate::{keys, platform, text as txt};
use chrono::{Datelike, Local, TimeZone};
use eframe::egui::{
    self, Color32, ComboBox, CursorIcon, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use eframe::egui::epaint::RectShape;
use std::time::{Duration, Instant};

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

const FEATURES: [(&str, &str, &str); 13] = [
    ("Hold to talk", "Hold your talk key, speak, let go. The text pastes wherever your cursor is blinking, in any app.", "Set your key in Settings. Click the box, press a key."),
    ("Hands-free", "For long dictation: double-tap the talk key to lock recording on. Tap it once more to stop.", "Tap, tap, talk as long as you want, tap."),
    ("Auto clean-up", "Removes ums and false starts, adds punctuation and capital letters.", "“um so like send it tomorrow” becomes “Send it tomorrow.”"),
    ("Backtrack", "Change your mind mid-sentence. Audis keeps only the correction.", "“Coffee at 2, actually 3” becomes “Coffee at 3.”"),
    ("Smart lists", "Say numbers or “first, second” and Audis writes a numbered list.", "“one eggs two milk three bread” becomes a 3-line list."),
    ("Voice commands", "Say “new line” or “new paragraph” for breaks. End with “press enter” to hit Enter after pasting.", "“Sounds good new line thanks press enter”"),
    ("Command Mode", "Select text in any app, hold your key and say “Hey Audis” plus an instruction. Audis rewrites the selection. With nothing selected, it writes new text.", "“Hey Audis, make this more formal”"),
    ("Styles", "Pick how Audis writes: Clean, Email, Chat, AI prompt, Notes, or your own Custom style.", "Open the Style tab and click one."),
    ("Dictionary", "Teach Audis names, brands and jargon so they are always spelled right.", "“n eight n” becomes “n8n”"),
    ("Snippets", "Say a short phrase and Audis pastes the full text, like a link or an intro.", "“my booking link” pastes your whole link."),
    ("Any language", "Choose a language or set Auto-detect, and Audis follows what you speak.", "Settings, Language."),
    ("Pick your mic", "Choose which microphone Audis listens to, like a headset or a desk mic.", "Settings, Microphone."),
    ("Usage bar", "See how much of your free Groq audio limit you used this hour and today, and when it frees up.", "On the Home screen."),
];

const LANGS: [(&str, &str); 9] = [
    ("en", "English"), ("es", "Spanish"), ("fr", "French"), ("de", "German"), ("pt", "Portuguese"),
    ("ko", "Korean"), ("ja", "Japanese"), ("zh", "Chinese"), ("auto", "Auto-detect"),
];

const ENGINES: [(&str, &str); 2] = [
    ("groq", "Cloud Whisper via Groq (fast, needs free API key)"),
    ("local", "Local Whisper (private, runs on your computer)"),
];

struct Stats {
    week_words: u32,
    all_words: u32,
    today: u32,
    today_words: u32,
    today_mins: f64,
    wpm: u32,
    saved_mins: f64,
    count: usize,
}

fn stats(hist: &[HistEntry]) -> Stats {
    let now = Local::now();
    let midnight = |d: chrono::NaiveDate| {
        d.and_hms_opt(0, 0, 0)
            .and_then(|t| Local.from_local_datetime(&t).earliest())
            .map_or(0, |t| t.timestamp_millis())
    };
    let day = midnight(now.date_naive());
    let monday = now.date_naive() - chrono::Days::new(u64::from(now.weekday().num_days_from_monday()));
    let week = midnight(monday);
    let mut s = Stats { week_words: 0, all_words: 0, today: 0, today_words: 0, today_mins: 0.0, wpm: 0, saved_mins: 0.0, count: hist.len() };
    let (mut raw, mut secs) = (0u32, 0f64);
    for h in hist {
        raw += h.rw;
        secs += h.secs;
        s.all_words += h.words;
        s.saved_mins += f64::from(h.words) / 40.0 - h.secs / 60.0;
        if h.t >= week {
            s.week_words += h.words;
        }
        if h.t >= day {
            s.today += 1;
            s.today_words += h.words;
            s.today_mins += h.secs / 60.0;
        }
    }
    if secs > 3.0 {
        s.wpm = (f64::from(raw) / (secs / 60.0)).round() as u32;
    }
    s.saved_mins = s.saved_mins.max(0.0);
    s
}

fn thousands(n: u32) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn usage_line(usage: &[Usage], window: i64, limit: f64) -> (f64, String) {
    let now = unix_ms();
    let recent: Vec<&Usage> = usage.iter().filter(|u| u.t > now - window).collect();
    let used: f64 = recent.iter().map(|u| u.secs).sum();
    let f = |x: f64| if x >= 60.0 { format!("{:.1} min", x / 60.0) } else { format!("{x:.0} s") };
    let mut line = format!("{} / {}", f(used), f(limit));
    if let Some(oldest) = recent.iter().map(|u| u.t).min() {
        let m = ((oldest + window - now) as f64 / 60_000.0).ceil().max(0.0) as i64;
        let d = if m >= 60 { format!("{}h {}m", m / 60, m % 60) } else { format!("{m}m") };
        line.push_str(&format!(" · frees up in {d}"));
    }
    (used, line)
}

fn usage_bars(ui: &mut Ui, usage: &[Usage]) {
    for (label, window, limit) in [("Last hour", HOUR_MS, 7200.0), ("Last 24 hours", DAY_MS, 28800.0)] {
        let (used, note) = usage_line(usage, window, limit);
        usage_row(ui, label, used, limit, &note);
    }
}

fn when(t: i64) -> String {
    Local
        .timestamp_millis_opt(t)
        .earliest()
        .map_or(String::new(), |d| d.format("%b %-d · %-I:%M %p").to_string())
}

fn combo(ui: &mut Ui, id: &str, value: &mut String, options: &[(String, String)]) -> bool {
    let shown = options.iter().find(|(v, _)| v == value).map_or(value.as_str(), |(_, n)| n.as_str()).to_string();
    let mut changed = false;
    let width = ui.available_width();
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 40.0;
        ComboBox::from_id_salt(id).width(width).truncate().selected_text(shown).show_ui(ui, |ui| {
            for (v, n) in options {
                changed |= ui.selectable_value(value, v.clone(), n).changed();
            }
        });
    });
    changed
}

fn own(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect()
}

fn two_up(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    if ui.available_width() < 600.0 {
        left(ui);
        right(ui);
    } else {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns_const(|[l, r]| {
                l.spacing_mut().item_spacing.x = 8.0;
                r.spacing_mut().item_spacing.x = 8.0;
                left(l);
                right(r);
            });
        });
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(22.0);
    ui.separator();
    ui.add_space(10.0);
    ui.label(text(title, 22.0, W::Title, theme::ink()));
}

/// Two text cells and a trailing button, stacked when the window is narrow.
fn row3(ui: &mut Ui, button_w: f32, a: impl FnOnce(&mut Ui), b: impl FnOnce(&mut Ui), c: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    if w < 560.0 {
        a(ui);
        b(ui);
        c(ui);
        return;
    }
    let free = w - button_w - 16.0;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(free / 2.4);
            a(ui);
        });
        ui.vertical(|ui| {
            ui.set_width(free * 1.4 / 2.4);
            b(ui);
        });
        c(ui);
    });
}

impl AudisApp {
    pub(super) fn home(&mut self, ui: &mut Ui, sh: &mut Shared) {
        self.console(ui, sh);
        ui.add_space(14.0);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            usage_bars(ui, &sh.store.usage);
            mute(ui, "Groq free-tier audio limit (7,200 s/hour, 28,800 s/day). Your plan may differ.", 12.0);
        });
        ui.add_space(18.0);

        let s = stats(&sh.store.hist);
        let saved = if s.saved_mins >= 60.0 { format!("{:.1}h", s.saved_mins / 60.0) } else { format!("{:.0}m", s.saved_mins) };
        let cells = [
            (thousands(s.week_words), "words this week"),
            (s.wpm.to_string(), "avg words / min"),
            (saved, "saved vs typing"),
            (s.count.to_string(), "dictations"),
        ];
        let top = ui.cursor().top();
        let (l, r) = (ui.max_rect().left(), ui.max_rect().right());
        ui.painter().hline(l..=r, top, Stroke::new(1.0, theme::accent()));
        ui.add_space(12.0);
        let min = if ui.available_width() < 560.0 { 140.0 } else { ui.available_width() / 4.0 - 12.0 };
        grid(ui, 4, min, 12.0, |ui, i, w| {
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(text(&cells[i].0, 34.0, W::Title, theme::ink()));
                ui.label(text(cells[i].1, 13.0, W::Regular, theme::mute()));
            });
        });
        ui.add_space(8.0);
        let y = ui.cursor().top();
        ui.painter().hline(l..=r, y, Stroke::new(1.0, theme::line()));
        ui.add_space(24.0);

        ui.label(text("Latest", 24.0, W::Title, theme::ink()));
        if sh.store.hist.is_empty() {
            empty(ui, "Nothing yet. Your first dictation shows up here.");
        } else {
            self.entries(ui, sh, |i, _| i < 4);
        }
    }

    fn console(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let bg = ui.painter().add(egui::Shape::Noop);
        let wide = ui.available_width() >= 600.0;
        let phase = sh.phase;
        let inner = Frame::NONE.inner_margin(Margin::same(26)).show(ui, |ui| {
            let d = (ui.available_width() * 0.2).clamp(120.0, 160.0);
            if wide {
                ui.horizontal_top(|ui| {
                    let slot = vec2(d + 24.0, self.console_h.max(d + 24.0));
                    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
                    ui.allocate_ui_with_layout(slot, layout, |ui| self.talk(ui, d, phase));
                    ui.add_space(16.0);
                    let h = ui.vertical(|ui| self.console_text(ui, sh)).response.rect.height();
                    if (h - self.console_h).abs() > 0.5 {
                        self.console_h = h;
                        ui.ctx().request_repaint();
                    }
                });
            } else {
                ui.vertical_centered(|ui| self.talk(ui, d, phase));
                self.console_text(ui, sh);
            }
        });
        let rect = inner.response.rect;
        let rect = Rect::from_min_max(rect.min, pos2(ui.max_rect().right(), rect.max.y));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().set(bg, RectShape::filled(rect, 20, Color32::WHITE).with_texture(self.gradient.id(), uv));
        ui.painter().rect_stroke(rect, 20, Stroke::new(1.0, theme::console_border()), StrokeKind::Inside);
    }

    fn talk(&mut self, ui: &mut Ui, d: f32, phase: Phase) {
        if talk_button(ui, d, phase).clicked() {
            if phase == Phase::Idle && !crate::engine::engine_ok(&self.cfg_snapshot) {
                self.view = View::Settings;
            }
            self.eng.toggle();
        }
    }

    fn console_text(&mut self, ui: &mut Ui, sh: &mut Shared) {
        ui.spacing_mut().item_spacing.y = 12.0;
        let mut state = sh.status.clone();
        if let Some(t) = sh.rec_started {
            let s = t.elapsed().as_secs();
            if s >= 3 {
                state = format!("Listening… {}:{:02}", s / 60, s % 60);
            }
        }
        ui.label(text(state, 36.0, W::Title, theme::ink()));
        let levels = if sh.phase == Phase::Rec { self.levels.recent(wave_bars(ui.available_width())) } else { Vec::new() };
        waveform(ui, sh.phase, &levels);
        // Long dictations must not push the page around; History has the full text.
        let mut live: String = sh.live.chars().take(280).collect();
        if live.len() < sh.live.len() {
            live.push('…');
        }
        ui.scope(|ui| {
            ui.set_min_height(48.0);
            ui.add(egui::Label::new(text(live, 18.0, W::Read, theme::live())).wrap());
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for m in &txt::MODES {
                if chip(ui, m.name, sh.store.cfg.mode == m.id).clicked() {
                    sh.store.cfg.mode = m.id.into();
                    self.eng.save();
                }
            }
        });
    }

    fn entries(&mut self, ui: &mut Ui, sh: &mut Shared, keep: impl Fn(usize, &HistEntry) -> bool) {
        let mut delete = None;
        for (_, h) in sh.store.hist.iter().enumerate().filter(|(i, h)| keep(*i, h)) {
            ui.push_id(h.t, |ui| {
                ui.add_space(6.0);
                ui.horizontal_top(|ui| {
                    let text_w = (ui.available_width() - 80.0).max(120.0);
                    ui.vertical(|ui| {
                        ui.set_width(text_w);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.add(egui::Label::new(text(&h.out, 17.0, W::Read, theme::ink())).wrap());
                        let meta = format!("{} · {} · {} words · {:.1}s", when(h.t), txt::mode_name(&h.mode), h.words, h.secs);
                        mute(ui, meta, 13.0);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, Glyph::Delete, "Delete").clicked() {
                            delete = Some(h.t);
                        }
                        let copied = self.copied.is_some_and(|(t, at)| t == h.t && at.elapsed() < Duration::from_millis(1400));
                        let (glyph, label) = if copied { (Glyph::Copied, "Copied") } else { (Glyph::Copy, "Copy") };
                        if icon_button(ui, glyph, label).clicked() {
                            ui.ctx().copy_text(h.out.clone());
                            self.copied = Some((h.t, Instant::now()));
                            ui.ctx().request_repaint_after(Duration::from_millis(1450));
                        }
                    });
                });
                ui.add_space(6.0);
                ui.separator();
            });
        }
        if let Some(t) = delete {
            sh.store.hist.retain(|h| h.t != t);
            self.eng.save();
        }
    }

    pub(super) fn features(&mut self, ui: &mut Ui) {
        page_head(ui, "Features", "Everything Audis can do, and how to use it. Hold your talk key to try any of these.");
        let gap = 12.0;
        let avail = ui.available_width();
        let cols = (((avail + gap) / (280.0 + gap)) as usize).max(1);
        let cell = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
        let inner = cell - 36.0;
        // Measure first so every card in a row gets the same height.
        let height = |ui: &Ui, i: usize| {
            let (_, body, tip) = FEATURES[i];
            let h = |s: &str, size: f32, w: f32| ui.painter().layout(s.into(), font(size, W::Regular), theme::ink(), w).size().y;
            16.0 + 24.0 + 8.0 + h(body, 15.0, inner) + 10.0 + h(tip, 14.0, inner - 13.0) + 18.0
        };
        let heights: Vec<f32> = (0..FEATURES.len()).map(|i| height(ui, i)).collect();
        grid(ui, FEATURES.len(), 280.0, gap, |ui, i, w| {
            let row = i / cols * cols;
            let h = heights[row..(row + cols).min(heights.len())].iter().copied().fold(0.0, f32::max);
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            p.rect(rect, 16, theme::card(), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
            let (title, body, tip) = FEATURES[i];
            let at = rect.min + vec2(18.0, 16.0);
            let title = p.layout_no_wrap(title.into(), font(20.0, W::Title), theme::ink());
            p.galley(at, title, theme::ink());
            let g = p.layout(body.into(), font(15.0, W::Regular), theme::mute(), inner);
            let y = at.y + 32.0 + g.size().y + 10.0;
            p.galley(at + vec2(0.0, 32.0), g, theme::mute());
            let g = p.layout(tip.into(), font(14.0, W::Regular), theme::ink(), inner - 13.0);
            let bar = Rect::from_min_size(pos2(at.x, y), vec2(3.0, g.size().y));
            p.rect_filled(bar, 1.5, theme::accent());
            p.galley(pos2(at.x + 13.0, y), g, theme::ink());
        });
    }

    pub(super) fn history(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_head(ui, "History", "");
        let w = ui.available_width().min(360.0);
        ui.allocate_ui(vec2(w, 40.0), |ui| input(ui, &mut self.query, "Search what you said"));
        let q = self.query.to_lowercase();
        let hit = move |_: usize, h: &HistEntry| q.is_empty() || h.out.to_lowercase().contains(&q) || h.raw.to_lowercase().contains(&q);
        ui.add_space(6.0);
        if sh.store.hist.iter().any(|h| hit(0, h)) {
            self.entries(ui, sh, hit);
        } else {
            empty(ui, if self.query.is_empty() { "No history yet." } else { "No matches." });
        }
    }

    pub(super) fn style(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_head(ui, "Style", "How Audis rewrites what you say before it pastes.");
        let mut pick = None;
        grid(ui, txt::MODES.len(), 220.0, 12.0, |ui, i, w| {
            let m = &txt::MODES[i];
            let on = sh.store.cfg.mode == m.id;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 112.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, m.name));
            let (fill, stroke) = if on {
                (theme::nav_on(), Stroke::new(2.0, theme::accent()))
            } else if resp.hovered() || resp.has_focus() {
                (theme::hover(), Stroke::new(1.0, theme::chip_border()))
            } else {
                (theme::card(), Stroke::new(1.0, theme::line()))
            };
            let p = ui.painter();
            p.rect(rect, 14, fill, stroke, StrokeKind::Inside);
            let at = rect.min + vec2(16.0, 14.0);
            let g = p.layout_no_wrap(m.name.into(), font(20.0, W::Title), theme::ink());
            p.galley(at, g, theme::ink());
            let g = p.layout(m.desc.into(), font(14.0, W::Regular), theme::mute(), w - 32.0);
            p.galley(at + vec2(0.0, 32.0), g, theme::mute());
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                pick = Some(m.id);
            }
        });
        if let Some(id) = pick {
            sh.store.cfg.mode = id.into();
            self.eng.save();
        }
        let mut changed = false;
        let cfg = &mut sh.store.cfg;
        ui.add_space(10.0);
        field(ui, "Custom style instructions", "Used when the Custom style is picked.", |ui| {
            changed |= area(ui, &mut cfg.custom, "", 4).changed();
        });
        let help = format!(
            "Start with “Hey {}, …” to give a command instead of dictating. Select text first and Audis rewrites it in place.",
            cfg.wake
        );
        field(ui, "Wake phrase name", &help, |ui| changed |= input(ui, &mut cfg.wake, "Audis").changed());
        if changed {
            self.eng.save();
        }
    }

    pub(super) fn dictionary(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_head(ui, "Dictionary", "Names and terms Audis should always spell your way.");
        let ready = !self.d_from.trim().is_empty() && !self.d_to.trim().is_empty();
        let mut add = false;
        Frame::NONE.fill(theme::plane()).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
            let (from, to) = (&mut self.d_from, &mut self.d_to);
            let (mut enter_a, mut enter_b, mut click) = (false, false, false);
            row3(
                ui,
                104.0,
                |ui| enter_a = submitted(&input(ui, from, "Heard as (e.g. claude code)")),
                |ui| enter_b = submitted(&input(ui, to, "Write as (e.g. Claude Code)")),
                |ui| click = accent_button(ui, "Add word", ready).clicked(),
            );
            add = ready && (enter_a || enter_b || click);
        });
        if add {
            let from = std::mem::take(&mut self.d_from).trim().to_string();
            let to = std::mem::take(&mut self.d_to).trim().to_string();
            sh.store.dict.insert(0, DictEntry { from, to });
            self.eng.save();
        }
        ui.add_space(6.0);
        if sh.store.dict.is_empty() {
            empty(ui, "No words yet.");
        }
        let (mut remove, mut changed) = (None, false);
        for (i, d) in sh.store.dict.iter_mut().enumerate() {
            ui.push_id(("dict", i), |ui| {
                let (from, to) = (&mut d.from, &mut d.to);
                let (mut a, mut b) = (false, false);
                row3(
                    ui,
                    92.0,
                    |ui| a = input(ui, from, "").changed(),
                    |ui| b = input(ui, to, "").changed(),
                    |ui| {
                        if button(ui, "Remove").clicked() {
                            remove = Some(i);
                        }
                    },
                );
                changed |= a || b;
            });
        }
        if let Some(i) = remove {
            sh.store.dict.remove(i);
        }
        if changed || remove.is_some() {
            self.eng.save();
        }
    }

    pub(super) fn snippets(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_head(ui, "Snippets", "Say the trigger, get the full text.");
        let ready = !self.s_trig.trim().is_empty() && !self.s_text.trim().is_empty();
        let mut add = false;
        Frame::NONE.fill(theme::plane()).corner_radius(12).inner_margin(Margin::same(14)).show(ui, |ui| {
            let (trig, body) = (&mut self.s_trig, &mut self.s_text);
            row3(
                ui,
                124.0,
                |ui| {
                    input(ui, trig, "Trigger (e.g. my calendar link)");
                },
                |ui| {
                    area(ui, body, "Expands to…", 1);
                },
                |ui| add = accent_button(ui, "Add snippet", ready).clicked(),
            );
        });
        if add {
            let trigger = std::mem::take(&mut self.s_trig).trim().to_string();
            sh.store.snips.insert(0, Snippet { trigger, text: std::mem::take(&mut self.s_text) });
            self.eng.save();
        }
        ui.add_space(6.0);
        if sh.store.snips.is_empty() {
            empty(ui, "No snippets yet.");
        }
        let (mut remove, mut changed) = (None, false);
        for (i, s) in sh.store.snips.iter_mut().enumerate() {
            ui.push_id(("snip", i), |ui| {
                let (trig, body) = (&mut s.trigger, &mut s.text);
                let (mut a, mut b) = (false, false);
                row3(
                    ui,
                    92.0,
                    |ui| a = input(ui, trig, "").changed(),
                    |ui| b = area(ui, body, "", 1).changed(),
                    |ui| {
                        if button(ui, "Remove").clicked() {
                            remove = Some(i);
                        }
                    },
                );
                changed |= a || b;
            });
        }
        if let Some(i) = remove {
            sh.store.snips.remove(i);
        }
        if changed || remove.is_some() {
            self.eng.save();
        }
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, sh: &mut Shared) {
        page_head(ui, "Settings", "");
        let mut changed = false;
        let mut mic_changed = false;
        let mut capture_clicked = false;
        let capture = sh.capture.clone();
        let mics = sh.mics.clone();
        let cfg = &mut sh.store.cfg;

        ui.label(text("Speech engine", 22.0, W::Title, theme::ink()));
        {
            let (engine, key) = (&mut cfg.engine, &mut cfg.groq_key);
            let (mut a, mut b) = (false, false);
            two_up(
                ui,
                |ui| field(ui, "Engine", "Where your speech is turned into text.", |ui| a = combo(ui, "engine", engine, &own(&ENGINES))),
                |ui| {
                    field(ui, "Groq API key", "Free at console.groq.com. Stored only in your Audis folder.", |ui| {
                        let r = password(ui, key, "gsk_…");
                        if r.changed() {
                            *key = key.trim().to_string();
                            b = true;
                        }
                        ui.hyperlink_to(text("Get a free key", 14.0, W::Regular, theme::accent()), "https://console.groq.com/keys");
                    });
                },
            );
            changed |= a || b;
        }
        field(
            ui,
            "Local command",
            "Used by Local Whisper. Any command that prints the transcript. {file} is replaced by the recording (16 kHz WAV).",
            |ui| changed |= input(ui, &mut cfg.local_cmd, "").changed(),
        );
        {
            let (lang, wake) = (&mut cfg.lang, &mut cfg.ai_clean);
            let (mut a, mut b) = (false, false);
            two_up(
                ui,
                |ui| field(ui, "Language", "", |ui| a = combo(ui, "lang", lang, &own(&LANGS))),
                |ui| {
                    ui.add_space(38.0);
                    b = switch(ui, wake, "AI clean-up (needs the Groq engine)").changed();
                },
            );
            changed |= a || b;
        }

        section(ui, "Behaviour");
        {
            let label = match &capture {
                Some(c) if c.is_empty() => "Press your key now… (Esc to cancel)".to_string(),
                Some(c) => keys::combo_name(c),
                None => keys::combo_name(&cfg.hold_keys),
            };
            let recording = capture.is_some();
            let mic = &mut cfg.mic;
            let mut options = vec![(String::new(), "System default".to_string())];
            options.extend(mics.iter().map(|m| (m.clone(), m.clone())));
            if !mic.is_empty() && !mics.contains(mic) {
                options.push((mic.clone(), format!("{mic} (not connected)")));
            }
            let eng = &self.eng;
            two_up(
                ui,
                |ui| {
                    field(
                        ui,
                        "Talk key",
                        "Click the box, press the key you want (or a combo like Ctrl + Alt) and let go. A normal key like [ or F9 won't type while Audis is running.",
                        |ui| {
                            let b = egui::Button::new(text(label, 16.0, W::Medium, if recording { theme::accent() } else { theme::ink() }))
                                .min_size(vec2(ui.available_width(), 40.0))
                                .stroke(Stroke::new(1.0, if recording { theme::accent() } else { theme::line() }));
                            capture_clicked = ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked();
                        },
                    );
                },
                |ui| {
                    field(ui, "Microphone", "Which mic Audis listens to when you hold the key.", |ui| {
                        mic_changed = combo(ui, "mic", mic, &options);
                        if small_button(ui, "Refresh microphones").clicked() {
                            let eng = eng.clone();
                            std::thread::spawn(move || eng.refresh_mics());
                        }
                    });
                },
            );
        }
        changed |= switch(ui, &mut cfg.hands, "Hands-free: double-tap the talk key to lock recording on, tap once to stop").changed();
        changed |= switch(ui, &mut cfg.auto_paste, "Paste into the active app").changed();
        let mut light = cfg.light();
        if switch(ui, &mut light, "Light mode").changed() {
            cfg.flip_theme();
            changed = true;
        }
        changed |= switch(ui, &mut cfg.notify, "Show a note when text is pasted").changed();
        field(ui, "Recording pill", "Where the small sound-wave pill shows while you talk.", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (id, name) in PILL_SPOTS {
                    if chip(ui, name, cfg.pill == id).clicked() {
                        cfg.pill = id.into();
                        changed = true;
                        // Show it there for a moment.
                        sh.flash = Some((name.into(), Instant::now()));
                        ui.ctx().request_repaint();
                    }
                }
            });
        });

        section(ui, "Usage");
        usage_bars(ui, &sh.store.usage);
        let s = stats(&sh.store.hist);
        let mins = if s.today_mins < 10.0 { format!("{:.1} min", s.today_mins) } else { format!("{:.0} min", s.today_mins) };
        let tiles = [
            (thousands(s.today), "dictations today"),
            (thousands(s.today_words), "words today"),
            (mins, "talked today"),
            (thousands(s.week_words), "words this week"),
            (thousands(s.all_words), "words all time"),
        ];
        ui.add_space(4.0);
        grid(ui, tiles.len(), 130.0, 10.0, |ui, i, w| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, 66.0), Sense::hover());
            let p = ui.painter();
            p.rect(rect, 12, theme::card(), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
            p.text(rect.min + vec2(12.0, 9.0), egui::Align2::LEFT_TOP, &tiles[i].0, font(24.0, W::Title), theme::ink());
            p.text(rect.min + vec2(12.0, 39.0), egui::Align2::LEFT_TOP, tiles[i].1, font(13.0, W::Regular), theme::mute());
        });
        mute(
            ui,
            "Counts audio sent to Groq (free tier: 7,200 s/hour, 28,800 s/day; your plan may differ). The limit is a rolling window, so room frees up as your oldest dictations age out.",
            12.0,
        );

        section(ui, "System");
        let (status, good) = match &sh.hook {
            HookStatus::Ready => ("Talk key: listening".to_string(), true),
            HookStatus::Starting => ("Talk key: starting…".to_string(), false),
            HookStatus::NeedsPermission => ("Talk key: needs Accessibility access".to_string(), false),
            HookStatus::Failed(e) => (format!("Talk key: {e}"), false),
        };
        ui.label(text(status, 14.0, W::Regular, if good { theme::ink() } else { theme::red() }));
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Open Audis folder").clicked() {
                if let Err(e) = platform::open_path(&sh.dir) {
                    sh.toast = Some((format!("Could not open the folder: {e}"), Instant::now()));
                }
            }
            if button(ui, "Test paste in 3s").clicked() {
                self.after.push(super::After::TestPaste);
            }
            if cfg!(target_os = "macos") && button(ui, "Accessibility settings").clicked() {
                hook::request_accessibility();
                platform::open_accessibility_settings();
            }
        });
        mute(ui, format!("Audis {} · Data folder: {}", env!("CARGO_PKG_VERSION"), sh.dir.display()), 14.0);

        section(ui, "Diagnostics");
        let log = sh.log.iter().cloned().collect::<Vec<_>>().join("\n");
        ui.add(egui::Label::new(egui::RichText::new(log).monospace().size(12.0).color(theme::mute())).wrap());

        if changed || mic_changed {
            self.eng.save();
        }
        if mic_changed {
            self.after.push(super::After::MicChanged);
        }
        if capture_clicked {
            if capture.is_some() {
                self.eng.cancel_capture();
            } else {
                self.eng.start_capture();
            }
        }
    }
}

fn submitted(r: &egui::Response) -> bool {
    r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(1234567), "1,234,567");
        let now = unix_ms();
        let u = [Usage { t: now - 2 * HOUR_MS, secs: 100.0 }, Usage { t: now - HOUR_MS / 2, secs: 90.0 }];
        let (used, line) = usage_line(&u, HOUR_MS, 7200.0);
        assert_eq!(used, 90.0);
        assert_eq!(line, "1.5 min / 120.0 min · frees up in 30m");
        assert_eq!(usage_line(&u, DAY_MS, 28800.0).0, 190.0);
    }

    #[test]
    fn stats_totals() {
        let h = |t, words, secs| HistEntry { t, words, rw: words, secs, ..Default::default() };
        let s = stats(&[h(unix_ms(), 120, 60.0), h(0, 80, 60.0)]);
        assert_eq!((s.all_words, s.today_words, s.today, s.count), (200, 120, 1, 2));
        assert_eq!(s.wpm, 100);
        assert!((s.saved_mins - 3.0).abs() < 1e-9);
    }
}
