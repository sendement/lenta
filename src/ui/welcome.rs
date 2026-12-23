//! The introduction at the first start (what was found, the buttons, how
//! the ribbon should look, what else there is), and Home without games.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::widgets::{self, Btn, Icon};
use crate::app::{App, Page};
use crate::config::{Config, Orientation, Shape};
use crate::game::Source;
use crate::i18n::tr;
use crate::input::Action;

const STEPS: usize = 4;

/// What a look changes: the ribbon's way, the cards, their tilt.
type Look = (Orientation, Shape, f32);

const LOOKS: [(&str, Look); 4] = [
    ("wl_l_deep", (Orientation::Horizontal, Shape::Portrait, 30.0)),
    ("wl_l_flat", (Orientation::Horizontal, Shape::Portrait, 0.0)),
    ("wl_l_wide", (Orientation::Horizontal, Shape::Landscape, 0.0)),
    ("wl_l_down", (Orientation::Vertical, Shape::Portrait, 0.0)),
];

pub struct Welcome {
    pub step: usize,
    /// The looks to choose from: the present one first, if it's none of
    /// Lenta's own (so that it isn't lost).
    looks: Vec<(&'static str, Look)>,
    pub look: usize,
}

fn look_of(c: &Config) -> Look {
    (c.orientation, c.shape, c.tilt)
}

/// The looks offered to who has `now`, and which of them it is.
fn looks_for(now: Look) -> (Vec<(&'static str, Look)>, usize) {
    let mut v = LOOKS.to_vec();
    let at = v.iter().position(|l| l.1 == now).unwrap_or_else(|| {
        v.insert(0, ("wl_l_now", now));
        0
    });
    (v, at)
}

impl App {
    pub fn welcome_open(&mut self) {
        let (looks, look) = looks_for(look_of(&self.cfg));
        self.welcome = Some(Welcome { step: 0, looks, look });
    }

    fn welcome_done(&mut self) {
        self.welcome = None;
        // Kept: the next start isn't the first one.
        self.cfg.save();
    }

    fn welcome_step(&mut self, d: i32) {
        let Some(w) = &mut self.welcome else { return };
        let to = w.step as i32 + d;
        if to >= STEPS as i32 {
            self.welcome_done();
        } else {
            w.step = to.max(0) as usize;
        }
    }

    fn welcome_look(&mut self, i: usize) {
        let Some(w) = &mut self.welcome else { return };
        w.look = i.min(w.looks.len() - 1);
        (self.cfg.orientation, self.cfg.shape, self.cfg.tilt) = w.looks[w.look].1;
    }

    pub fn welcome_input(&mut self, a: Action) {
        let Some(w) = &self.welcome else { return };
        let look = (w.step == 2).then_some(w.look);
        match (a, look) {
            (Action::Accept, _) => self.welcome_step(1),
            (Action::Back, _) => self.welcome_step(-1),
            (Action::Menu, _) => self.welcome_done(),
            (Action::Left, Some(i)) => self.welcome_look(i.saturating_sub(1)),
            (Action::Right, Some(i)) => self.welcome_look(i + 1),
            _ => {}
        }
    }

    pub fn welcome_hints(&self) -> Vec<(Btn, &'static str)> {
        let step = self.welcome.as_ref().map_or(0, |w| w.step);
        let last = step + 1 == STEPS;
        let mut v = vec![(Btn::A, tr(if last { "wl_start" } else { "wl_next" }))];
        if step == 2 {
            v.push((Btn::Dpad, tr("choose")));
        }
        if step > 0 {
            v.push((Btn::B, tr("back")));
        }
        if !last {
            v.push((Btn::Menu, tr("wl_skip")));
        }
        v
    }

    pub fn draw_welcome(&mut self, ui: &mut Ui, full: Rect) {
        let Some(step) = self.welcome.as_ref().map(|w| w.step) else {
            return;
        };
        let p = ui.painter().clone();
        p.rect_filled(ui.ctx().content_rect(), 0.0, Color32::from_black_alpha(150));
        let c1 = self.accent.0;
        let area = Rect::from_center_size(
            full.center(),
            vec2(
                (full.width() - 80.0).min(1040.0),
                (full.height() - 40.0).min(720.0),
            ),
        );
        let (title, sub) = [
            ("wl_hello", "wl_hello_text"),
            ("wl_keys", "wl_keys_text"),
            ("wl_look", "wl_look_text"),
            ("wl_more", ""),
        ][step];
        let r = p.text(
            area.left_top(),
            Align2::LEFT_TOP,
            tr(title),
            FontId::proportional(40.0),
            Color32::WHITE,
        );
        let mut y = r.bottom() + 12.0;
        if !sub.is_empty() {
            let g = p.layout(
                tr(sub).to_string(),
                FontId::proportional(20.0),
                Color32::from_gray(205),
                area.width(),
            );
            let h = g.size().y;
            p.galley(pos2(area.left(), y), g, Color32::WHITE);
            y += h + 24.0;
        }
        let foot = area.bottom() - 52.0;
        let body = Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), foot - 20.0));
        match step {
            0 => self.welcome_found(ui, body),
            1 => self.welcome_keys(ui, body),
            2 => self.welcome_looks(ui, body),
            _ => self.welcome_more(ui, body),
        }
        // How far along, and the mouse's buttons.
        for i in 0..STEPS {
            let c = pos2(area.left() + 8.0 + i as f32 * 24.0, foot + 26.0);
            let on = i == step;
            p.circle_filled(
                c,
                if on { 7.0 } else { 5.0 },
                if on { c1 } else { Color32::from_white_alpha(70) },
            );
        }
        let next = if step + 1 == STEPS { "wl_start" } else { "wl_next" };
        let mut x = area.right();
        let mut go = 0;
        for (key, d) in [(next, 1), ("back", -1)] {
            if d < 0 && step == 0 {
                continue;
            }
            let r = button(ui, pos2(x, foot), tr(key), d > 0, c1, true);
            x = r.0.left() - 12.0;
            if r.1 {
                go = d;
            }
        }
        if go != 0 {
            self.welcome_step(go);
        }
    }

    /// What there is already, by launcher.
    fn welcome_found(&self, ui: &Ui, body: Rect) {
        let p = ui.painter();
        if self.games.is_empty() {
            let text = tr(if self.scanning { "scanning" } else { "wl_none" });
            let g = p.layout(
                text.to_string(),
                FontId::proportional(20.0),
                Color32::WHITE,
                body.width(),
            );
            p.galley(body.min + vec2(0.0, 16.0), g, Color32::WHITE);
            return;
        }
        let r = p.text(
            body.left_top() + vec2(0.0, 16.0),
            Align2::LEFT_TOP,
            format!("{}: {}", tr("wl_found"), self.games.len()),
            FontId::proportional(24.0),
            Color32::WHITE,
        );
        let mut x = body.left();
        for s in Source::ALL {
            let n = self.games.iter().filter(|g| g.source == s).count();
            if n > 0 {
                let c = widgets::chip(
                    p,
                    pos2(x, r.bottom() + 16.0),
                    &format!("{} · {n}", s.name()),
                    widgets::source_colors(s),
                    20.0,
                );
                x = c.right() + 12.0;
            }
        }
    }

    fn welcome_keys(&self, ui: &Ui, body: Rect) {
        let p = ui.painter();
        const KEYS: [(Btn, &str); 8] = [
            (Btn::Dpad, "wl_k_move"),
            (Btn::A, "wl_k_a"),
            (Btn::X, "wl_k_x"),
            (Btn::Y, "wl_k_y"),
            (Btn::LB, "wl_k_lb"),
            (Btn::LT, "wl_k_lt"),
            (Btn::View, "wl_k_view"),
            (Btn::B, "wl_k_b"),
        ];
        let row = (body.height() / KEYS.len() as f32).min(54.0);
        let h = (row * 0.62).min(32.0);
        for (i, (b, k)) in KEYS.iter().enumerate() {
            let y = body.top() + row * (i as f32 + 0.5);
            widgets::glyph(p, pos2(body.left(), y - h / 2.0), h, *b, self.glyphs);
            p.text(
                pos2(body.left() + 150.0, y),
                Align2::LEFT_CENTER,
                tr(k),
                FontId::proportional(20.0),
                Color32::from_gray(230),
            );
        }
    }

    fn welcome_looks(&mut self, ui: &mut Ui, body: Rect) {
        let Some(w) = &self.welcome else { return };
        let (looks, at) = (w.looks.clone(), w.look);
        let c1 = self.accent.0;
        let gap = 12.0;
        let n = looks.len() as f32;
        let bw = (body.width() - gap * (n - 1.0)) / n;
        let top = body.bottom() - 52.0;
        let show = Rect::from_min_max(body.min, pos2(body.right(), top - 16.0));
        self.draw_preview(ui, show);
        if self.games.is_empty() {
            ui.painter().text(
                show.center(),
                Align2::CENTER_CENTER,
                tr("wl_l_later"),
                FontId::proportional(18.0),
                Color32::from_gray(180),
            );
        }
        for (i, (k, _)) in looks.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(body.left() + (bw + gap) * i as f32, top),
                vec2(bw, 52.0),
            );
            let resp = ui.interact(r, ui.id().with(("wl_look", i)), Sense::click());
            let p = ui.painter();
            let a = if i == at { 34 } else { 14 };
            p.rect_filled(r, 16.0, Color32::from_white_alpha(a));
            if i == at {
                p.rect_stroke(r, 16.0, Stroke::new(2.5, c1), StrokeKind::Inside);
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                tr(k),
                FontId::proportional(18.0),
                Color32::WHITE,
            );
            if resp.clicked() {
                self.welcome_look(i);
            }
        }
    }

    fn welcome_more(&self, ui: &Ui, body: Rect) {
        let p = ui.painter();
        const MORE: [(Icon, &str, &str); 4] = [
            (Icon::Library, "wl_m_own", "wl_m_own_text"),
            (Icon::Clock, "wl_m_saves", "wl_m_saves_text"),
            (Icon::System, "wl_m_hub", "wl_m_hub_text"),
            (Icon::Settings, "wl_m_again", "wl_m_again_text"),
        ];
        let mut y = body.top() + 6.0;
        for (icon, k, text) in MORE {
            widgets::icon(p, pos2(body.left() + 20.0, y + 26.0), 32.0, icon, self.accent.0);
            let x = body.left() + 64.0;
            let r = p.text(
                pos2(x, y),
                Align2::LEFT_TOP,
                tr(k),
                FontId::proportional(22.0),
                Color32::WHITE,
            );
            let g = p.layout(
                tr(text).to_string(),
                FontId::proportional(18.0),
                Color32::from_gray(200),
                body.right() - x,
            );
            let h = g.size().y;
            p.galley(pos2(x, r.bottom() + 4.0), g, Color32::WHITE);
            y = r.bottom() + 4.0 + h + 26.0;
        }
    }

    // ------------------------------------------------- Home without games

    pub(super) fn empty_input(&mut self, a: Action) {
        if self.scanning {
            return;
        }
        match a {
            Action::Left => self.home.btn = self.home.btn.saturating_sub(1),
            Action::Right => self.home.btn = (self.home.btn + 1).min(2),
            Action::Accept => self.empty_act(self.home.btn),
            _ => {}
        }
    }

    fn empty_act(&mut self, i: usize) {
        match i {
            0 => self.add_program(),
            1 => self.rescan(),
            _ => {
                self.go(Page::Settings);
                self.settings_tab(super::settings::GAMES as i32);
            }
        }
    }

    pub(super) fn draw_empty(&mut self, ui: &mut Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let c = rect.center();
        let title = tr(if self.scanning { "scanning" } else { "no_games" });
        let top = c.y - 110.0;
        p.text(
            pos2(c.x, top),
            Align2::CENTER_TOP,
            title,
            FontId::proportional(34.0),
            Color32::WHITE,
        );
        if self.scanning {
            return;
        }
        let on: Vec<&str> = [
            (self.cfg.steam, "Steam"),
            (self.cfg.heroic, "Heroic"),
            (self.cfg.lutris, "Lutris"),
            (self.cfg.hydra, "Hydra"),
        ]
        .iter()
        .filter(|s| s.0)
        .map(|s| s.1)
        .collect();
        let looked = if on.is_empty() {
            tr("ng_none_on").to_string()
        } else {
            format!("{} {}.", tr("ng_looked"), on.join(", "))
        };
        let g = p.layout(
            format!("{looked} {}", tr("ng_text")),
            FontId::proportional(19.0),
            Color32::from_gray(200),
            (rect.width() - 80.0).min(680.0),
        );
        let size = g.size();
        p.galley(pos2(c.x - size.x / 2.0, top + 58.0), g, Color32::WHITE);
        let y = top + 58.0 + size.y + 30.0;
        // The three in a row, in the middle.
        let keys = ["ng_add", "ng_again", "ng_sources"];
        let gap = 14.0;
        let total: f32 = keys.iter().map(|k| button_w(ui, tr(k))).sum::<f32>() + gap * 2.0;
        let mut x = c.x - total / 2.0;
        let mut act = None;
        for (i, k) in keys.iter().enumerate() {
            let w = button_w(ui, tr(k));
            let on = i == self.home.btn && !self.side_focus;
            let (r, clicked) = button(ui, pos2(x + w, y), tr(k), on, self.accent.0, false);
            x = r.right() + gap;
            if clicked {
                act = Some(i);
            }
        }
        if let Some(i) = act {
            self.home.btn = i;
            self.empty_act(i);
        }
    }
}

fn button_w(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(20.0), Color32::WHITE)
        .size()
        .x
        + 56.0
}

/// A button ending at `right_top`; `on`: the chosen one, filled.
fn button(ui: &Ui, right_top: egui::Pos2, text: &str, on: bool, c: Color32, plain: bool) -> (Rect, bool) {
    let r = Rect::from_min_size(
        right_top - vec2(button_w(ui, text), 0.0),
        vec2(button_w(ui, text), 52.0),
    );
    let resp = ui.interact(r, ui.id().with(("wl_btn", text)), Sense::click());
    let p = ui.painter();
    let back = if on {
        c.gamma_multiply(0.8)
    } else {
        Color32::from_white_alpha(if resp.hovered() { 36 } else { 22 })
    };
    p.rect_filled(r, 16.0, back);
    if on && !plain {
        p.rect_stroke(r, 16.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    }
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(20.0),
        Color32::WHITE,
    );
    (r, resp.clicked())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_look_is_kept() {
        // A new one's look is Lenta's first; one set by hand is offered too.
        let (v, at) = looks_for(look_of(&Config::default()));
        assert_eq!((v.len(), at), (4, 0));
        let mine = (Orientation::Vertical, Shape::Landscape, 12.0);
        let (v, at) = looks_for(mine);
        assert_eq!((v.len(), at, v[0].1), (5, 0, mine));
    }
}
