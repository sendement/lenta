//! What ties the screens together: the depth behind the ribbon as it is
//! turned, the card that flies to its place on the game's page (and back),
//! and the screen a game starts behind.

use egui::{Align2, Color32, FontId, Id, LayerId, Order, Rect, Sense, Ui, Vec2, lerp, pos2, vec2};

use super::card::{self, Pose};
use super::widgets;
use crate::app::{App, Page};
use crate::config::{Orientation, Shape};
use crate::game::Game;
use crate::i18n::tr;
use crate::images::Kind;
use crate::input::Action;

/// Seconds the launch screen stays at most: a game that never takes the
/// focus isn't to hold Lenta for ever.
const LONGEST: f32 = 60.0;
/// Seconds it takes to come, and to go.
const COME: f32 = 0.6;
const GO: f32 = 0.35;

/// A game's card on its way.
#[derive(Clone)]
struct Flight {
    key: String,
    from: Pose,
    /// Home again.
    back: bool,
    t: f32,
}

/// A game being started, over everything.
struct Splash {
    key: String,
    title: String,
    t: f32,
    /// Seconds since it was sent away.
    out: Option<f32>,
    /// Seconds without the focus.
    lost: f32,
}

#[derive(Default)]
pub struct Stage {
    /// The ribbon's place as the art behind and the words follow it, late.
    art: f32,
    words: f32,
    /// The page that was open at the last look.
    open: Option<String>,
    /// Where the chosen card and the page's cover were drawn last.
    card: Option<(String, Pose)>,
    cover: Option<(String, Pose)>,
    flight: Option<Flight>,
    splash: Option<Splash>,
}

/// Fast at first, then settling.
fn settle(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn between(a: &Pose, b: &Pose, e: f32) -> Pose {
    Pose {
        center: a.center + (b.center - a.center) * e,
        size: a.size + (b.size - a.size) * e,
        angle: lerp(a.angle..=b.angle, e),
        axis: a.axis,
        radius: lerp(a.radius..=b.radius, e),
    }
}

impl App {
    /// Once a frame, before anything is drawn.
    pub(crate) fn stage_tick(&mut self, focused: bool) {
        let sel = self.home.sel as f32;
        let (pos, slow, quick) = (self.home.pos, self.ease(3.5), self.ease(6.0));
        let key = self.game.as_ref().map(|v| v.key.clone());
        let chosen = self.games.get(self.home.sel).map(|g| g.key.clone());
        let on = self.cfg.depth;
        let home = self.page == Page::Home;
        let s = &mut self.stage;
        let follow = |x: &mut f32, to: f32, k: f32| {
            *x += (to - *x) * k;
            if !on || (to - *x).abs() < 0.002 {
                *x = to;
            }
        };
        s.art = s.art.clamp(pos - 3.0, pos + 3.0);
        follow(&mut s.art, pos, slow);
        s.words = s.words.clamp(sel - 1.0, sel + 1.0);
        follow(&mut s.words, sel, quick);
        if key != s.open {
            let was = std::mem::replace(&mut s.open, key.clone());
            let from = |x: &Option<(String, Pose)>, k: &str| x.as_ref().filter(|x| x.0 == k).map(|x| x.1);
            s.flight = match (was, key) {
                _ if !on || !home => None,
                (None, Some(k)) => from(&s.card, &k).map(|from| (k, from, false)),
                (Some(k), None) if chosen.as_ref() == Some(&k) => from(&s.cover, &k).map(|from| (k, from, true)),
                _ => None,
            }
            .map(|(key, from, back)| Flight { key, from, back, t: 0.0 });
        }
        if let Some(f) = &mut s.flight {
            f.t += self.dt / (0.42 / self.cfg.speed.max(0.1).sqrt()).clamp(0.22, 0.7);
            if f.t >= 1.0 || !home || (f.back && chosen.as_ref() != Some(&f.key)) {
                s.flight = None;
            }
        }
        let Some(x) = &mut s.splash else { return };
        x.t += self.dt;
        x.lost = if focused { 0.0 } else { x.lost + self.dt };
        if let Some(o) = &mut x.out {
            *o += self.dt;
        }
        // The game is in front by now: nobody sees it go.
        let covered = x.lost > 0.25 && x.t > COME;
        let gone = x.out.is_some_and(|o| o >= GO);
        let starts = self.launching.as_ref().is_some_and(|l| l.0 == x.key);
        let key = x.key.clone();
        if covered || gone {
            self.stage.splash = None;
        } else if x.t > LONGEST || (!starts && !self.is_running(&key)) {
            self.splash_away();
        }
    }

    /// The ribbon went a whole turn round: so did what follows it.
    pub(crate) fn stage_turned(&mut self, by: f32) {
        self.stage.art -= by;
        self.stage.words -= by;
    }

    /// Anything of it still on the move?
    pub(crate) fn stage_moving(&self) -> bool {
        let s = &self.stage;
        s.flight.is_some() || s.splash.is_some() || s.art != self.home.pos || s.words != self.home.sel as f32
    }

    /// How far the art behind lags, in screens.
    pub(crate) fn art_push(&self) -> Vec2 {
        if !self.cfg.depth {
            return Vec2::ZERO;
        }
        let d = self.home.pos - self.stage.art;
        // A long way on is not a long way off.
        let d = d / (1.0 + d.abs() * 0.5) * if self.cfg.reverse { -0.03 } else { 0.03 };
        match self.cfg.orientation {
            Orientation::Horizontal => vec2(d, 0.0),
            Orientation::Vertical => vec2(0.0, d),
        }
    }

    /// The words about the chosen game come in from where its card came:
    /// how far off they are, and how much of them is there.
    pub(crate) fn words_push(&self) -> (Vec2, f32) {
        let d = self.home.sel as f32 - self.stage.words;
        let way = d * if self.cfg.reverse { -44.0 } else { 44.0 };
        let v = match self.cfg.orientation {
            Orientation::Horizontal => vec2(way, 0.0),
            Orientation::Vertical => vec2(0.0, way),
        };
        (v, (1.0 - d.abs()).clamp(0.0, 1.0))
    }

    /// The chosen card is in the air on its way home.
    pub(crate) fn card_away(&self) -> bool {
        self.stage.flight.as_ref().is_some_and(|f| f.back)
    }

    pub(crate) fn cover_away(&self) -> bool {
        self.stage.flight.as_ref().is_some_and(|f| !f.back)
    }

    /// How much of the screen flown to is there.
    pub(crate) fn arrived(&self) -> f32 {
        self.stage.flight.as_ref().map_or(1.0, |f| settle(f.t))
    }

    pub(crate) fn note_card(&mut self, key: String, at: Pose) {
        self.stage.card = Some((key, at));
    }

    pub(crate) fn note_cover(&mut self, key: String, at: Pose) {
        self.stage.cover = Some((key, at));
    }

    /// The card on its way to its game's page, over that.
    pub(crate) fn draw_landing(&mut self, ui: &Ui) {
        if self.cover_away()
            && let Some((key, to)) = self.stage.cover.clone()
            && let Some(g) = self.game_by_key(&key).cloned()
        {
            self.draw_flight(ui, &ui.painter().clone(), &g, &to);
        }
    }

    /// The card in the air, on its way to `to`.
    pub(crate) fn draw_flight(&mut self, ui: &Ui, p: &egui::Painter, g: &Game, to: &Pose) {
        let Some(f) = self.stage.flight.clone().filter(|f| f.key == g.key) else {
            return;
        };
        ui.ctx().request_repaint();
        let e = settle(f.t);
        let pose = between(&f.from, to, e);
        // The page's cover is upright; the ribbon's card may be wide.
        let upright = if f.back { 1.0 - e } else { e };
        card::shadow(p, &pose, 1.0);
        let ring = 1.0 - upright;
        card::glow(
            p,
            &pose,
            self.accent.0.gamma_multiply(ring),
            self.accent.1.gamma_multiply(ring),
            self.cfg.glow,
            0.9,
        );
        let shape = self.cfg.shape;
        let mut art = false;
        for (s, a) in [(shape, 1.0), (Shape::Portrait, upright)] {
            if s == Shape::Portrait && shape == s && a < 1.0 && art {
                continue;
            }
            let (fill, has) = super::ribbon::fill_for(&mut self.images, g, s, pose.size);
            if has || !art {
                card::draw(p, &pose, &fill, Color32::WHITE.gamma_multiply(if art { a } else { 1.0 }), None);
            }
            art |= has;
        }
        if !art {
            super::ribbon::title_on(p, &mut self.images, g, pose.bounds(), 1.0);
        }
    }

    // ---------------------------------------------------------- starting

    /// A game was started: its screen, or a word at the top.
    pub(crate) fn launched(&mut self, key: String, said: String) {
        self.launching = Some((key.clone(), std::time::Instant::now()));
        let g = self.game_by_key(&key).filter(|g| g.installed);
        let Some(title) = g.map(|g| g.title.clone()).filter(|_| self.cfg.splash) else {
            self.toast(said);
            return;
        };
        self.toast = None;
        self.stage.splash = Some(Splash { key, title, t: 0.0, out: None, lost: 0.0 });
    }

    /// Is it up (and takes what is pressed)?
    pub(crate) fn splash_up(&self) -> bool {
        self.stage.splash.as_ref().is_some_and(|x| x.out.is_none())
    }

    pub(crate) fn splash_away(&mut self) {
        if let Some(x) = &mut self.stage.splash {
            x.out.get_or_insert(0.0);
        }
    }

    /// B puts it away; the game goes on starting.
    pub(crate) fn splash_input(&mut self, a: Action) {
        if a == Action::Back {
            self.splash_away();
        }
    }

    pub(crate) fn draw_splash(&mut self, ui: &mut Ui, full: Rect) {
        let Some(x) = &self.stage.splash else { return };
        let (key, title, t) = (x.key.clone(), x.title.clone(), x.t);
        let a = settle(t / COME) * (1.0 - x.out.map_or(0.0, |o| settle(o / GO)));
        let Some(g) = self.game_by_key(&key).cloned() else {
            self.stage.splash = None;
            return;
        };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        let mut p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::new("splash")));
        p.set_clip_rect(full);
        p.set_opacity(a);
        let (c1, c2) = self.accent;
        p.rect_filled(full, 0.0, Color32::from_rgb(8, 9, 13));
        super::home::blob(&p, full.center(), full.width() * 0.6, c2.gamma_multiply(0.3));
        if let Some((art, kind)) = self.art_behind(&g)
            && let Some(tex) = self.images.get(&art, kind)
        {
            // Slowly nearer, as long as it takes.
            let uv = card::cover_uv(tex.size, full.size());
            let near = 1.0 + 0.12 * (1.0 - (-t / 14.0).exp());
            let uv = Rect::from_center_size(uv.center(), uv.size() / near);
            p.image(tex.handle.id(), full, uv, Color32::from_gray(200));
        }
        let low = Rect::from_min_max(pos2(full.left(), full.top() + full.height() * 0.35), full.max);
        widgets::vgradient(&p, low, Color32::TRANSPARENT, Color32::from_black_alpha(225));
        let mid = full.center() + vec2(0.0, full.height() * 0.06 + 16.0 * (1.0 - settle(t / 0.9)));
        super::home::blob(&p, mid, full.width() * 0.32, Color32::from_black_alpha(120));
        let logo = g.art.logo.as_ref().and_then(|l| self.images.get(l, Kind::Fit(800)));
        match logo {
            Some(l) => {
                let s = (full.height() * 0.24 / l.size.y).min(full.width() * 0.42 / l.size.x);
                let r = Rect::from_center_size(mid, l.size * s);
                p.image(l.handle.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let text = p.layout(title, FontId::proportional(52.0), Color32::WHITE, full.width() * 0.7);
                p.galley(mid - text.size() / 2.0, text, Color32::WHITE);
            }
        }
        // A light runs along a line: it is being done, who knows how long.
        let w = (full.width() * 0.22).min(360.0);
        let line = Rect::from_center_size(pos2(full.center().x, full.bottom() - full.height() * 0.14), vec2(w, 4.0));
        p.rect_filled(line, 2.0, Color32::from_white_alpha(34));
        let at = (t * 0.7).fract() * 1.4 - 0.2;
        let (l, r) = ((at - 0.2).max(0.0), (at + 0.2).min(1.0));
        if r > l {
            let run = Rect::from_min_max(
                pos2(line.left() + w * l, line.top()),
                pos2(line.left() + w * r, line.bottom()),
            );
            p.rect_filled(run, 2.0, card::lerp(c1, Color32::WHITE, 0.25));
        }
        p.text(
            line.center_top() - vec2(0.0, 16.0),
            Align2::CENTER_BOTTOM,
            tr("splash_wait"),
            FontId::proportional(18.0),
            Color32::from_gray(215),
        );
        let hints = Rect::from_min_max(pos2(full.left(), full.bottom() - 52.0), full.max);
        widgets::hints(&p, hints.shrink2(vec2(16.0, 10.0)), &[(widgets::Btn::B, tr("splash_hide"))], self.glyphs);
        if self.splash_up() && ui.interact(full, Id::new("splash"), Sense::click()).clicked() {
            self.splash_away();
        }
    }
}
