//! Events: the diary of sessions, what the days held in figures, and the
//! games' news and patch notes from Steam.

use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, FontId, Id, LayerId, Order, Painter, Rect, Sense, Ui, pos2, vec2};

use super::widgets;
use crate::app::{App, Page};
use crate::i18n::{self, tr};
use crate::images::Kind;
use crate::input::Action;
use crate::journal::{self, Session, Visit};
use crate::news::{self, Block, News};
use crate::trophy::Tier;

const TABS: [&str; 3] = ["ev_diary", "ev_stats", "ev_news"];
/// Days each period of the figures looks back (0: all of it).
const PERIODS: [(i64, &str); 4] = [
    (1, "ev_today"),
    (7, "ev_week"),
    (30, "ev_month"),
    (0, "ev_all"),
];
/// Games asked for news: the latest played.
const NEWS_GAMES: usize = 24;
const NEWS_KEPT: usize = 100;

#[derive(Default)]
struct Gathered {
    news: Vec<News>,
    working: bool,
}

/// A piece of news open over the page.
pub struct Reading {
    news: News,
    game: String,
    blocks: Vec<Block>,
    scroll: f32,
    max: f32,
}

#[derive(Default)]
pub struct Events {
    pub tab: usize,
    pub sel: [usize; 3],
    scroll: [f32; 3],
    follow: bool,
    pub period: usize,
    pub updates_only: bool,
    got: Arc<Mutex<Gathered>>,
    news: Vec<News>,
    /// News asked for since the page was opened.
    pub fresh: bool,
    pub reading: Option<Reading>,
    /// The game page's own tab: what it shows, and its news.
    pub game_filter: usize,
    pub of_game: Option<super::game_events::GameNews>,
}

/// "18:00–18:12, 18:40–18:55"; the earliest left out past `most`.
pub(super) fn spans(v: &Visit, most: usize) -> String {
    let skip = v.parts.len().saturating_sub(most);
    let mut out: Vec<String> = v
        .parts
        .iter()
        .skip(skip)
        .map(|(a, b)| format!("{}–{}", clock(*a), clock(*b)))
        .collect();
    if skip > 0 {
        out.insert(0, format!("+{skip}…"));
    }
    out.join(",  ")
}

/// "18:20".
pub(super) fn clock(t: u64) -> String {
    let full = crate::game::date_time(t);
    full.rsplit(' ').next().unwrap_or_default().to_string()
}

/// "Today", "Yesterday" or the date.
pub(super) fn day_name(t: u64) -> String {
    match journal::local_day(crate::progs::now()) - journal::local_day(t) {
        0 => tr("ev_today").to_string(),
        1 => tr("ev_yesterday").to_string(),
        _ => crate::game::date(t),
    }
}

/// Time as the diary tells it (under a minute is a minute).
pub(super) fn time_of(secs: u64) -> String {
    i18n::duration((secs / 60).max(u64::from(secs > 0)))
}

/// The bars of the chart: (label, seconds), the oldest first. Days for a
/// week or a month, months for all time.
fn bars(all: &[Session], days: i64, today: u64) -> Vec<(String, u64)> {
    let now_day = journal::local_day(today);
    if days > 1 {
        let mut out: Vec<(String, u64)> = (0..days)
            .rev()
            .map(|back| {
                let date = crate::game::date(today.saturating_sub(back as u64 * 86400));
                (date[..5].to_string(), 0)
            })
            .collect();
        for s in all {
            let back = now_day - journal::local_day(s.start);
            if (0..days).contains(&back) {
                out[(days - 1 - back) as usize].1 += s.secs;
            }
        }
        out
    } else {
        // The last twelve months.
        let month = |t: u64| {
            let d = crate::game::date(t);
            let m: i64 = d[3..5].parse().unwrap_or(1);
            let y: i64 = d[6..].parse().unwrap_or(1970);
            y * 12 + m - 1
        };
        let now = month(today);
        let mut out: Vec<(String, u64)> = (0..12)
            .rev()
            .map(|back| {
                let m = now - back;
                (format!("{:02}.{:02}", m % 12 + 1, (m / 12) % 100), 0)
            })
            .collect();
        for s in all {
            let back = now - month(s.start);
            if (0..12).contains(&back) {
                out[(11 - back) as usize].1 += s.secs;
            }
        }
        out
    }
}

fn first_day(period: usize) -> i64 {
    match PERIODS[period % PERIODS.len()].0 {
        0 => i64::MIN,
        d => journal::local_day(crate::progs::now()) - d + 1,
    }
}

impl App {
    /// The sessions (short ones close together as one), the latest first.
    fn diary(&self) -> Vec<Visit> {
        let mut v = self
            .journal
            .lock()
            .map(|j| journal::visits(&j))
            .unwrap_or_default();
        v.truncate(300);
        v
    }

    fn news_shown(&self) -> Vec<News> {
        self.events
            .news
            .iter()
            .filter(|n| n.update || !self.events.updates_only)
            .cloned()
            .collect()
    }

    fn game_of_app(&self, appid: u32) -> Option<&crate::game::Game> {
        self.games.iter().find(|g| g.info_appid() == Some(appid))
    }

    /// Ask for the latest played games' news (on a thread), once a visit.
    fn gather_news(&mut self) {
        if self.events.fresh || self.scanning {
            return;
        }
        let shared = self.events.got.clone();
        {
            let Ok(mut g) = shared.lock() else { return };
            if g.working {
                return;
            }
            g.working = true;
        }
        self.events.fresh = true;
        let journal = self.journal.lock().map(|j| j.clone()).unwrap_or_default();
        let mut games: Vec<(u64, u32)> = self
            .games
            .iter()
            .filter(|g| g.installed)
            .filter_map(|g| {
                let played = journal
                    .iter()
                    .filter(|s| s.key == g.key)
                    .map(|s| s.start)
                    .max()
                    .max(g.last_played)
                    .unwrap_or(0);
                Some((played, g.info_appid()?))
            })
            .collect();
        games.sort_by_key(|g| std::cmp::Reverse(g.0));
        let mut seen = std::collections::HashSet::new();
        games.retain(|g| seen.insert(g.1));
        games.truncate(NEWS_GAMES);
        let ctx = self.ctx.clone();
        let first = self.events.news.is_empty();
        let lang = i18n::steam_lang();
        let _ = std::thread::Builder::new()
            .name("lenta-news".into())
            .spawn(move || {
                let mut all: Vec<News> = Vec::new();
                for (_, appid) in games {
                    all.extend(news::of(appid, lang));
                    all.sort_by_key(|n| std::cmp::Reverse(n.time));
                    all.truncate(NEWS_KEPT);
                    // The first time, show them as they come.
                    if first && let Ok(mut g) = shared.lock() {
                        g.news = all.clone();
                        ctx.request_repaint();
                    }
                }
                if let Ok(mut g) = shared.lock() {
                    g.news = all;
                    g.working = false;
                }
                ctx.request_repaint();
            });
    }

    fn take_news(&mut self) -> bool {
        let Ok(g) = self.events.got.lock() else {
            return false;
        };
        if !g.news.is_empty() || !g.working {
            self.events.news = g.news.clone();
        }
        g.working
    }

    pub(super) fn read_news(&mut self, n: News, game: String) {
        self.events.reading = Some(Reading {
            blocks: news::blocks(&n.body),
            news: n,
            game,
            scroll: 0.0,
            max: 0.0,
        });
    }

    /// How many rows the tab shows.
    fn events_len(&self) -> usize {
        match self.events.tab {
            0 => self.diary().len(),
            1 => self.journal.lock().map_or(0, |j| {
                journal::summary(&j, first_day(self.events.period))
                    .games
                    .len()
            }),
            _ => self.news_shown().len(),
        }
    }

    /// The row's game, or its news.
    fn events_open(&mut self, i: usize) {
        match self.events.tab {
            0 => {
                if let Some(s) = self.diary().get(i) {
                    let key = s.key.clone();
                    if s.got.is_empty() {
                        if self.games.iter().any(|g| g.key == key) {
                            self.open_game(key);
                        }
                    } else {
                        self.open_achievements(key);
                    }
                }
            }
            1 => {
                let key = self.journal.lock().ok().and_then(|j| {
                    journal::summary(&j, first_day(self.events.period))
                        .games
                        .get(i)
                        .map(|g| g.key.clone())
                });
                if let Some(k) = key
                    && self.games.iter().any(|g| g.key == k)
                {
                    self.open_game(k);
                }
            }
            _ => {
                if let Some(n) = self.news_shown().get(i).cloned() {
                    let game = self
                        .game_of_app(n.appid)
                        .map(|g| g.title.clone())
                        .unwrap_or_default();
                    self.read_news(n, game);
                }
            }
        }
    }

    fn events_tab(&mut self, tab: usize) {
        self.events.tab = tab;
        self.events.follow = true;
    }

    pub fn events_input(&mut self, a: Action) -> bool {
        let n = self.events_len();
        let t = self.events.tab;
        self.events.follow = true;
        match a {
            Action::LeftTrigger => self.events_tab((t + 2) % 3),
            Action::RightTrigger => self.events_tab((t + 1) % 3),
            Action::Up => self.events.sel[t] = self.events.sel[t].saturating_sub(1),
            Action::Down => self.events.sel[t] = (self.events.sel[t] + 1).min(n.saturating_sub(1)),
            Action::Select if t == 1 => {
                self.events.period = (self.events.period + 1) % PERIODS.len();
                self.events.sel[1] = 0;
            }
            Action::Select if t == 2 => {
                self.events.updates_only = !self.events.updates_only;
                self.events.sel[2] = 0;
            }
            Action::Accept if n > 0 => self.events_open(self.events.sel[t].min(n - 1)),
            Action::Back => return true,
            _ => {}
        }
        false
    }

    pub fn reading_input(&mut self, a: Action) {
        let Some(r) = &mut self.events.reading else {
            return;
        };
        match a {
            Action::Up => r.scroll = (r.scroll - 90.0).max(0.0),
            Action::Down => r.scroll = (r.scroll + 90.0).min(r.max),
            Action::LeftTrigger => r.scroll = (r.scroll - 450.0).max(0.0),
            Action::RightTrigger => r.scroll = (r.scroll + 450.0).min(r.max),
            Action::Accept => {
                let url = r.news.url();
                match crate::game::run_first(&[vec!["xdg-open".into(), url]]) {
                    Ok(()) => self.toast(tr("ev_opening").to_string()),
                    Err(e) => self.toast(e),
                }
            }
            Action::Back => self.events.reading = None,
            _ => {}
        }
    }

    pub fn events_hints(&self) -> Vec<(widgets::Btn, &'static str)> {
        use widgets::Btn;
        let mut v = vec![(Btn::A, tr("open")), (Btn::LT, tr("ev_tabs"))];
        match self.events.tab {
            1 => v.push((Btn::X, tr("ev_period"))),
            2 => v.push((
                Btn::X,
                tr(if self.events.updates_only {
                    "ev_show_all"
                } else {
                    "ev_show_updates"
                }),
            )),
            _ => {}
        }
        v.push((Btn::B, tr("back")));
        v
    }

    /// Keep row `sel` (its top at `top`, `h` high) in view and take the
    /// wheel: how far the list is scrolled.
    fn events_scroll(&mut self, ui: &Ui, view: Rect, total: f32, at: Option<(f32, f32)>) -> f32 {
        let t = self.events.tab;
        let follow = std::mem::take(&mut self.events.follow);
        let s = &mut self.events.scroll[t];
        if follow && let Some((top, h)) = at {
            if top < *s {
                // A day's heading above the first stays in sight.
                *s = (top - 46.0).max(0.0);
            } else if top + h > *s + view.height() {
                *s = top + h - view.height();
            }
        }
        if ui.rect_contains_pointer(view) {
            *s -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        *s = s.clamp(0.0, (total - view.height()).max(0.0));
        *s
    }

    /// A small picture of the game: its icon, else its cover.
    fn events_art(&mut self, p: &Painter, r: Rect, key: &str) {
        let art = self
            .games
            .iter()
            .chain(&self.steam.more)
            .find(|g| g.key == key)
            .and_then(|g| {
                g.art
                    .portrait
                    .clone()
                    .or_else(|| g.art.portrait_alt.clone())
                    .or_else(|| g.art.icon.clone())
            });
        match art.and_then(|a| self.images.get(&a, Kind::Fit(128))) {
            Some(t) => {
                // Fill the height or width, the rest cut off.
                let s = t.handle.size_vec2();
                let k = (r.width() / s.x).max(r.height() / s.y);
                let uv = vec2(r.width() / (s.x * k), r.height() / (s.y * k));
                p.image(
                    t.handle.id(),
                    r,
                    Rect::from_center_size(pos2(0.5, 0.5), uv),
                    Color32::WHITE,
                );
            }
            None => {
                p.rect_filled(r, 8.0, Color32::from_white_alpha(16));
                widgets::icon(
                    p,
                    r.center(),
                    r.width() * 0.5,
                    widgets::Icon::Play,
                    Color32::from_gray(150),
                );
            }
        }
    }

    pub fn draw_events(&mut self, ui: &mut Ui, rect: Rect) {
        let rect = rect.shrink2(vec2(40.0, 0.0));
        let p = ui.painter_at(rect.expand(16.0));
        let (c1, _) = self.accent;
        let id = ui.id().with("events");
        p.text(
            rect.left_top() + vec2(0.0, 26.0),
            Align2::LEFT_TOP,
            tr("events"),
            FontId::proportional(34.0),
            Color32::WHITE,
        );
        // The tabs.
        let mut x = rect.left();
        let y = rect.top() + 80.0;
        for (i, key) in TABS.iter().enumerate() {
            let g = p.layout_no_wrap(
                tr(key).to_string(),
                FontId::proportional(18.0),
                if self.events.tab == i {
                    Color32::WHITE
                } else {
                    Color32::from_gray(170)
                },
            );
            let r = Rect::from_min_size(pos2(x, y), vec2(g.size().x + 36.0, 40.0));
            x = r.right() + 10.0;
            if self.events.tab == i {
                p.rect_filled(r, 20.0, c1.gamma_multiply(0.55));
            } else {
                p.rect_filled(r, 20.0, Color32::from_white_alpha(14));
            }
            p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            if ui
                .interact(r, id.with(("tab", i)), Sense::click())
                .clicked()
            {
                self.events_tab(i);
            }
        }
        // One column, however wide the screen.
        let body = Rect::from_min_max(
            pos2(rect.left(), y + 58.0),
            pos2(rect.left() + rect.width().min(1100.0), rect.bottom()),
        );
        match self.events.tab {
            0 => self.draw_diary(ui, body),
            1 => self.draw_stats(ui, body),
            _ => self.draw_news(ui, body),
        }
    }

    fn draw_diary(&mut self, ui: &mut Ui, view: Rect) {
        const ROW: f32 = 92.0;
        /// More for the line of a joined one's spans.
        const SPANS: f32 = 26.0;
        const DAY: f32 = 46.0;
        let p = ui.painter_at(view.expand2(vec2(16.0, 0.0)));
        let list = self.diary();
        if list.is_empty() {
            empty(&p, view, tr("ev_diary_empty"));
            return;
        }
        let (c1, _) = self.accent;
        let sel = self.events.sel[0].min(list.len() - 1);
        self.events.sel[0] = sel;
        // Where each row is, with a heading before a new day's first.
        let mut y = 0.0;
        let mut rows = Vec::with_capacity(list.len());
        let mut day = None;
        for s in &list {
            let d = journal::local_day(s.start());
            let head = (day != Some(d)).then(|| {
                let at = y;
                y += DAY;
                at
            });
            day = Some(d);
            let h = if s.parts.len() > 1 { ROW + SPANS } else { ROW };
            rows.push((head, y, h));
            y += h;
        }
        let scroll = self.events_scroll(ui, view, y + 8.0, Some((rows[sel].1, rows[sel].2)));
        let id = ui.id().with("diary");
        let mut open = None;
        let w = view.width();
        for (i, (s, (head, top, high))) in list.iter().zip(rows).enumerate() {
            if let Some(h) = head {
                let at = view.top() + h - scroll;
                if at > view.top() - DAY && at < view.bottom() {
                    // That day's whole time beside it.
                    let d = journal::local_day(s.start());
                    let secs: u64 = list
                        .iter()
                        .filter(|x| journal::local_day(x.start()) == d)
                        .map(|x| x.secs)
                        .sum();
                    p.text(
                        pos2(view.left(), at + 14.0),
                        Align2::LEFT_TOP,
                        day_name(s.start()),
                        FontId::proportional(20.0),
                        Color32::WHITE,
                    );
                    p.text(
                        pos2(view.left() + w - 8.0, at + 16.0),
                        Align2::RIGHT_TOP,
                        time_of(secs),
                        FontId::proportional(16.0),
                        Color32::from_gray(160),
                    );
                }
            }
            let r = Rect::from_min_size(
                pos2(view.left() + 4.0, view.top() + top - scroll + 4.0),
                vec2(w - 8.0, high - 12.0),
            );
            if r.bottom() < view.top() || r.top() > view.bottom() {
                continue;
            }
            p.rect_filled(r, 14.0, Color32::from_black_alpha(110));
            if let Some(t) = s.tier_reached() {
                let ph = crate::shine::phase(ui.input(|i| i.time));
                crate::shine::grade(&p, r, 14.0, t, self.cfg.grade_style, ph);
                p.rect_filled(r, 14.0, Color32::from_black_alpha(130));
            }
            let art = Rect::from_min_size(r.min + vec2(10.0, 8.0), vec2(44.0, 64.0));
            self.events_art(&p, art, &s.key);
            let tx = art.right() + 16.0;
            // The achievements at the right: their icons, then the grade.
            let shown = s.got.len().min(if w < 800.0 { 3 } else { 6 });
            let mut right = r.right() - 14.0;
            if let Some(t) = s.tier_reached() {
                crate::trophy::mark(&p, pos2(right - 22.0, r.center().y), 42.0, t, 1.0);
                right -= 56.0;
            }
            if s.got.len() > shown {
                let g = p.layout_no_wrap(
                    format!("+{}", s.got.len() - shown),
                    FontId::proportional(17.0),
                    Color32::from_gray(200),
                );
                right -= g.size().x;
                p.galley(
                    pos2(right, r.center().y - g.size().y / 2.0),
                    g,
                    Color32::WHITE,
                );
                right -= 10.0;
            }
            for a in s.got.iter().take(shown).rev() {
                let ir =
                    Rect::from_min_size(pos2(right - 44.0, r.center().y - 22.0), vec2(44.0, 44.0));
                right -= 52.0;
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
                        &p,
                        ir.center(),
                        24.0,
                        widgets::Icon::Trophy,
                        Color32::from_gray(190),
                    ),
                }
                let rarity = crate::shine::Rarity::of(a.percent);
                if rarity != crate::shine::Rarity::Common {
                    p.rect_stroke(
                        ir,
                        5.0,
                        egui::Stroke::new(2.0, rarity.color(0.0)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
            let text = p.with_clip_rect(
                Rect::from_min_max(r.min, pos2(right - 6.0, r.bottom())).intersect(view),
            );
            text.text(
                pos2(tx, r.top() + 15.0),
                Align2::LEFT_TOP,
                &s.title,
                FontId::proportional(20.0),
                Color32::WHITE,
            );
            let mut line = format!(
                "{} – {}  ·  {}",
                clock(s.start()),
                clock(s.end()),
                time_of(s.secs)
            );
            if s.parts.len() > 1 {
                line += &format!("  ·  {}: {}", tr("ev_sessions"), s.parts.len());
                text.text(
                    pos2(tx, r.top() + 72.0),
                    Align2::LEFT_TOP,
                    spans(s, if w < 800.0 { 3 } else { 6 }),
                    FontId::proportional(14.0),
                    Color32::from_gray(150),
                );
            }
            if !s.got.is_empty() {
                line += &format!("  ·  {}: {}", tr("recap_got"), s.got.len());
            }
            if let Some(t) = s.tier_reached() {
                line += &format!("  ·  {}: {}", tr("tr_new"), tr(t.key()));
            }
            text.text(
                pos2(tx, r.top() + 46.0),
                Align2::LEFT_TOP,
                line,
                FontId::proportional(15.0),
                Color32::from_gray(185),
            );
            if !self.side_focus && i == sel {
                p.rect_stroke(
                    r.expand(4.0),
                    17.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            }
            if ui
                .interact(r.intersect(view), id.with(i), Sense::click())
                .clicked()
            {
                open = Some(i);
            }
        }
        if let Some(i) = open {
            self.events.sel[0] = i;
            self.events_open(i);
        }
    }

    fn draw_stats(&mut self, ui: &mut Ui, area: Rect) {
        let p = ui.painter_at(area.expand2(vec2(16.0, 0.0)));
        let (c1, c2) = self.accent;
        let id = ui.id().with("stats");
        let all = self.journal.lock().map(|j| j.clone()).unwrap_or_default();
        // The period.
        let mut x = area.left();
        for (i, (_, key)) in PERIODS.iter().enumerate() {
            let on = self.events.period == i;
            let g = p.layout_no_wrap(
                tr(key).to_string(),
                FontId::proportional(16.0),
                if on {
                    Color32::WHITE
                } else {
                    Color32::from_gray(160)
                },
            );
            let r = Rect::from_min_size(pos2(x, area.top()), vec2(g.size().x + 24.0, 32.0));
            x = r.right() + 8.0;
            if on {
                p.rect_stroke(
                    r,
                    16.0,
                    egui::Stroke::new(1.5, c1),
                    egui::StrokeKind::Inside,
                );
            }
            p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            if ui
                .interact(r, id.with(("period", i)), Sense::click())
                .clicked()
            {
                self.events.period = i;
                self.events.sel[1] = 0;
            }
        }
        let sum = journal::summary(&all, first_day(self.events.period));
        let top = area.top() + 46.0;
        let gap = 14.0;
        let tw = ((area.width() - 3.0 * gap) / 4.0).min(250.0);
        let tile = |i: usize| {
            Rect::from_min_size(
                pos2(area.left() + i as f32 * (tw + gap), top),
                vec2(tw, 84.0),
            )
        };
        let figures = [
            (i18n::duration(sum.secs / 60), tr("ev_time")),
            (sum.sessions.to_string(), tr("ev_sessions")),
            (sum.games.len().to_string(), tr("ev_games")),
            (sum.got.to_string(), tr("achievements")),
        ];
        for (i, (n, what)) in figures.into_iter().enumerate() {
            let r = tile(i);
            p.rect_filled(r, 16.0, Color32::from_black_alpha(100));
            let c = p.with_clip_rect(r.shrink2(vec2(8.0, 0.0)));
            c.text(
                r.left_top() + vec2(18.0, 12.0),
                Align2::LEFT_TOP,
                n,
                FontId::proportional(30.0),
                Color32::WHITE,
            );
            c.text(
                r.left_top() + vec2(18.0, 54.0),
                Align2::LEFT_TOP,
                what,
                FontId::proportional(15.0),
                Color32::from_gray(175),
            );
        }
        let mut y = top + 84.0 + 18.0;
        // Grades reached in the period.
        if sum.tiers.iter().any(|n| *n > 0) {
            let label = p.text(
                pos2(area.left(), y + 16.0),
                Align2::LEFT_CENTER,
                tr("ev_grades"),
                FontId::proportional(16.0),
                Color32::from_gray(190),
            );
            let mut x = label.right() + 16.0;
            for t in [Tier::Platinum, Tier::Gold, Tier::Silver, Tier::Bronze] {
                let n = sum.tiers[t as usize];
                if n == 0 {
                    continue;
                }
                crate::trophy::mark(&p, pos2(x + 16.0, y + 16.0), 32.0, t, 1.0);
                let g = p.text(
                    pos2(x + 38.0, y + 16.0),
                    Align2::LEFT_CENTER,
                    format!("{} × {n}", tr(t.key())),
                    FontId::proportional(16.0),
                    Color32::WHITE,
                );
                x = g.right() + 22.0;
            }
            y += 44.0;
        }
        // The time by day (or month), when there's room and more than one.
        let days = PERIODS[self.events.period].0;
        if days != 1 && sum.secs > 0 && area.bottom() - y > 300.0 {
            let chart = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 150.0));
            p.rect_filled(chart, 16.0, Color32::from_black_alpha(70));
            let bars = bars(&all, days, crate::progs::now());
            let most = bars.iter().map(|b| b.1).max().unwrap_or(0).max(1);
            let inner = chart.shrink2(vec2(16.0, 12.0));
            let slot = inner.width() / bars.len() as f32;
            let bw = (slot * 0.62).min(46.0);
            let (low, high) = (inner.bottom() - 20.0, inner.top() + 20.0);
            let every = (52.0 / slot).ceil().max(1.0) as usize;
            for (i, (label, secs)) in bars.iter().enumerate() {
                let cx = inner.left() + slot * (i as f32 + 0.5);
                let h = (low - high) * *secs as f32 / most as f32;
                let r = Rect::from_min_max(
                    pos2(cx - bw / 2.0, low - h.max(2.0)),
                    pos2(cx + bw / 2.0, low),
                );
                if *secs > 0 {
                    widgets::gradient_rect(&p, r, c1, c2);
                } else {
                    p.rect_filled(r, 1.0, Color32::from_white_alpha(25));
                }
                if *secs == most {
                    p.text(
                        pos2(cx, r.top() - 3.0),
                        Align2::CENTER_BOTTOM,
                        time_of(*secs),
                        FontId::proportional(13.0),
                        Color32::from_gray(220),
                    );
                }
                // Labels counted back from today, so it always has one.
                if (bars.len() - 1 - i).is_multiple_of(every) {
                    p.text(
                        pos2(cx, inner.bottom()),
                        Align2::CENTER_BOTTOM,
                        label,
                        FontId::proportional(12.0),
                        Color32::from_gray(150),
                    );
                }
            }
            y += 166.0;
        }
        let view = Rect::from_min_max(pos2(area.left(), y), area.max);
        if sum.games.is_empty() {
            empty(&p, view, tr("ev_stats_empty"));
            return;
        }
        const ROW: f32 = 62.0;
        let sel = self.events.sel[1].min(sum.games.len() - 1);
        self.events.sel[1] = sel;
        let total = sum.games.len() as f32 * ROW + 8.0;
        let scroll = self.events_scroll(ui, view, total, Some((sel as f32 * ROW, ROW + 6.0)));
        let vp = p.with_clip_rect(view.expand2(vec2(16.0, 0.0)));
        let most = sum.games[0].secs.max(1);
        let w = view.width();
        let mut open = None;
        for (i, g) in sum.games.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    view.left() + 4.0,
                    view.top() + 4.0 + i as f32 * ROW - scroll,
                ),
                vec2(w - 8.0, ROW - 8.0),
            );
            if r.bottom() < view.top() || r.top() > view.bottom() {
                continue;
            }
            vp.rect_filled(r, 12.0, Color32::from_black_alpha(110));
            let art = Rect::from_min_size(r.min + vec2(10.0, 5.0), vec2(30.0, 44.0));
            self.events_art(&vp, art, &g.key);
            let tx = art.right() + 14.0;
            let mut what = format!("{}: {}", tr("ev_sessions"), g.sessions);
            if g.got > 0 {
                what += &format!("  ·  {}: {}", tr("achievements"), g.got);
            }
            let line = vp.text(
                pos2(r.right() - 16.0, r.top() + 9.0),
                Align2::RIGHT_TOP,
                format!("{what}  ·  {}", time_of(g.secs)),
                FontId::proportional(15.0),
                Color32::from_gray(200),
            );
            vp.with_clip_rect(
                Rect::from_min_max(r.min, pos2(line.left() - 12.0, r.bottom())).intersect(view),
            )
            .text(
                pos2(tx, r.top() + 7.0),
                Align2::LEFT_TOP,
                &g.title,
                FontId::proportional(18.0),
                Color32::WHITE,
            );
            widgets::bar(
                &vp,
                Rect::from_min_max(
                    pos2(tx, r.bottom() - 15.0),
                    pos2(r.right() - 16.0, r.bottom() - 10.0),
                ),
                g.secs as f32 / most as f32,
                c1,
                c2,
            );
            if !self.side_focus && i == sel {
                vp.rect_stroke(
                    r.expand(4.0),
                    15.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            }
            if ui
                .interact(r.intersect(view), id.with(i), Sense::click())
                .clicked()
            {
                open = Some(i);
            }
        }
        if let Some(i) = open {
            self.events.sel[1] = i;
            self.events_open(i);
        }
    }

    fn draw_news(&mut self, ui: &mut Ui, view: Rect) {
        const ROW: f32 = 104.0;
        self.gather_news();
        let working = self.take_news();
        let p = ui.painter_at(view.expand2(vec2(16.0, 0.0)));
        let list = self.news_shown();
        if list.is_empty() {
            let text = if working || self.scanning {
                tr("loading")
            } else {
                tr("ev_news_empty")
            };
            empty(&p, view, text);
            return;
        }
        if working {
            p.with_clip_rect(view.expand2(vec2(16.0, 60.0))).text(
                pos2(view.right(), view.top() - 40.0),
                Align2::RIGHT_CENTER,
                tr("loading"),
                FontId::proportional(15.0),
                Color32::from_gray(140),
            );
        }
        let (c1, _) = self.accent;
        let sel = self.events.sel[2].min(list.len() - 1);
        self.events.sel[2] = sel;
        let total = list.len() as f32 * ROW + 8.0;
        let scroll = self.events_scroll(ui, view, total, Some((sel as f32 * ROW, ROW + 6.0)));
        let id = ui.id().with("news");
        let w = view.width();
        let mut open = None;
        for (i, n) in list.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    view.left() + 4.0,
                    view.top() + 4.0 + i as f32 * ROW - scroll,
                ),
                vec2(w - 8.0, ROW - 12.0),
            );
            if r.bottom() < view.top() || r.top() > view.bottom() {
                continue;
            }
            p.rect_filled(r, 14.0, Color32::from_black_alpha(110));
            let game = self
                .game_of_app(n.appid)
                .map(|g| (g.key.clone(), g.title.clone()))
                .unwrap_or_default();
            let art = Rect::from_min_size(r.min + vec2(10.0, 8.0), vec2(52.0, 76.0));
            self.events_art(&p, art, &game.0);
            let tx = art.right() + 16.0;
            let text = p.with_clip_rect(
                Rect::from_min_max(r.min, pos2(r.right() - 16.0, r.bottom())).intersect(view),
            );
            let kind = text.text(
                pos2(tx, r.top() + 10.0),
                Align2::LEFT_TOP,
                tr(if n.update { "ev_update" } else { "ev_newsitem" }),
                FontId::proportional(14.0),
                if n.update {
                    c1
                } else {
                    Color32::from_gray(150)
                },
            );
            text.text(
                pos2(kind.right() + 10.0, r.top() + 10.0),
                Align2::LEFT_TOP,
                format!("{}  ·  {}", game.1, day_name(n.time)),
                FontId::proportional(14.0),
                Color32::from_gray(160),
            );
            text.text(
                pos2(tx, r.top() + 31.0),
                Align2::LEFT_TOP,
                &n.title,
                FontId::proportional(19.0),
                Color32::WHITE,
            );
            // The first words of it.
            let first = news::blocks(&n.body).into_iter().find_map(|b| match b {
                Block::Text(t) | Block::Bullet(t) => Some(t),
                Block::Head(_) => None,
            });
            if let Some(f) = first {
                text.text(
                    pos2(tx, r.top() + 62.0),
                    Align2::LEFT_TOP,
                    f,
                    FontId::proportional(15.0),
                    Color32::from_gray(175),
                );
            }
            if !self.side_focus && i == sel {
                p.rect_stroke(
                    r.expand(4.0),
                    17.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            }
            if ui
                .interact(r.intersect(view), id.with(i), Sense::click())
                .clicked()
            {
                open = Some(i);
            }
        }
        if let Some(i) = open {
            self.events.sel[2] = i;
            self.events_open(i);
        }
    }

    pub fn draw_reading(&mut self, ui: &mut Ui, area: Rect) {
        let Some(r) = &mut self.events.reading else {
            return;
        };
        let layer = LayerId::new(Order::Foreground, Id::new("reading"));
        let p = ui.ctx().layer_painter(layer);
        p.rect_filled(area, 0.0, Color32::from_black_alpha(215));
        let (c1, c2) = self.accent;
        let w = 860.0f32.min(area.width() - 40.0);
        let card = Rect::from_center_size(area.center(), vec2(w, area.height() - 60.0));
        p.rect_filled(card, 22.0, Color32::from_rgb(24, 27, 36));
        let tw = w - 64.0;
        let left = card.left() + 32.0;
        let title = p.layout(
            r.news.title.clone(),
            FontId::proportional(25.0),
            Color32::WHITE,
            tw,
        );
        let th = title.size().y;
        p.galley(pos2(left, card.top() + 24.0), title, Color32::WHITE);
        p.text(
            pos2(left, card.top() + 32.0 + th),
            Align2::LEFT_TOP,
            format!("{}  ·  {}", r.game, crate::game::date_time(r.news.time)),
            FontId::proportional(15.0),
            Color32::from_gray(160),
        );
        let view = Rect::from_min_max(
            pos2(card.left(), card.top() + 62.0 + th),
            pos2(card.right(), card.bottom() - 82.0),
        );
        let text = p.with_clip_rect(view);
        let mut y = view.top() + 4.0 - r.scroll;
        for b in &r.blocks {
            let (s, size, color, indent, before) = match b {
                Block::Head(s) => (s, 20.0, Color32::WHITE, 0.0, 12.0),
                Block::Bullet(s) => (s, 16.0, Color32::from_gray(215), 22.0, 0.0),
                Block::Text(s) => (s, 16.0, Color32::from_gray(215), 0.0, 4.0),
            };
            y += before;
            let g = p.layout(s.clone(), FontId::proportional(size), color, tw - indent);
            let h = g.size().y;
            if y + h >= view.top() && y <= view.bottom() {
                if indent > 0.0 {
                    text.circle_filled(pos2(left + 8.0, y + 11.0), 2.5, c1);
                }
                text.galley(pos2(left + indent, y), g, Color32::WHITE);
            }
            y += h + 8.0;
        }
        r.max = (y + r.scroll - view.bottom()).max(0.0);
        // Where in the text this is.
        if r.max > 0.0 {
            let all = r.max + view.height();
            let bar = Rect::from_min_size(
                pos2(
                    card.right() - 12.0,
                    view.top() + view.height() * r.scroll / all,
                ),
                vec2(4.0, view.height() * view.height() / all),
            );
            p.rect_filled(bar, 2.0, Color32::from_white_alpha(70));
        }
        let child = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(area));
        let _veil = child.interact(area, Id::new("reading_veil"), Sense::click_and_drag());
        let wheel = child.input(|i| i.smooth_scroll_delta.y);
        r.scroll = (r.scroll - wheel).clamp(0.0, r.max);
        let bw = 240.0;
        let open = Rect::from_min_size(
            pos2(card.right() - 32.0 - bw, card.bottom() - 64.0),
            vec2(bw, 46.0),
        );
        let close = Rect::from_min_size(open.min - vec2(170.0 + 14.0, 0.0), vec2(170.0, 46.0));
        widgets::gradient_pill(&p, open, 14.0, c1, c2);
        p.rect_filled(close, 14.0, Color32::from_white_alpha(22));
        p.text(
            open.center(),
            Align2::CENTER_CENTER,
            tr("ev_in_browser"),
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
        let open = child.interact(open, Id::new("reading_open"), Sense::click());
        let close = child.interact(close, Id::new("reading_close"), Sense::click());
        if open.clicked() {
            self.reading_input(Action::Accept);
        } else if close.clicked() {
            self.reading_input(Action::Back);
        }
    }

    /// The diary's grade panels move while the page is in front.
    pub fn events_moving(&self) -> bool {
        self.page == Page::Events
            && self.events.tab == 0
            && self
                .journal
                .lock()
                .is_ok_and(|j| j.iter().rev().take(8).any(|s| s.tier_reached().is_some()))
    }
}

fn empty(p: &Painter, view: Rect, text: &str) {
    p.text(
        view.left_top() + vec2(0.0, 8.0),
        Align2::LEFT_TOP,
        text,
        FontId::proportional(18.0),
        Color32::from_gray(180),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_bars() {
        let at = |start, secs| Session {
            start,
            secs,
            ..Default::default()
        };
        // Noons, so the local zone keeps the days.
        let today = 20000 * 86400 + 12 * 3600;
        let all = [
            at(today, 60),
            at(today - 86400, 30),
            at(today - 40 * 86400, 5),
        ];
        let week = bars(&all, 7, today);
        assert_eq!(week.len(), 7);
        assert_eq!((week[6].1, week[5].1), (60, 30));
        assert_eq!(week.iter().map(|b| b.1).sum::<u64>(), 90);
        let months = bars(&all, 0, today);
        assert_eq!(months.len(), 12);
        assert_eq!(months.iter().map(|b| b.1).sum::<u64>(), 95);
    }
}
