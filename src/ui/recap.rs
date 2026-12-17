//! After a game: what was earned while it ran, in a window over Lenta.
//! The sessions come from the journal.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Id, LayerId, Order, Rect, Sense, Ui, pos2, vec2};

use crate::app::{App, Tab};
use crate::i18n::tr;
use crate::images::Kind;
use crate::input::Action;
use crate::journal::Session;
use crate::shine::Rarity;
use crate::ui::widgets;

pub struct Recap {
    pub session: Session,
    pub sel: usize,
    scroll: f32,
    opened: Instant,
}

impl Recap {
    pub fn of(session: Session) -> Recap {
        Recap {
            session,
            sel: 0,
            scroll: 0.0,
            opened: Instant::now(),
        }
    }
}

#[derive(Default)]
pub struct Recaps {
    /// Sessions that earned something, waiting for their turn.
    pub waiting: std::collections::VecDeque<Session>,
    pub open: Option<Recap>,
}

impl App {
    /// Open the next one waiting, when nothing runs.
    pub fn recap_next(&mut self, idle: bool) {
        if self.recaps.open.is_none()
            && idle
            && self.launching.is_none()
            && let Some(s) = self.recaps.waiting.pop_front()
        {
            self.recaps.open = Some(Recap::of(s));
            self.ctx.request_repaint();
        }
    }

    pub fn recap_input(&mut self, a: Action) {
        let Some(r) = &mut self.recaps.open else {
            return;
        };
        match a {
            Action::Up => r.sel = r.sel.saturating_sub(1),
            Action::Down => r.sel = (r.sel + 1).min(r.session.got.len().saturating_sub(1)),
            Action::Accept => {
                let key = r.session.key.clone();
                self.recaps.open = None;
                self.open_achievements(key);
            }
            Action::Back => self.recaps.open = None,
            _ => {}
        }
    }

    /// A game's page on its Achievements tab.
    pub fn open_achievements(&mut self, key: String) {
        if !self.games.iter().any(|g| g.key == key) {
            return;
        }
        self.open_game(key);
        if let Some(v) = &mut self.game {
            v.tab = Tab::Achievements;
        }
    }

    pub fn draw_recap(&mut self, ui: &mut Ui, area: Rect) {
        let Some(r) = &mut self.recaps.open else {
            return;
        };
        let x = &r.session;
        let layer = LayerId::new(Order::Foreground, Id::new("recap"));
        let p = ui.ctx().layer_painter(layer);
        let t = r.opened.elapsed().as_secs_f32();
        let ph = crate::shine::phase(self.calm.time);
        let shown = (t / 0.3).min(1.0);
        p.rect_filled(area, 0.0, Color32::from_black_alpha((205.0 * shown) as u8));
        let (c1, c2) = self.accent;
        let w = 720.0f32.min(area.width() - 40.0);
        const ROW: f32 = 82.0;
        const HEAD: f32 = 150.0;
        const FOOT: f32 = 84.0;
        let fit = (((area.height() - 60.0 - HEAD - FOOT) / ROW).floor()).max(1.0);
        let rows = (x.got.len() as f32).min(fit);
        let card = Rect::from_center_size(
            area.center() + vec2(0.0, 18.0 * (1.0 - shown)),
            vec2(w, HEAD + rows * ROW + FOOT),
        );
        p.rect_filled(card, 22.0, Color32::from_rgb(24, 27, 36));
        let left = card.left() + 32.0;
        let clip = p.with_clip_rect(Rect::from_min_max(
            card.min,
            pos2(card.right() - 32.0, card.bottom()),
        ));
        clip.text(
            pos2(left, card.top() + 24.0),
            Align2::LEFT_TOP,
            &x.title,
            FontId::proportional(26.0),
            Color32::WHITE,
        );
        let played = crate::i18n::duration((x.secs / 60).max(1));
        p.text(
            pos2(left, card.top() + 62.0),
            Align2::LEFT_TOP,
            format!(
                "{}: {played}  ·  {}: {}",
                tr("recap_played"),
                tr("recap_got"),
                x.got.len()
            ),
            FontId::proportional(17.0),
            Color32::from_gray(185),
        );
        // The grade, growing from where it was.
        let k = ((t - 0.35) / 1.1).clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - k).powi(3);
        let share = x.before.share() + (x.after.share() - x.before.share()) * k;
        let mc = pos2(card.right() - 62.0, card.top() + 58.0);
        let tier = if k < 1.0 {
            x.before.tier()
        } else {
            x.after.tier()
        };
        match tier {
            Some(t) => crate::trophy::mark(&p, mc, 54.0, t, 1.0),
            None => crate::trophy::mark(&p, mc, 54.0, crate::trophy::Tier::Bronze, 0.25),
        }
        let bar = Rect::from_min_size(pos2(left, card.top() + 112.0), vec2(w - 64.0 - 110.0, 8.0));
        widgets::bar(&p, bar, share, c1, c2);
        p.text(
            pos2(card.right() - 32.0, bar.center().y),
            Align2::RIGHT_CENTER,
            format!("{} / {}", x.after.got, x.after.total),
            FontId::proportional(17.0),
            Color32::from_gray(215),
        );
        if x.after.tier() > x.before.tier()
            && let Some(t) = x.after.tier()
        {
            p.text(
                pos2(bar.right(), card.top() + 64.0),
                Align2::RIGHT_TOP,
                format!("{}: {}", tr("tr_new"), tr(t.key())),
                FontId::proportional(17.0),
                t.colors().0,
            );
        }
        // The list, the chosen one kept in view.
        let list = Rect::from_min_size(
            pos2(card.left(), card.top() + HEAD - 6.0),
            vec2(w, rows * ROW + 6.0),
        );
        let top = r.sel as f32 * ROW;
        if top < r.scroll {
            r.scroll = top;
        } else if top + ROW > r.scroll + rows * ROW {
            r.scroll = top + ROW - rows * ROW;
        }
        let rows_p = p.with_clip_rect(list);
        let mut clicked = false;
        let recap_sel = r.sel;
        let mut picked = None;
        let child = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(area));
        let _veil = child.interact(area, Id::new("recap_veil"), Sense::click());
        for (i, a) in x.got.iter().enumerate() {
            let y = list.top() + 6.0 + i as f32 * ROW - r.scroll;
            let row = Rect::from_min_size(pos2(left - 8.0, y), vec2(w - 48.0, ROW - 10.0));
            if row.bottom() < list.top() || row.top() > list.bottom() {
                continue;
            }
            // One after another.
            let come = ((t - 0.25 - i as f32 * 0.12) / 0.3).clamp(0.0, 1.0);
            let mut fx = rows_p.clone();
            fx.set_opacity(come);
            let row = row.translate(vec2(24.0 * (1.0 - come).powi(2), 0.0));
            let ir = Rect::from_min_size(row.min + vec2(10.0, 8.0), vec2(56.0, 56.0));
            let rarity = Rarity::of(a.percent);
            let plate = crate::shine::Plate {
                rect: row,
                round: 14.0,
                icon: ir,
                rarity,
                style: self.cfg.rarity_style,
                ph,
            };
            plate.under(&fx);
            fx.rect_filled(row, 14.0, Color32::from_black_alpha(110));
            plate.wash(&fx);
            match a
                .icon
                .as_ref()
                .and_then(|i| self.images.get(i, Kind::Fit(128)))
            {
                Some(tx) => {
                    fx.image(
                        tx.handle.id(),
                        ir,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => widgets::icon(
                    &fx,
                    ir.center(),
                    28.0,
                    widgets::Icon::Trophy,
                    Color32::from_gray(190),
                ),
            }
            plate.over(&fx);
            let tx = ir.right() + 16.0;
            let text = fx.with_clip_rect(
                Rect::from_min_max(row.min, pos2(row.right() - 160.0, row.bottom()))
                    .intersect(list),
            );
            text.text(
                pos2(tx, row.top() + 14.0),
                Align2::LEFT_TOP,
                &a.name,
                FontId::proportional(19.0),
                Color32::WHITE,
            );
            text.text(
                pos2(tx, row.top() + 42.0),
                Align2::LEFT_TOP,
                &a.desc,
                FontId::proportional(15.0),
                Color32::from_gray(175),
            );
            if rarity != Rarity::Common {
                fx.text(
                    pos2(row.right() - 16.0, row.top() + 15.0),
                    Align2::RIGHT_TOP,
                    tr(rarity.key()),
                    FontId::proportional(15.0),
                    rarity.color(ph),
                );
            }
            if let Some(pc) = a.percent {
                fx.text(
                    pos2(row.right() - 16.0, row.top() + 42.0),
                    Align2::RIGHT_TOP,
                    format!("{pc:.1}%"),
                    FontId::proportional(14.0),
                    Color32::from_gray(160),
                );
            }
            if i == recap_sel {
                rows_p.rect_stroke(
                    row.expand(4.0),
                    17.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            }
            if child
                .interact(
                    row.intersect(list),
                    Id::new(("recap_row", i)),
                    Sense::click(),
                )
                .clicked()
            {
                picked = Some(i);
            }
        }
        let bw = 220.0;
        let open = Rect::from_min_size(
            pos2(card.right() - 32.0 - bw, card.bottom() - 66.0),
            vec2(bw, 46.0),
        );
        let close = Rect::from_min_size(open.min - vec2(170.0 + 14.0, 0.0), vec2(170.0, 46.0));
        widgets::gradient_pill(&p, open, 14.0, c1, c2);
        p.rect_filled(close, 14.0, Color32::from_white_alpha(22));
        p.text(
            open.center(),
            Align2::CENTER_CENTER,
            tr("recap_all"),
            FontId::proportional(18.0),
            Color32::WHITE,
        );
        p.text(
            close.center(),
            Align2::CENTER_CENTER,
            tr("recap_close"),
            FontId::proportional(18.0),
            Color32::from_gray(220),
        );
        if let Some(i) = picked {
            r.sel = i;
        }
        // The wheel moves the choice.
        let wheel = child.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0 {
            let max = (x.got.len() as f32 - rows).max(0.0) * ROW;
            r.scroll = (r.scroll - wheel).clamp(0.0, max);
            let first = (r.scroll / ROW).ceil() as usize;
            r.sel = r.sel.clamp(first, first + rows as usize - 1);
        }
        if child
            .interact(open, Id::new("recap_open"), Sense::click())
            .clicked()
        {
            clicked = true;
            self.recap_input(Action::Accept);
        }
        if !clicked
            && child
                .interact(close, Id::new("recap_close"), Sense::click())
                .clicked()
        {
            self.recap_input(Action::Back);
        }
        if t < 0.5 || self.calm.moving() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
}
