//! A game page's Events tab: its sessions and its news in one feed, the
//! latest first, in tall cards.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{Align2, Color32, FontId, Id, Painter, Rect, Sense, Ui, pos2, vec2};

use super::events::{clock, day_name, spans, time_of};
use super::game_page::INSIDE;
use super::widgets;
use crate::app::{App, Tab};
use crate::game::Game;
use crate::i18n::{self, tr};
use crate::images::Kind;
use crate::journal::{self, Session, Visit};
use crate::news::{self, Block, News};
use crate::shine::Rarity;

const FILTERS: [&str; 4] = [
    "ev_everything",
    "ev_only_sessions",
    "ev_news",
    "ev_only_updates",
];
const GAP: f32 = 14.0;

/// The news of the game whose page is open, asked for once a visit.
pub struct GameNews {
    appid: u32,
    opened: Instant,
    got: Arc<Mutex<Option<Vec<News>>>>,
}

#[derive(Clone)]
pub enum Entry {
    Session(Visit),
    News(News),
}

impl Entry {
    fn time(&self) -> u64 {
        match self {
            Entry::Session(s) => s.start(),
            Entry::News(n) => n.time,
        }
    }
}

/// Sessions and news together, the latest first; `filter` as in FILTERS.
fn feed(sessions: Vec<Visit>, news: Vec<News>, filter: usize) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    if filter <= 1 {
        out.extend(sessions.into_iter().map(Entry::Session));
    }
    if filter != 1 {
        out.extend(
            news.into_iter()
                .filter(|n| filter != 3 || n.update)
                .map(Entry::News),
        );
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.time()));
    out
}

/// The room for a joined one's line of spans.
fn spans_line(s: &Visit) -> f32 {
    if s.parts.len() > 1 { 26.0 } else { 0.0 }
}

/// How tall a session's card is: its achievements two to a line, up to
/// four lines of them.
fn height(e: &Entry, wide: bool) -> f32 {
    match e {
        Entry::News(_) => 178.0,
        Entry::Session(s) if s.got.is_empty() => 92.0 + spans_line(s),
        Entry::Session(s) => {
            let per = if wide { 2 } else { 1 };
            let lines = s.got.len().div_ceil(per).min(4);
            96.0 + spans_line(s)
                + lines as f32 * 62.0
                + if s.got.len() > lines * per { 24.0 } else { 0.0 }
        }
    }
}

impl App {
    fn sessions_of(&self, key: &str) -> Vec<Session> {
        self.journal
            .lock()
            .map(|j| j.iter().filter(|s| s.key == key).cloned().collect())
            .unwrap_or_default()
    }

    /// The game's news as far as they've come; None while asked for.
    fn news_of_page(&mut self, g: &Game) -> Option<Vec<News>> {
        let Some(appid) = g.info_appid() else {
            return Some(Vec::new());
        };
        let opened = self.game.as_ref()?.opened;
        let stale = self
            .events
            .of_game
            .as_ref()
            .is_none_or(|n| n.appid != appid || n.opened != opened);
        if stale {
            let got: Arc<Mutex<Option<Vec<News>>>> = Default::default();
            let (out, ctx) = (got.clone(), self.ctx.clone());
            let lang = i18n::steam_lang();
            std::thread::spawn(move || {
                let list = news::of(appid, lang);
                if let Ok(mut o) = out.lock() {
                    *o = Some(list);
                }
                ctx.request_repaint();
            });
            self.events.of_game = Some(GameNews { appid, opened, got });
        }
        self.events.of_game.as_ref()?.got.lock().ok()?.clone()
    }

    pub fn game_feed(&mut self, g: &Game) -> Vec<Entry> {
        let news = self.news_of_page(g).unwrap_or_default();
        let visits = journal::visits(&self.sessions_of(&g.key));
        feed(visits, news, self.events.game_filter)
    }

    pub fn next_game_filter(&mut self) {
        self.events.game_filter = (self.events.game_filter + 1) % FILTERS.len();
        if let Some(v) = &mut self.game {
            v.tool_sel = 0;
            v.scroll = 0.0;
        }
    }

    /// A on an entry: the news to read, or what the session earned.
    pub fn game_event_open(&mut self, g: &Game, i: usize) {
        match self.game_feed(g).get(i) {
            Some(Entry::News(n)) => self.read_news(n.clone(), g.title.clone()),
            Some(Entry::Session(s)) if !s.got.is_empty() => {
                let at = self.tabs_of(g).iter().position(|t| *t == Tab::Achievements);
                if let (Some(v), Some(at)) = (&mut self.game, at) {
                    v.tab = Tab::Achievements;
                    v.focus = at + 1;
                    v.scroll = 0.0;
                    v.folded = false;
                }
            }
            _ => {}
        }
    }

    pub fn draw_game_events(&mut self, ui: &mut Ui, body: Rect, g: &Game, scroll: f32) -> f32 {
        let p = ui.painter_at(body.expand2(vec2(8.0, 0.0)));
        let (c1, _) = self.accent;
        let id = ui.id().with("game_events");
        let w = body.width().min(1000.0);
        let mut y = body.top() - scroll;

        // What the journal knows of this game.
        let sessions = self.sessions_of(&g.key);
        let secs: u64 = sessions.iter().map(|s| s.secs).sum();
        let got: usize = sessions.iter().map(|s| s.got.len()).sum();
        let mut summary = format!(
            "{}: {}  ·  {}: {}",
            tr("ev_sessions"),
            sessions.len(),
            tr("ev_in_journal"),
            i18n::duration(secs / 60)
        );
        if got > 0 {
            summary += &format!("  ·  {}: {got}", tr("recap_got"));
        }
        p.text(
            pos2(body.left(), y),
            Align2::LEFT_TOP,
            summary,
            FontId::proportional(18.0),
            Color32::from_gray(220),
        );
        y += 34.0;
        // What to show.
        let mut x = body.left();
        for (i, key) in FILTERS.iter().enumerate() {
            let on = self.events.game_filter == i;
            let galley = p.layout_no_wrap(
                tr(key).to_string(),
                FontId::proportional(15.0),
                if on {
                    Color32::WHITE
                } else {
                    Color32::from_gray(160)
                },
            );
            let r = Rect::from_min_size(pos2(x, y), vec2(galley.size().x + 24.0, 30.0));
            x = r.right() + 8.0;
            if on {
                p.rect_stroke(
                    r,
                    15.0,
                    egui::Stroke::new(1.5, c1),
                    egui::StrokeKind::Inside,
                );
            }
            p.galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
            if body.contains(r.center())
                && ui
                    .interact(r, id.with(("filter", i)), Sense::click())
                    .clicked()
            {
                self.events.game_filter = i;
                if let Some(v) = &mut self.game {
                    v.tool_sel = 0;
                }
            }
        }
        y += 46.0;

        let loading = self.news_of_page(g).is_none();
        let list = self.game_feed(g);
        if list.is_empty() {
            p.text(
                pos2(body.left(), y),
                Align2::LEFT_TOP,
                tr(if loading { "loading" } else { "ev_game_empty" }),
                FontId::proportional(17.0),
                Color32::from_gray(175),
            );
            return y + 40.0 - (body.top() - scroll);
        }
        let wide = w >= 760.0;
        let (inside, sel) = self.game.as_ref().map_or((false, 0), |v| {
            (v.focus == INSIDE, v.tool_sel.min(list.len() - 1))
        });
        // Keep the chosen one in view (after a key, not against the wheel).
        if inside {
            let list_top = y - body.top() + scroll;
            let above: f32 = list[..sel].iter().map(|e| height(e, wide) + GAP).sum();
            let (top, h) = (list_top + above, height(&list[sel], wide));
            if let Some(v) = self.game.as_mut()
                && v.follow
            {
                if sel == 0 {
                    // With the header folded the first one fits under the
                    // summary.
                    v.scroll = 0.0;
                } else if top - 8.0 < v.scroll {
                    v.scroll = top - 8.0;
                } else if top + h + 8.0 > v.scroll + body.height() {
                    v.scroll = (top + h + 8.0 - body.height()).min(top - 8.0);
                }
            }
        }
        let mut clicked = None;
        let ph = crate::shine::phase(self.calm.time);
        let mut moving = false;
        for (i, e) in list.iter().enumerate() {
            let r = Rect::from_min_size(pos2(body.left(), y), vec2(w, height(e, wide)));
            y = r.bottom() + GAP;
            if r.bottom() < body.top() || r.top() > body.bottom() {
                continue;
            }
            match e {
                Entry::News(n) => news_card(&p, r, n, c1),
                Entry::Session(s) => moving |= self.session_card(&p, r, s, wide, ph),
            }
            if inside && i == sel {
                p.rect_stroke(
                    r.expand(4.0),
                    19.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            }
            if ui
                .interact(
                    r.intersect(body),
                    Id::new(("game_event", i)),
                    Sense::click(),
                )
                .clicked()
            {
                clicked = Some(i);
            }
        }
        if moving && self.calm.moving() && ui.input(|i| i.focused) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        let height = y - (body.top() - scroll);
        if let Some(i) = clicked {
            if let Some(v) = &mut self.game {
                v.focus = INSIDE;
                v.tool_sel = i;
            }
            self.game_event_open(g, i);
        }
        height
    }

    /// One session; true when it moves (a grade was reached).
    fn session_card(&mut self, p: &Painter, r: Rect, s: &Visit, wide: bool, ph: f32) -> bool {
        p.rect_filled(r, 16.0, Color32::from_black_alpha(110));
        let tier = s.tier_reached();
        if let Some(t) = tier {
            crate::shine::grade(p, r, 16.0, t, self.cfg.grade_style, ph);
            p.rect_filled(r, 16.0, Color32::from_black_alpha(135));
        }
        let c = pos2(r.left() + 34.0, r.top() + 34.0);
        widgets::icon(p, c, 26.0, widgets::Icon::Clock, Color32::from_gray(200));
        p.text(
            pos2(r.left() + 62.0, r.top() + 14.0),
            Align2::LEFT_TOP,
            format!(
                "{}, {} – {}",
                day_name(s.start()),
                clock(s.start()),
                clock(s.end())
            ),
            FontId::proportional(19.0),
            Color32::WHITE,
        );
        let mut line = format!("{}: {}", tr("recap_played"), time_of(s.secs));
        if s.parts.len() > 1 {
            line += &format!("  ·  {}: {}", tr("ev_sessions"), s.parts.len());
            p.text(
                pos2(r.left() + 62.0, r.top() + 74.0),
                Align2::LEFT_TOP,
                spans(s, if wide { 6 } else { 3 }),
                FontId::proportional(14.0),
                Color32::from_gray(150),
            );
        }
        if !s.got.is_empty() {
            line += &format!("  ·  {}: {}", tr("recap_got"), s.got.len());
        }
        if let Some(t) = tier {
            line += &format!("  ·  {}: {}", tr("tr_new"), tr(t.key()));
        }
        if s.after.total > 0 && !s.got.is_empty() {
            line += &format!("  ·  {} / {}", s.after.got, s.after.total);
        }
        p.text(
            pos2(r.left() + 62.0, r.top() + 46.0),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(16.0),
            Color32::from_gray(190),
        );
        if let Some(t) = tier {
            crate::trophy::mark(p, pos2(r.right() - 48.0, r.top() + 44.0), 52.0, t, 1.0);
        }
        if s.got.is_empty() {
            return tier.is_some();
        }
        let per = if wide { 2 } else { 1 };
        let lines = s.got.len().div_ceil(per).min(4);
        let cw = (r.width() - 36.0 - (per - 1) as f32 * 10.0) / per as f32;
        for (n, a) in s.got.iter().take(lines * per).enumerate() {
            let at = pos2(
                r.left() + 18.0 + (n % per) as f32 * (cw + 10.0),
                r.top() + 84.0 + spans_line(s) + (n / per) as f32 * 62.0,
            );
            let row = Rect::from_min_size(at, vec2(cw, 54.0));
            p.rect_filled(row, 10.0, Color32::from_black_alpha(100));
            let ir = Rect::from_min_size(row.min + vec2(5.0, 5.0), vec2(44.0, 44.0));
            match a
                .icon
                .as_ref()
                .and_then(|i| self.images.get(i, Kind::Fit(128)))
            {
                Some(t) => {
                    p.image(
                        t.handle.id(),
                        ir,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => widgets::icon(
                    p,
                    ir.center(),
                    24.0,
                    widgets::Icon::Trophy,
                    Color32::from_gray(190),
                ),
            }
            let rarity = Rarity::of(a.percent);
            let mut right = row.right() - 12.0;
            if rarity != Rarity::Common {
                p.rect_stroke(
                    ir,
                    5.0,
                    egui::Stroke::new(2.0, rarity.color(0.0)),
                    egui::StrokeKind::Outside,
                );
            }
            if let Some(pc) = a.percent {
                let g = p.text(
                    pos2(right, row.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{pc:.1}%"),
                    FontId::proportional(14.0),
                    if rarity == Rarity::Common {
                        Color32::from_gray(160)
                    } else {
                        rarity.color(0.0)
                    },
                );
                right = g.left() - 10.0;
            }
            let text = p.with_clip_rect(
                Rect::from_min_max(row.min, pos2(right, row.bottom())).intersect(p.clip_rect()),
            );
            text.text(
                pos2(ir.right() + 12.0, row.top() + 7.0),
                Align2::LEFT_TOP,
                &a.name,
                FontId::proportional(16.0),
                Color32::WHITE,
            );
            text.text(
                pos2(ir.right() + 12.0, row.top() + 30.0),
                Align2::LEFT_TOP,
                &a.desc,
                FontId::proportional(13.0),
                Color32::from_gray(165),
            );
        }
        if s.got.len() > lines * per {
            p.text(
                pos2(r.left() + 18.0, r.bottom() - 10.0),
                Align2::LEFT_BOTTOM,
                format!("+{} {}", s.got.len() - lines * per, tr("tr_more")),
                FontId::proportional(15.0),
                Color32::from_gray(190),
            );
        }
        tier.is_some()
    }
}

/// One piece of news: its kind and day, title and first lines.
fn news_card(p: &Painter, r: Rect, n: &News, accent: Color32) {
    p.rect_filled(r, 16.0, Color32::from_black_alpha(110));
    if n.update {
        p.rect_filled(
            Rect::from_min_size(r.min + vec2(0.0, 18.0), vec2(4.0, r.height() - 36.0)),
            2.0,
            accent,
        );
    }
    let left = r.left() + 22.0;
    let tw = r.width() - 44.0;
    let kind = p.text(
        pos2(left, r.top() + 14.0),
        Align2::LEFT_TOP,
        tr(if n.update { "ev_update" } else { "ev_newsitem" }),
        FontId::proportional(14.0),
        if n.update {
            accent
        } else {
            Color32::from_gray(150)
        },
    );
    p.text(
        pos2(kind.right() + 10.0, r.top() + 14.0),
        Align2::LEFT_TOP,
        day_name(n.time),
        FontId::proportional(14.0),
        Color32::from_gray(160),
    );
    let wrapped = |text: String, size: f32, color: Color32, rows: usize| {
        let mut job = egui::text::LayoutJob::simple(text, FontId::proportional(size), color, tw);
        job.wrap.max_rows = rows;
        p.fonts_mut(|f| f.layout_job(job))
    };
    let title = wrapped(n.title.clone(), 21.0, Color32::WHITE, 2);
    let th = title.size().y;
    p.galley(pos2(left, r.top() + 38.0), title, Color32::WHITE);
    // As much of the text as fits under the title.
    let body: Vec<String> = news::blocks(&n.body)
        .into_iter()
        .filter_map(|b| match b {
            Block::Text(t) => Some(t),
            Block::Bullet(t) => Some(format!("• {t}")),
            Block::Head(_) => None,
        })
        .take(8)
        .collect();
    let top = r.top() + 46.0 + th;
    let rows = ((r.bottom() - 10.0 - top) / 21.0).floor().max(0.0) as usize;
    if rows > 0 && !body.is_empty() {
        let g = wrapped(body.join("\n"), 15.0, Color32::from_gray(180), rows);
        p.galley(pos2(left, top), g, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_feed_by_time() {
        let s = |start| Visit {
            parts: vec![(start, start)],
            ..Default::default()
        };
        let n = |time: u64, update| News {
            appid: 1,
            gid: time.to_string(),
            title: String::new(),
            body: String::new(),
            time,
            update,
        };
        let times = |filter| {
            feed(vec![s(30), s(10)], vec![n(40, false), n(20, true)], filter)
                .iter()
                .map(Entry::time)
                .collect::<Vec<_>>()
        };
        assert_eq!(times(0), [40, 30, 20, 10]);
        assert_eq!(times(1), [30, 10]);
        assert_eq!(times(2), [40, 20]);
        assert_eq!(times(3), [20]);
    }
}
