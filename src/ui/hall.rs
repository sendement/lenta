//! The hall of awards: every grade in one place, the games by how far
//! they are, and the rarest achievements earned across them all.

use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

use super::widgets;
use crate::app::{App, Page};
use crate::i18n::tr;
use crate::images::Kind;
use crate::input::Action;
use crate::shine::Rarity;
use crate::sources::steam::Achievement;
use crate::trophy::{Tally, Tier};

/// How many of the rarest are kept.
const KEPT: usize = 60;
const ROW: f32 = 82.0;

/// One earned achievement and its game.
#[derive(Clone)]
pub struct Rare {
    pub key: String,
    pub title: String,
    pub a: Achievement,
}

/// What the gathering thread has so far.
#[derive(Default)]
struct Gathered {
    rare: Vec<Rare>,
    tallies: Vec<(String, Tally)>,
    working: bool,
}

#[derive(Default)]
pub struct Hall {
    got: Arc<Mutex<Gathered>>,
    rare: Vec<Rare>,
    /// Gathered since the page was opened.
    pub fresh: bool,
    /// 0: games, 1: the rarest.
    pub col: usize,
    pub sel: [usize; 2],
    scroll: [f32; 2],
    follow: bool,
}

/// A game in the hall.
struct Line {
    key: String,
    title: String,
    tally: Tally,
}

/// The furthest first; among equals, the one with more earned.
fn order(lines: &mut [Line]) {
    lines.sort_by(|a, b| {
        b.tally
            .share()
            .total_cmp(&a.tally.share())
            .then(b.tally.got.cmp(&a.tally.got))
            .then_with(|| a.title.cmp(&b.title))
    });
}

/// Keep the rarest `KEPT`, the rarest first.
fn keep_rarest(all: &mut Vec<Rare>, more: Vec<Rare>) {
    all.extend(more);
    all.sort_by(|x, y| {
        x.a.percent
            .unwrap_or(100.0)
            .total_cmp(&y.a.percent.unwrap_or(100.0))
            .then(y.a.unlocked.cmp(&x.a.unlocked))
    });
    all.truncate(KEPT);
}

impl App {
    /// The games with something earned, installed or not.
    fn hall_lines(&self) -> Vec<Line> {
        let mut seen = std::collections::HashSet::new();
        let mut v: Vec<Line> = self
            .games
            .iter()
            .chain(&self.steam.more)
            .filter(|g| seen.insert(g.key.clone()))
            .filter_map(|g| {
                let tally = self.store.tally(&g.key).filter(|t| t.got > 0)?;
                Some(Line {
                    key: g.key.clone(),
                    title: g.title.clone(),
                    tally,
                })
            })
            .collect();
        order(&mut v);
        v
    }

    /// Read every game's record (on a thread), once per visit.
    fn gather(&mut self) {
        if self.hall.fresh || self.scanning {
            return;
        }
        let shared = self.hall.got.clone();
        {
            let Ok(mut g) = shared.lock() else { return };
            if g.working {
                return;
            }
            g.working = true;
        }
        self.hall.fresh = true;
        let mut seen = std::collections::HashSet::new();
        let todo: Vec<_> = self
            .games
            .iter()
            .chain(&self.steam.more)
            .filter(|g| seen.insert(g.key.clone()))
            .filter_map(|g| {
                let quick = self.store.loader(g)?;
                Some((g.key.clone(), g.title.clone(), quick, self.store.loader(g)))
            })
            .collect();
        let ctx = self.ctx.clone();
        let first = self.hall.rare.is_empty();
        let _ = std::thread::Builder::new()
            .name("lenta-hall".into())
            .spawn(move || {
                let mut all = Vec::new();
                for (key, title, quick, full) in todo {
                    // The quick read first: most have nothing earned.
                    let Some(list) = quick(false) else { continue };
                    let tally = Tally::of(&list);
                    let list = match full {
                        Some(full) if tally.got > 0 => full(true).unwrap_or(list),
                        _ => list,
                    };
                    let more: Vec<Rare> = list
                        .into_iter()
                        .filter(|a| a.unlocked.is_some())
                        .map(|a| Rare {
                            key: key.clone(),
                            title: title.clone(),
                            a,
                        })
                        .collect();
                    let found = !more.is_empty();
                    keep_rarest(&mut all, more);
                    if let Ok(mut g) = shared.lock() {
                        g.tallies.push((key, tally));
                        // The first time, show them as they come.
                        if first && found {
                            g.rare = all.clone();
                            ctx.request_repaint();
                        }
                    }
                }
                if let Ok(mut g) = shared.lock() {
                    g.rare = all;
                    g.working = false;
                }
                ctx.request_repaint();
            });
    }

    /// Take what the thread found; true while it still works.
    fn hall_take(&mut self) -> bool {
        let Ok(mut g) = self.hall.got.lock() else {
            return false;
        };
        let tallies = std::mem::take(&mut g.tallies);
        if !g.rare.is_empty() || !g.working {
            self.hall.rare = g.rare.clone();
        }
        let working = g.working;
        drop(g);
        self.store.set_tallies(tallies);
        working
    }

    pub fn hall_input(&mut self, a: Action) -> bool {
        let lines = self.hall_lines();
        let n = [lines.len(), self.hall.rare.len()];
        let h = &mut self.hall;
        let c = h.col;
        h.follow = true;
        match a {
            Action::Up => h.sel[c] = h.sel[c].saturating_sub(1),
            Action::Down => h.sel[c] = (h.sel[c] + 1).min(n[c].saturating_sub(1)),
            Action::Left => h.col = 0,
            Action::Right if n[1] > 0 => h.col = 1,
            Action::Accept => {
                let i = h.sel[c].min(n[c].saturating_sub(1));
                let key = if c == 0 {
                    lines.get(i).map(|l| l.key.clone())
                } else {
                    h.rare.get(i).map(|r| r.key.clone())
                };
                if let Some(k) = key {
                    self.open_achievements(k);
                }
            }
            Action::Back => return true,
            _ => {}
        }
        false
    }

    pub fn draw_hall(&mut self, ui: &mut Ui, rect: Rect) {
        self.gather();
        let working = self.hall_take();
        let lines = self.hall_lines();
        let rect = rect.shrink2(vec2(40.0, 0.0));
        let p = ui.painter_at(rect.expand(16.0));
        let (c1, _) = self.accent;
        let ph = crate::shine::phase(self.calm.time);
        p.text(
            rect.left_top() + vec2(0.0, 26.0),
            Align2::LEFT_TOP,
            tr("hall"),
            FontId::proportional(34.0),
            Color32::WHITE,
        );
        // The shelf: how many of each, and all that's earned.
        let count = |t: Tier| lines.iter().filter(|l| l.tally.tier() == Some(t)).count();
        let earned: u32 = lines.iter().map(|l| l.tally.got).sum();
        let total: u32 = lines.iter().map(|l| l.tally.total).sum();
        let top = rect.top() + 82.0;
        let gap = 14.0;
        let tw = ((rect.width() - 4.0 * gap) / 5.0).min(230.0);
        let tiers = [Tier::Platinum, Tier::Gold, Tier::Silver, Tier::Bronze];
        for i in 0..5 {
            let r = Rect::from_min_size(
                pos2(rect.left() + i as f32 * (tw + gap), top),
                vec2(tw, 88.0),
            );
            let n = tiers.get(i).map(|t| count(*t));
            match tiers.get(i) {
                Some(t) if n != Some(0) => {
                    crate::shine::grade(&p, r, 16.0, *t, self.cfg.grade_style, ph)
                }
                _ => {
                    p.rect_filled(r, 16.0, Color32::from_black_alpha(100));
                }
            }
            let mc = pos2(r.left() + 40.0, r.center().y);
            let (num, name) = match tiers.get(i) {
                Some(t) => {
                    let a = if n == Some(0) { 0.35 } else { 1.0 };
                    p.circle_filled(mc, 27.0, Color32::from_black_alpha(100));
                    crate::trophy::mark(&p, mc, 42.0, *t, a);
                    (count(*t).to_string(), tr(t.key()).to_string())
                }
                None => {
                    widgets::icon(&p, mc, 34.0, widgets::Icon::Trophy, c1);
                    (earned.to_string(), format!("{} {total}", tr("hall_of")))
                }
            };
            let cp = p.with_clip_rect(r.shrink2(vec2(6.0, 0.0)));
            cp.text(
                pos2(r.left() + 76.0, r.top() + 14.0),
                Align2::LEFT_TOP,
                num,
                FontId::proportional(32.0),
                Color32::WHITE,
            );
            cp.text(
                pos2(r.left() + 76.0, r.top() + 55.0),
                Align2::LEFT_TOP,
                name,
                FontId::proportional(15.0),
                Color32::from_gray(205),
            );
        }
        let top = top + 88.0 + 26.0;
        if lines.is_empty() {
            p.text(
                pos2(rect.left(), top),
                Align2::LEFT_TOP,
                if working || self.scanning {
                    tr("loading")
                } else {
                    tr("hall_empty")
                },
                FontId::proportional(18.0),
                Color32::from_gray(180),
            );
            return;
        }
        let lw = ((rect.width() - 28.0) * 0.48).floor();
        let cols = [
            Rect::from_min_max(
                pos2(rect.left(), top),
                pos2(rect.left() + lw, rect.bottom()),
            ),
            Rect::from_min_max(pos2(rect.left() + lw + 28.0, top), rect.max),
        ];
        let id = ui.id().with("hall");
        let follow = std::mem::take(&mut self.hall.follow);
        let mut open = None;
        let mut moving = tiers.iter().any(|t| count(*t) > 0);
        for (c, col) in cols.into_iter().enumerate() {
            let n = if c == 0 {
                lines.len()
            } else {
                self.hall.rare.len()
            };
            p.text(
                col.left_top(),
                Align2::LEFT_TOP,
                tr(if c == 0 { "hall_games" } else { "hall_rarest" }),
                FontId::proportional(20.0),
                if self.hall.col == c {
                    c1
                } else {
                    Color32::from_gray(190)
                },
            );
            if c == 1 && working {
                p.text(
                    col.right_top(),
                    Align2::RIGHT_TOP,
                    tr("loading"),
                    FontId::proportional(15.0),
                    Color32::from_gray(140),
                );
            }
            let view = Rect::from_min_max(pos2(col.left(), col.top() + 34.0), col.max);
            let sel = self.hall.sel[c].min(n.saturating_sub(1));
            self.hall.sel[c] = sel;
            let max = (n as f32 * ROW + 8.0 - view.height()).max(0.0);
            let s = &mut self.hall.scroll[c];
            if follow && self.hall.col == c {
                let at = sel as f32 * ROW;
                if at < *s {
                    *s = at;
                } else if at + ROW > *s + view.height() {
                    *s = at + ROW - view.height();
                }
            }
            if crate::touch::over(ui, view) {
                *s -= ui.input(|i| i.smooth_scroll_delta.y);
            }
            *s = s.clamp(0.0, max);
            let scroll = *s;
            let vp = p.with_clip_rect(view.expand2(vec2(14.0, 0.0)));
            // Two lists drawn in one loop: indexes it is.
            #[allow(clippy::needless_range_loop)]
            for i in 0..n {
                let y = view.top() + 6.0 + i as f32 * ROW - scroll;
                let r = Rect::from_min_size(
                    pos2(col.left() + 4.0, y),
                    vec2(col.width() - 8.0, ROW - 10.0),
                );
                if r.bottom() < view.top() || r.top() > view.bottom() {
                    continue;
                }
                let focused = !self.side_focus && self.hall.col == c && sel == i;
                let ir = Rect::from_min_size(r.min + vec2(10.0, 8.0), vec2(56.0, 56.0));
                if c == 0 {
                    let l = &lines[i];
                    vp.rect_filled(r, 14.0, Color32::from_black_alpha(110));
                    match l.tally.tier() {
                        Some(t) => crate::trophy::mark(&vp, ir.center(), 46.0, t, 1.0),
                        None => crate::trophy::mark(&vp, ir.center(), 46.0, Tier::Bronze, 0.22),
                    }
                    let tx = ir.right() + 14.0;
                    vp.with_clip_rect(
                        Rect::from_min_max(r.min, pos2(r.right() - 100.0, r.bottom()))
                            .intersect(view),
                    )
                    .text(
                        pos2(tx, r.top() + 14.0),
                        Align2::LEFT_TOP,
                        &l.title,
                        FontId::proportional(19.0),
                        Color32::WHITE,
                    );
                    vp.text(
                        pos2(r.right() - 16.0, r.top() + 15.0),
                        Align2::RIGHT_TOP,
                        format!("{} / {}", l.tally.got, l.tally.total),
                        FontId::proportional(16.0),
                        Color32::from_gray(205),
                    );
                    let (b1, b2) = l
                        .tally
                        .tier()
                        .map_or((Color32::from_gray(110), Color32::from_gray(160)), |t| {
                            (t.colors().1, t.colors().0)
                        });
                    widgets::bar(
                        &vp,
                        Rect::from_min_max(
                            pos2(tx, r.bottom() - 22.0),
                            pos2(r.right() - 16.0, r.bottom() - 16.0),
                        ),
                        l.tally.share(),
                        b1,
                        b2,
                    );
                } else {
                    let x = &self.hall.rare[i];
                    let rarity = Rarity::of(x.a.percent);
                    let plate = crate::shine::Plate {
                        rect: r,
                        round: 14.0,
                        icon: ir,
                        rarity,
                        style: self.cfg.rarity_style,
                        ph,
                    };
                    moving |= rarity != Rarity::Common;
                    plate.under(&vp);
                    vp.rect_filled(r, 14.0, Color32::from_black_alpha(110));
                    plate.wash(&vp);
                    match x
                        .a
                        .icon
                        .as_ref()
                        .and_then(|a| self.images.get(a, Kind::Fit(128)))
                    {
                        Some(t) => {
                            vp.image(
                                t.handle.id(),
                                ir,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        None => widgets::icon(
                            &vp,
                            ir.center(),
                            28.0,
                            widgets::Icon::Trophy,
                            Color32::from_gray(190),
                        ),
                    }
                    plate.over(&vp);
                    let tx = ir.right() + 14.0;
                    let text = vp.with_clip_rect(
                        Rect::from_min_max(r.min, pos2(r.right() - 76.0, r.bottom()))
                            .intersect(view),
                    );
                    text.text(
                        pos2(tx, r.top() + 14.0),
                        Align2::LEFT_TOP,
                        &x.a.name,
                        FontId::proportional(19.0),
                        Color32::WHITE,
                    );
                    text.text(
                        pos2(tx, r.top() + 42.0),
                        Align2::LEFT_TOP,
                        &x.title,
                        FontId::proportional(15.0),
                        Color32::from_gray(165),
                    );
                    if let Some(pc) = x.a.percent {
                        vp.text(
                            pos2(r.right() - 16.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{pc:.1}%"),
                            FontId::proportional(17.0),
                            if rarity == Rarity::Common {
                                Color32::from_gray(170)
                            } else {
                                rarity.color(ph)
                            },
                        );
                    }
                }
                if focused {
                    vp.rect_stroke(
                        r.expand(4.0),
                        17.0,
                        egui::Stroke::new(2.0, c1),
                        egui::StrokeKind::Inside,
                    );
                }
                let resp = ui.interact(r.intersect(view), id.with((c, i)), Sense::click());
                if resp.clicked() {
                    self.hall.col = c;
                    self.hall.sel[c] = i;
                    open = Some(if c == 0 {
                        lines[i].key.clone()
                    } else {
                        self.hall.rare[i].key.clone()
                    });
                }
            }
        }
        if let Some(k) = open {
            self.open_achievements(k);
        }
        let focused = ui.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && moving && self.calm.moving() && self.page == Page::Trophies {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn furthest_and_rarest_first() {
        let line = |t: &str, got, total| Line {
            key: t.into(),
            title: t.into(),
            tally: Tally { got, total },
        };
        let mut v = [line("a", 1, 10), line("b", 5, 5), line("c", 3, 30)];
        order(&mut v);
        let ids: Vec<&str> = v.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        let rare = |id: &str, percent| Rare {
            key: id.into(),
            title: id.into(),
            a: Achievement {
                id: id.into(),
                name: id.into(),
                desc: String::new(),
                icon: None,
                icon_gray: None,
                hidden: false,
                unlocked: Some(1),
                percent,
            },
        };
        let mut all = vec![rare("x", Some(40.0))];
        keep_rarest(&mut all, vec![rare("y", None), rare("z", Some(0.5))]);
        let ids: Vec<&str> = all.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(ids, ["z", "x", "y"]);
    }
}
