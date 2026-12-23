//! Left alone for some minutes, Lenta shows the games' art and screenshots
//! in turn over the whole screen, with the clock. Not on a battery, not
//! while anything runs or asks; whatever is pressed only sends it away.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Id, LayerId, Order, Rect, Sense, Ui, pos2, vec2};

use super::card;
use crate::app::App;
use crate::game::Art;
use crate::images::Kind;
use crate::store::State;

/// Minutes to choose from.
pub const AFTER: [u32; 5] = [0, 2, 5, 10, 20];
/// Seconds a picture stays, and fades into the next.
const STAY: f32 = 14.0;
const FADE: f32 = 1.8;
/// A picture not there by then is passed by.
const WAIT: f32 = 20.0;
const GO: f32 = 0.3;

#[derive(Clone)]
struct Slide {
    art: Art,
    game: String,
    /// Which one it is, for its place and way.
    n: usize,
    t: f32,
}

pub struct Saver {
    /// Games by key, mixed.
    games: Vec<String>,
    /// What is to come: game, its art (0) or a screenshot.
    at: (usize, usize),
    n: usize,
    now: Option<Slide>,
    was: Option<Slide>,
    next: Option<Art>,
    waited: f32,
    t: f32,
    out: Option<f32>,
}

/// Runs on its battery: one of the machine's own, not a mouse's or a pad's.
pub fn on_battery(dir: &std::path::Path) -> bool {
    let read = |p: &std::path::Path, f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default();
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let p = e.path();
        read(&p, "type").trim() == "Battery" && read(&p, "scope").trim() != "Device" && read(&p, "status").trim() == "Discharging"
    })
}

/// 0…1 and back, soft at both ends.
fn soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl App {
    /// Once a frame: is it time, and what is on.
    pub(crate) fn saver_tick(&mut self, focused: bool, still: Duration) {
        if let Some(s) = &mut self.saver {
            s.t += self.dt;
            if let Some(o) = &mut s.out {
                *o += self.dt;
            }
            if !focused || s.out.is_some_and(|o| o > GO) {
                self.saver = None;
            } else {
                self.saver_turn();
            }
            return;
        }
        if self.cfg.saver == 0 || !focused {
            return;
        }
        let after = Duration::from_secs(self.cfg.saver as u64 * 60);
        if still < after {
            self.ctx.request_repaint_after(after - still + Duration::from_millis(50));
            return;
        }
        let busy = self.modal_open()
            || self.launching.is_some()
            || self.running.lock().is_ok_and(|r| !r.running.is_empty())
            || on_battery(std::path::Path::new("/sys/class/power_supply"));
        if busy {
            // Later, perhaps.
            self.ctx.request_repaint_after(Duration::from_secs(30));
            return;
        }
        self.saver_start();
    }

    pub(crate) fn saver_start(&mut self) {
        let mut games: Vec<(u32, String)> = Vec::new();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        for g in self.games.iter().filter(|g| g.art.hero.is_some()) {
            games.push((crate::net::hash(&format!("{seed}{}", g.key)) as u32, g.key.clone()));
        }
        if games.is_empty() {
            return;
        }
        games.sort();
        self.saver = Some(Saver {
            games: games.into_iter().map(|g| g.1).collect(),
            at: (0, 0),
            n: 0,
            now: None,
            was: None,
            next: None,
            waited: 0.0,
            t: 0.0,
            out: None,
        });
    }

    /// Is it up (and takes what is pressed)?
    pub(crate) fn saver_up(&self) -> bool {
        self.saver.as_ref().is_some_and(|s| s.out.is_none())
    }

    /// Nothing under it is seen.
    pub(crate) fn saver_covers(&self) -> bool {
        self.saver.as_ref().is_some_and(|s| s.out.is_none() && s.t > FADE + 0.2 && s.now.as_ref().is_some_and(|n| n.t > FADE))
    }

    /// How many pictures there have been.
    #[cfg(test)]
    pub(crate) fn saver_n(&self) -> usize {
        self.saver.as_ref().map_or(0, |s| s.n)
    }

    pub(crate) fn saver_away(&mut self) {
        self.last_input = Instant::now();
        if let Some(s) = &mut self.saver {
            s.out.get_or_insert(0.0);
        }
    }

    /// The picture to come: a game's art, then one of its screenshots.
    /// `None`: not known yet; `Some(None)`: it has none.
    fn saver_art(&mut self, game: &str, which: usize) -> Option<Option<Art>> {
        let Some(g) = self.game_by_key(game).cloned() else {
            return Some(None);
        };
        if which == 0 {
            return Some(g.art.hero);
        }
        let Some(id) = g.info_appid() else {
            return Some(None);
        };
        match self.store.details(id) {
            State::Loading => None,
            State::Failed => Some(None),
            // The same one each time: they are kept on the disk.
            State::Ready(d) => Some(d.shots.get(id as usize % d.shots.len().max(1)).map(|s| s.1.clone())),
        }
    }

    fn saver_turn(&mut self) {
        let dt = self.dt;
        let Some(s) = &mut self.saver else { return };
        for x in [&mut s.now, &mut s.was].into_iter().flatten() {
            x.t += dt;
        }
        if s.now.as_ref().is_some_and(|n| n.t > FADE) {
            s.was = None;
        }
        s.waited += dt;
        let (at, next, late) = (s.at, s.next.clone(), s.waited > WAIT + STAY);
        let game = s.games[at.0].clone();
        let step = |s: &mut Saver| {
            s.at = if at.1 == 0 { (at.0, 1) } else { ((at.0 + 1) % s.games.len(), 0) };
            s.next = None;
        };
        let Some(art) = next else {
            match self.saver_art(&game, at.1) {
                Some(Some(a)) => {
                    if let Some(s) = &mut self.saver {
                        s.next = Some(a);
                    }
                }
                Some(None) => self.saver.iter_mut().for_each(step),
                None if late => self.saver.iter_mut().for_each(|s| {
                    s.waited = STAY;
                    step(s);
                }),
                None => {}
            }
            return;
        };
        let ready = self.images.get(&art, Kind::Fit(1920)).is_some();
        let failed = self.images.failed(&art, Kind::Fit(1920));
        let Some(s) = &mut self.saver else { return };
        if failed || (late && !ready) {
            s.waited = s.waited.min(STAY);
            step(s);
        } else if ready && s.now.as_ref().is_none_or(|n| n.t > STAY) {
            s.was = s.now.take();
            s.n += 1;
            s.now = Some(Slide { art, game, n: s.n, t: 0.0 });
            s.waited = 0.0;
            step(s);
        }
    }

    pub(crate) fn draw_saver(&mut self, ui: &mut Ui, full: Rect) {
        let Some(s) = &self.saver else { return };
        let (now, was, t, out) = (s.now.clone(), s.was.clone(), s.t, s.out);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        let mut p = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::new("saver")));
        p.set_clip_rect(full);
        let there = soft(t / FADE) * (1.0 - soft(out.map_or(0.0, |o| o / GO)));
        p.set_opacity(there);
        p.rect_filled(full, 0.0, Color32::BLACK);
        for x in [&was, &now].into_iter().flatten() {
            let Some(tex) = self.images.get(&x.art, Kind::Fit(1920)) else {
                continue;
            };
            // Slowly nearer or further, to one side or the other.
            let k = (x.t / (STAY + FADE * 2.0)).min(1.0);
            let k = if x.n % 2 == 0 { k } else { 1.0 - k };
            let side = if x.n % 4 < 2 { 1.0 } else { -1.0 };
            let uv = card::cover_uv(tex.size, full.size());
            let size = uv.size() / (1.04 + 0.10 * k);
            let room = (uv.size() - size) / 2.0;
            let mid = uv.center() + vec2(room.x * side * (k * 2.0 - 1.0), room.y * (k - 0.5));
            let a = if was.is_some() && Some(x.n) == now.as_ref().map(|n| n.n) { soft(x.t / FADE) } else { 1.0 };
            p.image(tex.handle.id(), full, Rect::from_center_size(mid, size), Color32::WHITE.gamma_multiply(a));
        }
        super::widgets::vgradient(
            &p,
            Rect::from_min_max(pos2(full.left(), full.top() + full.height() * 0.55), full.max),
            Color32::TRANSPARENT,
            Color32::from_black_alpha(190),
        );
        // The clock moves with each picture: nothing burns in.
        let n = now.as_ref().map_or(0, |n| n.n);
        let left = (n / 2) % 2 == 0;
        let (ax, bx, x, other) = if left {
            (Align2::LEFT_BOTTOM, Align2::RIGHT_BOTTOM, full.left() + 56.0, full.right() - 56.0)
        } else {
            (Align2::RIGHT_BOTTOM, Align2::LEFT_BOTTOM, full.right() - 56.0, full.left() + 56.0)
        };
        let y = full.bottom() - 44.0 - (n % 3) as f32 * 12.0;
        let today = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let r = p.text(pos2(x, y), ax, crate::game::date(today), FontId::proportional(20.0), Color32::from_gray(210));
        p.text(pos2(x, r.top() - 2.0), ax, super::home::clock(), FontId::proportional((full.height() * 0.12).min(120.0)), Color32::WHITE);
        if let Some(g) = now.as_ref().and_then(|n| self.game_by_key(&n.game)).cloned() {
            let a = soft(now.as_ref().map_or(0.0, |n| n.t / FADE));
            match g.art.logo.as_ref().and_then(|l| self.images.get(l, Kind::Fit(800))) {
                Some(l) => {
                    let k = (full.height() * 0.11 / l.size.y).min(full.width() * 0.22 / l.size.x);
                    let size = l.size * k;
                    let min = pos2(if left { other - size.x } else { other }, y - size.y);
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    p.image(l.handle.id(), Rect::from_min_size(min, size), uv, Color32::WHITE.gamma_multiply(a));
                }
                None => {
                    p.text(pos2(other, y), bx, &g.title, FontId::proportional(24.0), Color32::from_gray(230).gamma_multiply(a));
                }
            }
        }
        if out.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            ui.interact(full, Id::new("saver"), Sense::click());
            // The mouse too: moved, clicked, turned.
            let touched = ui.input(|i| {
                i.events.iter().any(|e| match e {
                    egui::Event::PointerMoved(_) => i.pointer.delta().length() > 1.0,
                    egui::Event::PointerButton { pressed: true, .. }
                    | egui::Event::Key { pressed: true, .. }
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::Touch { .. } => true,
                    _ => false,
                })
            });
            if touched && t > 0.3 {
                self.saver_away();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_battery() {
        let t = std::env::temp_dir().join(format!("lenta-power-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let put = |n: &str, f: &str, v: &str| {
            std::fs::create_dir_all(t.join(n)).unwrap();
            std::fs::write(t.join(n).join(f), v).unwrap();
        };
        assert!(!on_battery(&t));
        put("AC", "type", "Mains\n");
        // A pad's own is not the machine's.
        put("pad", "type", "Battery\n");
        put("pad", "scope", "Device\n");
        put("pad", "status", "Discharging\n");
        assert!(!on_battery(&t));
        put("BAT0", "type", "Battery\n");
        put("BAT0", "status", "Charging\n");
        assert!(!on_battery(&t));
        put("BAT0", "status", "Discharging\n");
        assert!(on_battery(&t));
        let _ = std::fs::remove_dir_all(&t);
    }
}
