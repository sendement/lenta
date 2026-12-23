//! The home screen: the ribbon, the selected game's art behind it and its
//! details beside it. Also the shared background, clock and toast.

use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, FontId, Pos2, Rect, Ui, Vec2, pos2, vec2};

use super::card;
use super::ribbon::{self, Look};
use super::widgets::{self, Icon};
use crate::app::App;
use crate::config::Orientation;
use crate::game::{Art, Game};
use crate::i18n::{self, tr};
use crate::images::Kind;
use crate::input::Action;
use crate::store::State;

/// A soft round glow: `color` in the middle, nothing at `radius`.
pub fn blob(p: &egui::Painter, c: Pos2, radius: f32, color: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    let n = 48;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.vertices.push(Vertex {
            pos: c + vec2(a.cos(), a.sin()) * radius,
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(m);
}

/// How the art behind drifts.
#[derive(Default)]
pub struct Drift {
    /// Seconds of it, at the usual speed; never a jump when that is changed.
    at: f64,
    /// 0: it stands in its place, 1: it goes all the way it may.
    loose: f32,
    /// The looks' clock when last seen.
    clock: f64,
}

impl Drift {
    fn step(&mut self, clock: f64, rate: f32) {
        let dt = (clock - self.clock).max(0.0);
        self.clock = clock;
        self.at += dt * rate as f64;
        let by = dt as f32 / 3.0;
        self.loose = (self.loose + if rate > 0.0 { by } else { -by }).clamp(0.0, 1.0);
    }

    /// Softly at both ends.
    fn free(&self) -> f32 {
        self.loose * self.loose * (3.0 - 2.0 * self.loose)
    }
}

/// The part of the art shown at `t` seconds as it drifts: `near` times closer
/// than [`card::cover_uv`]'s (more by itself when `loose`) and going round
/// about the same place, wide along the side there is more of. `push`: moved
/// by so much of the screen. Always inside the picture.
pub(crate) fn drift(tex: Vec2, screen: Vec2, t: f64, loose: f32, near: f32, push: Vec2) -> Rect {
    // Times that don't meet, so it never seems to repeat.
    let wave = |period: f64| loose * (t / period * std::f64::consts::TAU).sin() as f32;
    let still = card::cover_uv(tex, screen);
    let size = still.size() / (near + (1.1 - near) * loose + 0.03 * wave(71.0));
    // At most a tenth of the screen each way: wide art would race.
    let go = |from: f32, len: f32, wave: f32| {
        let room = from.min(1.0 - from - len).max(0.0);
        room.min(len * 0.1) * wave
    };
    let min = still.center() - size / 2.0;
    let at = vec2(
        go(min.x, size.x, wave(97.0)),
        go(min.y, size.y, wave(61.0)),
    );
    let to = min + at + push * size;
    let edge = Vec2::splat(1.0) - size;
    Rect::from_min_size(pos2(to.x.clamp(0.0, edge.x.max(0.0)), to.y.clamp(0.0, edge.y.max(0.0))), size)
}

/// Local time as "HH:MM".
pub fn clock() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

impl App {
    /// The art behind the page: the selected game's (home, game page),
    /// fading into the next; accent glows over a dark base.
    pub fn draw_background(&mut self, ui: &mut Ui, full: Rect) {
        let p = ui.painter_at(full);
        // A launcher's tab in the library tints the page in its colours.
        let source = (self.page == crate::app::Page::Library && self.game.is_none())
            .then(|| self.lib_source())
            .flatten();
        let target = match source {
            Some(s) => {
                let (a, b) = widgets::source_colors(s);
                (a, b, 1.0)
            }
            None => (self.accent.0, self.accent.1, 0.0),
        };
        let k = self.ease(6.0);
        self.tone = (
            card::toward(self.tone.0, target.0, k),
            card::toward(self.tone.1, target.1, k),
            self.tone.2 + (target.2 - self.tone.2) * k,
        );
        if (self.tone.0, self.tone.1) != (target.0, target.1)
            || (self.tone.2 - target.2).abs() > 0.002
        {
            ui.ctx().request_repaint();
        }
        let (c1, c2, themed) = self.tone;
        // Deep in the launcher's hue, not just black.
        let base = card::lerp(
            Color32::from_rgb(10, 11, 16),
            card::lerp(c2, Color32::BLACK, 0.88),
            themed,
        );
        p.rect_filled(full, 0.0, base);
        blob(
            &p,
            full.left_bottom() + vec2(full.width() * 0.15, 0.0),
            full.width() * (0.6 + 0.15 * themed),
            c1.gamma_multiply(0.22 + 0.12 * themed),
        );
        blob(
            &p,
            full.right_top() + vec2(-full.width() * 0.1, full.height() * 0.1),
            full.width() * (0.5 + 0.1 * themed),
            c2.gamma_multiply(0.16 + 0.12 * themed),
        );

        let show = self.cfg.bg_hero && (self.game.is_some() || self.page == crate::app::Page::Home);
        let target = if show { self.background_art() } else { None };
        if let Some(t) = &target
            && self.bgs.last().map(|(k, _)| k) != Some(t)
        {
            self.bgs.retain(|(k, _)| k != t);
            self.bgs.push((t.clone(), 0.0));
        }
        let k = self.ease(5.0);
        let n = self.bgs.len();
        let push = self.art_push();
        self.drift.step(self.calm.time, self.bg_rate());
        // Room for the push.
        let near = if self.cfg.depth { 1.05 } else { 1.0 };
        let dim = Color32::from_gray(((1.0 - self.cfg.bg_dim) * 255.0) as u8);
        for i in 0..n {
            let (key, mut a) = self.bgs[i].clone();
            let ready = self.images.get(&key.0, key.1).is_some();
            if target.is_none() {
                a -= a * k;
            } else if i + 1 == n && ready {
                // The newest fades in over the older ones.
                a += (1.0 - a) * k;
            }
            self.bgs[i].1 = a;
            if let Some(t) = self.images.get(&key.0, key.1) {
                let uv = drift(t.size, full.size(), self.drift.at, self.drift.free(), near, push);
                p.image(t.handle.id(), full, uv, dim.gamma_multiply(a));
            }
        }
        // Once the newest covers them, the older ones go.
        if self.bgs.last().is_some_and(|(_, a)| *a > 0.995) {
            let last = self.bgs.pop();
            self.bgs.clear();
            self.bgs.extend(last);
        }
        if target.is_none() {
            self.bgs.retain(|(_, a)| *a > 0.01);
        }
        // Shade for the text: from the bottom and the left.
        widgets::vgradient(
            &p,
            Rect::from_min_max(
                pos2(full.left(), full.center().y - full.height() * 0.1),
                full.max,
            ),
            Color32::TRANSPARENT,
            Color32::from_black_alpha(220),
        );
        widgets::gradient_rect(
            &p,
            Rect::from_min_max(
                full.min,
                pos2(full.left() + full.width() * 0.45, full.bottom()),
            ),
            Color32::from_black_alpha(140),
            Color32::TRANSPARENT,
        );
        if self.cfg.bg_tint {
            blob(
                &p,
                full.left_bottom(),
                full.width() * 0.55,
                c1.gamma_multiply(0.18),
            );
            blob(
                &p,
                full.right_bottom(),
                full.width() * 0.35,
                c2.gamma_multiply(0.12),
            );
        }
        let color = target
            .as_ref()
            .and_then(|(a, k)| self.images.get(a, *k))
            .map(|t| t.color);
        self.draw_mood(&p, full, color);
        if let Some(h) = super::festive::active(&self.cfg) {
            use super::festive::{Layer, draw};
            let t = self.calm.time;
            draw(&p, full, h, t, self.cfg.festive_fx, Layer::Back, None);
            // Home puts its scene over the ribbon itself; a game's page is
            // all text and keeps only the rest.
            if !self.home_scene() {
                if self.game.is_none() {
                    draw(&p, full, h, t, self.cfg.festive_fx, Layer::Scene, None);
                }
                // Under the page and dimmed: words go over it.
                draw(&p, full, h, t, self.cfg.festive_fx, Layer::Top, None);
                let dark = Color32::from_black_alpha;
                let y = full.top() + 60.0;
                p.rect_filled(Rect::from_min_max(full.min, pos2(full.right(), y)), 0.0, dark(120));
                widgets::vgradient(
                    &p,
                    Rect::from_min_max(pos2(full.left(), y), pos2(full.right(), y + 70.0)),
                    dark(120),
                    dark(0),
                );
                let y = full.top() + full.height() * 0.6;
                widgets::vgradient(
                    &p,
                    Rect::from_min_max(pos2(full.left(), y), full.max),
                    dark(0),
                    dark(200),
                );
                draw(&p, full, h, t, self.cfg.festive_fx, Layer::Fly, None);
            }
        }
    }

    /// How fast the art behind drifts, times the usual (at 35 %): finer at
    /// the slow end, eight times at the other.
    pub(crate) fn bg_rate(&self) -> f32 {
        self.cfg.bg_move.clamp(0.0, 1.0).powi(2) * 8.0
    }

    /// Does it move, or go back to its place?
    pub(crate) fn bg_drifts(&self) -> bool {
        !self.bgs.is_empty() && (self.cfg.bg_move > 0.0 || self.drift.loose > 0.0)
    }

    fn background_art(&mut self) -> Option<(Art, Kind)> {
        let g = match &self.game {
            Some(v) => self.game_by_key(&v.key)?.clone(),
            None => self.selected_game()?.clone(),
        };
        self.art_behind(&g)
    }

    /// A game's art for the whole screen.
    pub(crate) fn art_behind(&self, g: &Game) -> Option<(Art, Kind)> {
        // The hero picture sharp; anything smaller blurred.
        if let Some(h) = g
            .art
            .hero
            .as_ref()
            .filter(|h| !self.images.failed(h, Kind::Fit(1920)))
        {
            return Some((h.clone(), Kind::Fit(1920)));
        }
        let a = [g.art.landscape.as_ref(), g.art.portrait.as_ref()]
            .into_iter()
            .flatten()
            .find(|a| !self.images.failed(a, Kind::Blur))?;
        Some((a.clone(), Kind::Blur))
    }

    pub fn home_input(&mut self, a: Action) -> bool {
        let n = self.games.len();
        if n == 0 {
            self.empty_input(a);
            return a == Action::Back;
        }
        let horizontal = self.cfg.orientation == Orientation::Horizontal;
        let dir: i32 = if self.cfg.reverse { -1 } else { 1 };
        let step = match (a, horizontal) {
            (Action::Right, true) => dir,
            (Action::Left, true) => -dir,
            (Action::Down, false) => dir,
            (Action::Up, false) => -dir,
            (Action::LeftTrigger, _) => -5,
            (Action::RightTrigger, _) => 5,
            _ => 0,
        };
        if step != 0 {
            let to = self.home.sel as i32 + step;
            if (0..n as i32).contains(&to) || ribbon::round(&self.cfg, n) {
                self.turn_to(to);
            }
            return false;
        }
        match a {
            Action::Back => return true,
            Action::Home => self.home.sel = 0,
            Action::End => self.home.sel = n - 1,
            Action::Actions => {
                let k = self.games[self.home.sel].key.clone();
                self.open_menu(crate::ui::menu::MenuFor::Game(k), None);
            }
            Action::Accept => {
                let k = self.games[self.home.sel].key.clone();
                self.open_game(k);
            }
            Action::Select => {
                let k = self.games[self.home.sel].key.clone();
                self.play(&k);
            }
            _ => {}
        }
        false
    }

    /// Choose the card at `to`: past an end it is the other end's when the
    /// ribbon goes round, else the last there is.
    fn turn_to(&mut self, to: i32) {
        let n = self.games.len() as i32;
        if n == 0 {
            return;
        }
        if !ribbon::round(&self.cfg, n as usize) {
            self.home.sel = to.clamp(0, n - 1) as usize;
            return;
        }
        self.home.sel = to.rem_euclid(n) as usize;
        // A whole turn back or on, all of it: the way there stays as short.
        let turns = to.div_euclid(n) * n;
        self.home.pos -= turns as f32;
        self.stage_turned(turns as f32);
    }

    pub fn draw_home(&mut self, ui: &mut Ui, rect: Rect) {
        // The card flying home is all there from the start.
        let over = ui.painter().with_clip_rect(ui.ctx().content_rect());
        let solid = ui.opacity();
        ui.multiply_opacity(self.arrived());
        if self.games.is_empty() {
            self.draw_empty(ui, rect);
            ui.set_opacity(solid);
            return;
        }
        // While dragged the ribbon sits where the pointer put it.
        if !self.home.dragging {
            let k = self.ease(9.0);
            self.home.pos += (self.home.sel as f32 - self.home.pos) * k;
            if (self.home.pos - self.home.sel as f32).abs() < 0.001 {
                self.home.pos = self.home.sel as f32;
            }
        }
        let horizontal = self.cfg.orientation == Orientation::Horizontal;
        let (band, info) = if horizontal {
            let band = Rect::from_min_max(
                pos2(rect.left(), rect.top() + rect.height() * 0.06),
                pos2(rect.right(), rect.top() + rect.height() * 0.74),
            );
            let info = Rect::from_min_max(
                pos2(rect.left() + 48.0, band.bottom() - rect.height() * 0.02),
                pos2(rect.right() - 48.0, rect.bottom()),
            );
            (band, info)
        } else {
            let band = Rect::from_min_max(
                rect.min,
                pos2(rect.left() + rect.width() * 0.46, rect.bottom()),
            );
            let info = Rect::from_min_max(
                pos2(band.right() + 24.0, rect.top() + rect.height() * 0.25),
                pos2(rect.right() - 48.0, rect.bottom() - 24.0),
            );
            (band, info)
        };
        let pulse = ((self.calm.time * 2.2).sin() * 0.5 + 0.5) as f32;
        let look = Look {
            accent: self.accent,
            pulse,
            trophies: self.cfg.trophy_badges.then(|| self.store.trophies()),
            hide: self.card_away(),
            life: self.card_life(),
        };
        let games: Vec<&Game> = self.games.iter().collect();
        let out = ribbon::draw(
            ui,
            band,
            &self.cfg,
            &games,
            self.home.sel,
            self.home.pos,
            &mut self.images,
            &look,
        );
        if let Some(i) = out.clicked {
            if i == self.home.sel {
                let k = self.games[i].key.clone();
                self.open_game(k);
            } else {
                self.home.sel = i;
            }
            self.side_focus = false;
        }
        if let Some((i, at)) = out.menu {
            self.home.sel = i;
            self.side_focus = false;
            let k = self.games[i].key.clone();
            self.open_menu(crate::ui::menu::MenuFor::Game(k), Some(at));
        }
        let last = (self.games.len() - 1) as f32;
        if out.dragging {
            self.home.dragging = true;
            self.side_focus = false;
            self.home.pos += out.drag;
            if !ribbon::round(&self.cfg, self.games.len()) {
                self.home.pos = self.home.pos.clamp(-0.4, last + 0.4);
            }
            self.turn_to(self.home.pos.round() as i32);
            let v = out.drag / self.dt.max(0.001);
            self.home.vel = self.home.vel * 0.7 + v * 0.3;
        }
        if out.released {
            // A flick carries on a little.
            let to = self.home.pos + (self.home.vel * 0.18).clamp(-6.0, 6.0);
            self.turn_to(to.round() as i32);
            self.home.dragging = false;
            self.home.vel = 0.0;
        }
        self.home.wheel += out.scroll;
        while self.home.wheel.abs() >= 50.0 {
            let s = self.home.wheel.signum();
            self.home.wheel -= s * 50.0;
            self.turn_to(self.home.sel as i32 + s as i32);
        }
        if out.scroll == 0.0 {
            self.home.wheel *= 0.9;
        }
        if let Some(h) = super::festive::active(&self.cfg) {
            // Over the ribbon, under the text.
            let t = self.calm.time;
            let ribbon = (!horizontal).then_some(band.left());
            let full = ui.ctx().content_rect();
            super::festive::draw(
                &ui.painter().with_clip_rect(full),
                full,
                h,
                t,
                self.cfg.festive_fx,
                super::festive::Layer::Scene,
                ribbon,
            );
        }
        self.draw_info(ui, info, horizontal);
        ui.set_opacity(solid);
        if let (Some(at), Some(g)) = (out.selected, self.selected_game().cloned()) {
            if self.card_away() {
                self.draw_flight(ui, &over, &g, &at);
            }
            self.point_card(ui, &at);
            self.note_card(g.key, at);
        }
    }

    /// Home draws the holiday's scene itself.
    pub(crate) fn home_scene(&self) -> bool {
        self.game.is_none() && self.page == crate::app::Page::Home && !self.games.is_empty()
    }

    /// A soft dark bed under text, for light art behind: solid inside
    /// `r`, fading out over `feather` straight off each side and round the
    /// corners (no seams where the fades meet).
    pub(crate) fn text_bed(p: &egui::Painter, r: Rect, feather: f32, alpha: u8) {
        let solid = Color32::from_black_alpha(alpha);
        let clear = Color32::TRANSPARENT;
        let mut m = Mesh::default();
        let quad = |m: &mut Mesh, a: Pos2, b: Pos2, c: Pos2, d: Pos2, ca: Color32, cd: Color32| {
            // a, b solid side; c, d faded (c beside b, d beside a).
            let i = m.vertices.len() as u32;
            m.colored_vertex(a, ca);
            m.colored_vertex(b, ca);
            m.colored_vertex(c, cd);
            m.colored_vertex(d, cd);
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i, i + 2, i + 3);
        };
        quad(&mut m, r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), solid, solid);
        let f = feather;
        quad(&mut m, r.left_top(), r.right_top(), r.right_top() - vec2(0.0, f), r.left_top() - vec2(0.0, f), solid, clear);
        quad(&mut m, r.left_bottom(), r.right_bottom(), r.right_bottom() + vec2(0.0, f), r.left_bottom() + vec2(0.0, f), solid, clear);
        quad(&mut m, r.left_top(), r.left_bottom(), r.left_bottom() - vec2(f, 0.0), r.left_top() - vec2(f, 0.0), solid, clear);
        quad(&mut m, r.right_top(), r.right_bottom(), r.right_bottom() + vec2(f, 0.0), r.right_top() + vec2(f, 0.0), solid, clear);
        // Round corners: fans from each corner.
        let n = 10;
        for (c, a0) in [
            (r.right_bottom(), 0.0f32),
            (r.left_bottom(), 0.5),
            (r.left_top(), 1.0),
            (r.right_top(), 1.5),
        ] {
            let i = m.vertices.len() as u32;
            m.colored_vertex(c, solid);
            for k in 0..=n {
                let a = (a0 + 0.5 * k as f32 / n as f32) * std::f32::consts::PI;
                m.colored_vertex(c + vec2(a.cos(), a.sin()) * f, clear);
            }
            for k in 0..n {
                m.add_triangle(i, i + 1 + k, i + 2 + k);
            }
        }
        p.add(m);
    }

    fn draw_info(&mut self, ui: &mut Ui, rect: Rect, horizontal: bool) {
        let Some(g) = self.selected_game().cloned() else {
            return;
        };
        // The bed first, under all of it.
        let bed = Rect::from_min_max(
            pos2(rect.left() - 12.0, rect.top() - 6.0),
            pos2(
                // Beside a vertical ribbon the meta line runs the whole width.
                if horizontal { rect.left() + rect.width().min(840.0) } else { rect.right() + 12.0 },
                if horizontal { rect.bottom() } else { rect.bottom() - rect.height() * 0.35 },
            ),
        );
        Self::text_bed(&ui.painter().with_clip_rect(ui.ctx().content_rect()), bed, 70.0, 130);
        self.draw_near_air(ui);
        // Another game's come in after its card, the logo the last.
        let (push, there) = self.words_push();
        let mut p = ui.painter_at(rect.expand(90.0));
        p.multiply_opacity(there);
        let rect = rect.translate(push);
        let (c1, c2) = self.accent;
        let mut y = rect.top();
        // The logo if there is one, else the title.
        let logo = g
            .art
            .logo
            .as_ref()
            .and_then(|l| self.images.get(l, Kind::Fit(800)));
        let max_h = if horizontal {
            (rect.height() * 0.32).min(90.0)
        } else {
            120.0
        };
        if let Some(t) = logo {
            let s = (max_h / t.size.y).min(rect.width().min(460.0) / t.size.x);
            let r = Rect::from_min_size(pos2(rect.left(), y) + push * 0.9, t.size * s);
            p.image(
                t.handle.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            y = r.bottom() - push.y * 0.9 + 12.0;
        } else {
            let galley = p.layout(
                g.title.clone(),
                FontId::proportional(if horizontal { 34.0 } else { 40.0 }),
                Color32::WHITE,
                rect.width(),
            );
            let h = galley.size().y;
            p.galley(pos2(rect.left(), y), galley, Color32::WHITE);
            y += h + 10.0;
        }
        // Source, play time, last played, achievements.
        let mut x = rect.left();
        let src = match &g.sub {
            Some(s) => format!("{} · {s}", g.source.name()),
            None => g.source.name().to_string(),
        };
        let chip = widgets::chip(&p, pos2(x, y), &src, widgets::source_colors(g.source), 15.0);
        x = chip.right() + 18.0;
        let line_c = chip.center().y;
        let meta = FontId::proportional(17.0);
        let text_c = Color32::from_gray(225);
        if let Some(m) = g.playtime_min {
            widgets::icon(&p, pos2(x + 9.0, line_c), 18.0, Icon::Clock, text_c);
            let r = p.text(
                pos2(x + 24.0, line_c),
                Align2::LEFT_CENTER,
                i18n::duration(m),
                meta.clone(),
                text_c,
            );
            x = r.right() + 22.0;
        }
        if let Some(t) = g.last_played {
            let r = p.text(
                pos2(x, line_c),
                Align2::LEFT_CENTER,
                format!("{}: {}", tr("last_played"), crate::game::date(t)),
                meta.clone(),
                Color32::from_gray(190),
            );
            x = r.right() + 22.0;
        }
        if let State::Ready(list) = self.store.achievements(&g) {
            let got = list.iter().filter(|a| a.unlocked.is_some()).count();
            let total = list.len();
            widgets::icon(&p, pos2(x + 9.0, line_c), 18.0, Icon::Trophy, text_c);
            let r = p.text(
                pos2(x + 24.0, line_c),
                Align2::LEFT_CENTER,
                format!("{got}/{total}"),
                meta.clone(),
                text_c,
            );
            let bar = Rect::from_min_size(pos2(r.right() + 10.0, line_c - 3.0), vec2(90.0, 6.0));
            widgets::bar(&p, bar, got as f32 / total.max(1) as f32, c1, c2);
        }
        y = chip.bottom() + 14.0;
        // A few lines from the store, once the choice settles.
        if let Some(appid) = g.info_appid() {
            let settled = (self.home.pos - self.home.sel as f32).abs() < 0.05;
            if settled && let State::Ready(d) = self.store.details(appid) {
                let room = rect.bottom() - y;
                if room > 40.0 && !d.short.is_empty() {
                    let galley = p.layout(
                        d.short.clone(),
                        FontId::proportional(16.0),
                        Color32::from_gray(205),
                        rect.width().min(760.0),
                    );
                    // At most what fits.
                    let rows = galley.rows.len();
                    let row_h = galley.size().y / rows.max(1) as f32;
                    let fit = ((room / row_h).floor() as usize).clamp(1, 3);
                    let text = if rows > fit {
                        let mut job = egui::text::LayoutJob::simple(
                            d.short.clone(),
                            FontId::proportional(16.0),
                            Color32::from_gray(205),
                            rect.width().min(760.0),
                        );
                        job.wrap.max_rows = fit;
                        p.fonts_mut(|f| f.layout_job(job))
                    } else {
                        galley
                    };
                    p.galley(pos2(rect.left(), y), text, Color32::WHITE);
                }
            }
        }
    }

    pub fn draw_status(&mut self, ui: &mut Ui, hints: Rect) {
        let p = ui.painter();
        let left = hints.left()
            + if self.game.is_none() {
                crate::ui::sidebar::COLLAPSED + 16.0
            } else {
                24.0
            };
        let mut s = clock();
        if self.scanning {
            s += &format!("   ·   {}", tr("scanning"));
        } else if self.game.is_none() {
            s += &if self.page == crate::app::Page::System {
                format!("   ·   {} {}", self.apps.len(), tr("apps_count"))
            } else {
                format!("   ·   {} {}", self.games.len(), tr("games_count"))
            };
        }
        p.text(
            pos2(left, hints.center().y),
            Align2::LEFT_CENTER,
            s,
            FontId::proportional(17.0),
            Color32::from_gray(200),
        );
    }

    pub fn draw_toast(&mut self, ui: &mut Ui, full: Rect) {
        let Some((text, t)) = &self.toast else { return };
        let age = t.elapsed().as_secs_f32();
        let a = (age / 0.2)
            .min(1.0)
            .min(((4.0 - age) / 0.4).clamp(0.0, 1.0));
        let p = ui.painter();
        let galley = p.layout_no_wrap(
            text.clone(),
            FontId::proportional(19.0),
            Color32::WHITE.gamma_multiply(a),
        );
        let r = Rect::from_center_size(
            pos2(full.center().x, full.top() + 48.0 - (1.0 - a) * 20.0),
            galley.size() + vec2(40.0, 22.0),
        );
        p.rect_filled(
            r,
            r.height() / 2.0,
            Color32::from_rgba_unmultiplied(20, 22, 30, (230.0 * a) as u8),
        );
        widgets::gradient_rect(
            p,
            Rect::from_min_size(
                r.left_bottom() + vec2(r.height() / 2.0, -3.0),
                vec2(r.width() - r.height(), 3.0),
            ),
            self.accent.0.gamma_multiply(a),
            self.accent.1.gamma_multiply(a),
        );
        p.galley(r.min + vec2(20.0, 11.0), galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drifts_inside_the_art() {
        let screen = vec2(1920.0, 1080.0);
        // Steam's wide one, one as the screen is, a cover.
        for tex in [
            vec2(1920.0, 620.0),
            vec2(1920.0, 1080.0),
            vec2(600.0, 900.0),
        ] {
            let mut was = drift(tex, screen, 0.0, 1.0, 1.05, Vec2::ZERO);
            let (mut lo, mut hi) = (was.min.x, was.min.x);
            for i in 1..6000 {
                let r = drift(tex, screen, i as f64 * 0.1, 1.0, 1.05, Vec2::ZERO);
                assert!(
                    r.min.x >= 0.0 && r.min.y >= 0.0 && r.max.x <= 1.0 && r.max.y <= 1.0,
                    "{tex:?} {r:?}"
                );
                // As the screen is: nothing is stretched.
                let a = r.width() * tex.x / (r.height() * tex.y);
                assert!((a - 16.0 / 9.0).abs() < 0.01);
                // Slowly: under 20 points a second.
                let step = (r.center() - was.center()) / r.size() * screen;
                assert!(step.length() < 2.0, "{tex:?} {step:?}");
                (lo, hi) = (lo.min(r.min.x), hi.max(r.min.x));
                was = r;
            }
            assert!((hi - lo) / was.width() * screen.x > 80.0, "{tex:?}");
            // Pushed too far, it stops at the edge.
            let r = drift(tex, screen, 9.0, 0.0, 1.05, vec2(3.0, -3.0));
            assert!((r.max.x - 1.0).abs() < 0.001 && r.min.y == 0.0);
            // Standing, it is all of it that fits.
            let r = drift(tex, screen, 9.0, 0.0, 1.0, Vec2::ZERO);
            let s = card::cover_uv(tex, screen);
            assert!((r.min - s.min).length() < 0.001 && (r.max - s.max).length() < 0.001);
        }
    }

    #[test]
    fn no_jump_when_the_speed_changes() {
        let (mut d, tex, screen) = (Drift::default(), vec2(1920.0, 1080.0), vec2(1920.0, 1080.0));
        let mut was = None::<Rect>;
        let mut clock = 0.0;
        for i in 0..3000 {
            clock += 0.033;
            // Off, fast at once, slow, off again.
            d.step(clock, [0.0, 8.0, 1.0, 0.0][i / 750]);
            let r = drift(tex, screen, d.at, d.free(), 1.0, Vec2::ZERO);
            if let Some(w) = was {
                assert!(((r.min - w.min) * screen).length() < 5.0, "{i}: {w:?} {r:?}");
            }
            was = Some(r);
        }
        assert_eq!(d.loose, 0.0);
    }
}
