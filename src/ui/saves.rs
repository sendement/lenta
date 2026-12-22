//! Saves through the hub, the user's side: looked at before a start, given
//! after a session, and the game menu's Saves (src/saves.rs does it).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender};

use crate::app::App;
use crate::hub;
use crate::i18n::tr;
use crate::maint::human;
use crate::saves::{self, Before, Book, Candidate, Clock, Copied, KEPT, Saved, UNDO, Version, What};
use crate::ui::choose::Row;

type Later = Box<dyn FnOnce(&mut App) + Send>;

pub struct Saves {
    later: (Sender<Later>, Receiver<Later>),
    /// The game whose saves are looked at before it starts.
    going: Option<String>,
    /// Games whose saves are not known, waiting to be asked about.
    pub ask: VecDeque<(What, Vec<Candidate>)>,
    /// For the thread that copies while a game runs.
    pub clock: Arc<Mutex<Clock>>,
}

/// Minutes between the copies.
pub const EVERY: [u32; 6] = [0, 5, 10, 15, 30, 60];
pub const KEEP: [u32; 5] = [5, 10, 20, 50, 100];

pub fn every_text(m: u32) -> &'static str {
    tr(match m {
        0 => "sv_every_0",
        5 => "sv_every_5",
        10 => "sv_every_10",
        30 => "sv_every_30",
        60 => "sv_every_60",
        _ => "sv_every_15",
    })
}

impl Default for Saves {
    fn default() -> Self {
        Saves { later: crossbeam_channel::unbounded(), going: None, ask: VecDeque::new(), clock: Arc::default() }
    }
}

fn dry() -> bool {
    std::env::var_os("LENTA_DRY_RUN").is_some()
}

/// "home/AppData/Local/G/Saved" as a person reads it.
fn shown(rule: &str) -> String {
    match rule.split_once('/') {
        Some(("home", r)) => r.to_string(),
        Some(("public", r)) => format!("Public/{r}"),
        Some(("programdata", r)) => format!("ProgramData/{r}"),
        Some((_, r)) => format!("{}: {r}", tr("sv_in_game")),
        None => rule.to_string(),
    }
}

fn row_of(v: &Version, now: &str) -> Row {
    let here = if v.device == hub::local().device { tr("sv_this").to_string() } else { v.device_name.clone() };
    let mark = if v.id == now { "   ✓" } else { "" };
    Row::new(
        format!("{}  ·  {here}{mark}", crate::game::date_time(v.written())),
        format!("{}: {}  ·  {}", tr("sv_files"), v.files.len(), human(v.bytes())),
    )
}

fn saved_row(s: &Saved, now: &str) -> Row {
    let mark = if s.v.hash == now { "   ✓" } else { "" };
    let how = match s.v.mark.as_str() {
        _ if s.hub => format!("{}, {}", tr("sv_in_hub"), s.v.device_name),
        KEPT => tr("sv_kept").to_string(),
        UNDO => tr("sv_undo").to_string(),
        _ => tr("sv_auto").to_string(),
    };
    Row::new(
        format!("{}{mark}", crate::game::date_time(s.v.written())),
        format!("{how}  ·  {}: {}  ·  {}", tr("sv_files"), s.v.files.len(), human(s.v.bytes())),
    )
}

impl App {
    /// Do it on a thread, then the rest here.
    pub(super) fn saves_job<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let (tx, ctx) = (self.saves.later.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = job();
            let _ = tx.send(Box::new(move |app: &mut App| then(app, r)));
            ctx.request_repaint();
        });
    }

    /// Every frame.
    pub fn saves_tick(&mut self) {
        if let Ok(mut c) = self.saves.clock.lock() {
            (c.every, c.keep) = (self.cfg.saves_every, self.cfg.saves_keep as usize);
        }
        while let Ok(f) = self.saves.later.1.try_recv() {
            f(self);
        }
        let free = self.launching.is_none()
            && self.saves.going.is_none()
            && self.was_running.is_empty()
            && self.modals.choose.is_none()
            && self.modals.files.is_none()
            && self.confirm.is_none()
            && self.recaps.open.is_none()
            && self.recaps.waiting.is_empty();
        if free && let Some((w, c)) = self.saves.ask.pop_front() {
            self.saves_where(w, c);
        }
    }

    fn saves_what(&self, key: &str) -> Option<What> {
        if !hub::active() {
            return None;
        }
        self.game_by_key(key).and_then(What::of)
    }

    pub fn can_saves(&self, key: &str) -> bool {
        self.game_by_key(key).and_then(What::of).is_some()
    }

    /// The games found, for the thread that copies while one runs (started
    /// the first time).
    pub(crate) fn saves_clock(&self) {
        if dry() {
            return;
        }
        let games = self.games.iter().filter(|g| g.installed && g.source != crate::game::Source::Steam);
        if let Ok(mut c) = self.saves.clock.lock() {
            c.games = games.cloned().collect();
        }
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let running = self.running.clone();
            saves::watch(self.saves.clock.clone(), move || {
                running.lock().map(|s| s.running.clone()).unwrap_or_default()
            });
        });
    }

    /// Before a start: the latest saves in place first. False: nothing to
    /// wait for.
    pub(crate) fn saves_first(&mut self, key: &str) -> bool {
        if self.saves.going.is_some() {
            return true;
        }
        if dry() {
            return false;
        }
        let Some(w) = self.saves_what(key) else {
            return false;
        };
        self.saves.going = Some(key.to_string());
        self.toast(tr("sv_looking"));
        let key = key.to_string();
        self.saves_job(
            move || (saves::before(&w), w),
            move |app, (r, w)| {
                app.saves.going = None;
                app.saves_ready(key, w, r);
            },
        );
        true
    }

    fn saves_ready(&mut self, key: String, w: What, r: Result<Before, String>) {
        match r {
            Ok(Before::Go(from)) => {
                self.play_now(&key);
                if let Some(d) = from {
                    self.toast(format!("{} {d}", tr("sv_taken")));
                }
            }
            Ok(Before::Away(None)) => {
                self.play_now(&key);
                self.toast(tr("sv_away"));
            }
            Ok(Before::Away(Some(whose))) => self.ask(
                tr("sv_away").to_string(),
                vec![format!("{}: {whose}", tr("sv_whose")), tr("sv_whose_note").to_string()],
                tr("sv_play_so"),
                move |app| app.play_now(&key),
            ),
            Ok(Before::Choose { mine, all }) => self.saves_apart(w, mine, all, Some(key)),
            Err(e) => self.ask(
                tr("sv_failed").to_string(),
                vec![e, tr("sv_failed_note").to_string()],
                tr("sv_play_so"),
                move |app| app.play_now(&key),
            ),
        }
    }

    /// Played on two devices apart: which to go on with.
    pub(crate) fn saves_apart(&mut self, w: What, mine: String, mut all: Vec<Version>, then_play: Option<String>) {
        all.reverse();
        let rows = all.iter().map(|v| row_of(v, &mine)).collect();
        let title = format!("{} «{}»", tr("sv_apart"), w.title);
        self.choose(title, tr("sv_apart_note"), rows, move |app, i| {
            let Some(v) = all.get(i) else { return };
            app.saves_take(w, v.id.clone(), then_play);
        });
    }

    fn saves_take(&mut self, w: What, id: String, then_play: Option<String>) {
        self.saves.going = Some(w.id.clone());
        self.saves_job(
            move || saves::choose(&w, &id),
            move |app, r| {
                app.saves.going = None;
                app.store.forget_achievements();
                match (r, then_play) {
                    (Ok(()), Some(k)) => app.play_now(&k),
                    (Ok(()), None) => app.toast(tr("sv_put")),
                    (Err(e), _) => app.toast(e),
                }
            },
        );
    }

    /// A session is over: its saves to the hub; where they are asked once.
    pub(crate) fn saves_after(&mut self, key: &str, start: u64) {
        if dry() {
            return;
        }
        let Some(w) = self.saves_what(key) else { return };
        self.saves_job(
            move || {
                // What was closed may still be writing.
                std::thread::sleep(std::time::Duration::from_secs(2));
                let r = saves::after(&w);
                let found = if r == Ok(true) { saves::changed(&w, start) } else { Vec::new() };
                (r, found, w)
            },
            |app, (r, found, w)| {
                if let Err(e) = r {
                    eprintln!("lenta: saves of {}: {e}", w.title);
                    app.toast(format!("{}: {e}", tr("sv_not_given")));
                } else if !found.is_empty() {
                    app.saves.ask.push_back((w, found));
                }
            },
        );
    }

    /// Which of the folders has the saves.
    pub(crate) fn saves_where(&mut self, w: What, found: Vec<Candidate>) {
        let mut rows: Vec<Row> = found
            .iter()
            .map(|c| Row::new(shown(&c.rule), format!("{}: {}  ·  {}", tr("sv_files"), c.files, human(c.bytes))))
            .collect();
        if found.len() > 1 {
            rows.push(Row::new(tr("sv_all"), ""));
        }
        let other = rows.len();
        rows.push(Row::new(tr("rl_other"), tr("sv_other_sub")));
        if hub::active() {
            rows.push(Row::new(tr("sv_never"), tr("sv_never_sub")));
        }
        let title = format!("{} «{}»", tr("sv_where"), w.title);
        let note = if found.is_empty() { "" } else { tr("sv_where_note") };
        let was = w.clone();
        self.choose(title, note, rows, move |app, i| {
            if let Some(c) = found.get(i) {
                app.saves_rules(w, vec![c.rule.clone()]);
            } else if i < other {
                app.saves_rules(w, found.into_iter().map(|c| c.rule).collect());
            } else if i == other {
                let start = w.prefix.join("drive_c/users");
                app.pick_folder_in(tr("sv_pick"), Some(start), move |app, dir| match saves::rule_of(&w, &dir) {
                    Some(r) => app.saves_rules(w, vec![r]),
                    None => app.toast(tr("sv_not_there")),
                });
            } else if let Err(e) = saves::set_state(&w, |s| (s.off, s.asked) = (true, true)) {
                app.toast(e);
            }
        });
        // Not now: not asked again by itself, the menu has it.
        self.choose_back(move |app| {
            if let Err(e) = saves::set_state(&was, |s| s.asked = true) {
                app.toast(e);
            }
        });
    }

    fn saves_rules(&mut self, w: What, rules: Vec<String>) {
        let r = saves::set_state(&w, |s| {
            s.rules = rules;
            s.asked = true;
            s.off = false;
        });
        match r {
            Ok(()) if hub::active() => self.saves_now(w),
            Ok(()) => self.saves_copy(w),
            Err(e) => self.toast(e),
        }
    }

    fn saves_now(&mut self, w: What) {
        self.saves.going = Some(w.id.clone());
        self.toast(tr("sv_looking"));
        self.saves_job(
            move || (saves::before(&w), w),
            |app, (r, w)| {
                app.saves.going = None;
                app.store.forget_achievements();
                match r {
                    Ok(Before::Go(Some(d))) => app.toast(format!("{} {d}", tr("sv_taken"))),
                    Ok(Before::Go(None)) => app.toast(tr("sv_done")),
                    Ok(Before::Away(_)) => app.toast(tr("sv_away")),
                    Ok(Before::Choose { mine, all }) => app.saves_apart(w, mine, all, None),
                    Err(e) => app.toast(e),
                }
            },
        );
    }

    /// A copy by hand: never goes by itself.
    fn saves_copy(&mut self, w: What) {
        let keep = self.cfg.saves_keep as usize;
        self.toast(tr("sv_copying"));
        self.saves_job(
            move || saves::copy(&w, KEPT, keep),
            |app, r| {
                app.toast(match r {
                    Ok(Copied::New) => tr("sv_copied").to_string(),
                    Ok(Copied::Same) => tr("sv_copied_same").to_string(),
                    Ok(Copied::Nothing) => tr("sv_nothing").to_string(),
                    Err(e) => e,
                });
            },
        );
    }

    /// The game menu's Saves.
    pub fn saves_menu(&mut self, key: &str) {
        let Some(w) = self.game_by_key(key).and_then(What::of) else { return };
        if self.saves.going.is_some() {
            return;
        }
        let key = key.to_string();
        self.saves_job(move || (saves::book(&w), w), move |app, (b, w)| app.saves_open(&key, w, b));
    }

    pub(crate) fn saves_open(&mut self, key: &str, w: What, b: Book) {
        // Copying is fine while it runs, putting something back isn't.
        let free = !self.is_running(key) && !self.is_starting(key);
        let there = match b.places.as_slice() {
            [] => tr("sv_unknown").to_string(),
            [one] => shown(one),
            [one, rest @ ..] => format!("{}  +{}", shown(one), rest.len()),
        };
        let last = match b.list.first() {
            _ if !free => tr("sv_running").to_string(),
            Some(s) => format!("{}  ·  {}", b.list.len(), saved_row(s, "").title),
            None => tr("sv_no_copies").to_string(),
        };
        let every = match b.st.every {
            Some(m) => every_text(m).to_string(),
            None => format!("{}: {}", tr("sv_as_set"), every_text(self.cfg.saves_every)),
        };
        #[derive(Clone, Copy)]
        enum Do {
            Copy,
            Back,
            Every,
            Where,
            Sync,
            Off,
        }
        let mut rows = vec![
            Row::new(tr("sv_copy"), tr("sv_copy_sub")),
            Row::new(tr("sv_copies"), last),
            Row::new(tr("sv_every"), every),
            Row::new(tr("sv_places"), there),
        ];
        let mut does = vec![Do::Copy, Do::Back, Do::Every, Do::Where];
        rows[0].on = !b.places.is_empty();
        rows[1].on = free && !b.list.is_empty();
        if let Some(hub) = &b.hub {
            let r = match hub {
                Err(e) => e.clone(),
                Ok(()) => tr("sv_sync_sub").to_string(),
            };
            rows.push(Row::new(tr("hub_now"), r));
            rows[4].on = free && hub.is_ok() && !b.st.off;
            rows.push(Row::new(if b.st.off { tr("sv_on") } else { tr("sv_off") }, tr("sv_off_sub")));
            does.extend([Do::Sync, Do::Off]);
        }
        let title = format!("{} «{}»", tr("sv_title"), w.title);
        let key = key.to_string();
        self.choose(title, "", rows, move |app, i| match does[i] {
            Do::Copy => app.saves_copy(w),
            Do::Back => app.saves_list(key, w, b),
            Do::Every => app.saves_every(w),
            Do::Where => {
                // Of the last two weeks.
                let since = crate::progs::now().saturating_sub(14 * 86400);
                app.saves_job(move || (saves::changed(&w, since), w), |app, (c, w)| app.saves_where(w, c));
            }
            Do::Sync => app.saves_now(w),
            Do::Off => {
                if let Err(e) = saves::set_state(&w, |s| s.off = !s.off) {
                    app.toast(e);
                }
            }
        });
    }

    /// How often this game is copied.
    fn saves_every(&mut self, w: What) {
        let mut rows = vec![Row::new(tr("sv_as_set"), every_text(self.cfg.saves_every))];
        rows.extend(EVERY.iter().map(|m| Row::new(every_text(*m), "")));
        self.choose(tr("sv_every"), tr("sv_every_note"), rows, move |app, i| {
            let m = i.checked_sub(1).map(|i| EVERY[i]);
            match saves::set_state(&w, |s| s.every = m) {
                Ok(()) => app.toast(every_text(m.unwrap_or(app.cfg.saves_every))),
                Err(e) => app.toast(e),
            }
        });
    }

    /// The copies there are, here and in the hub.
    pub(crate) fn saves_list(&mut self, key: String, w: What, b: Book) {
        let rows = b.list.iter().map(|s| saved_row(s, &b.now)).collect();
        self.choose(tr("sv_copies"), "", rows, move |app, i| {
            if let Some(s) = b.list.get(i).cloned() {
                app.saves_one(key, w, s);
            }
        });
    }

    pub(crate) fn saves_one(&mut self, key: String, w: What, s: Saved) {
        let mut rows = vec![Row::new(tr("sv_back"), tr("sv_back_sub"))];
        let kept = s.v.mark == KEPT;
        if !s.hub {
            rows.push(Row::new(tr(if kept { "sv_unkeep" } else { "sv_keep" }), tr("sv_keep_sub")));
            rows.push(Row::new(tr("sv_drop"), ""));
        }
        let r = saved_row(&s, "");
        self.choose(r.title, r.sub, rows, move |app, i| {
            if i == 0 {
                app.saves_restore(&key, w, s);
                return;
            }
            app.saves_job(
                move || {
                    let r = if i == 1 { saves::keep_copy(&w, &s, !kept) } else { saves::drop_copy(&w, &s) };
                    (r, saves::book(&w), w)
                },
                move |app, (r, b, w)| {
                    if let Err(e) = r {
                        app.toast(e);
                    } else if !b.list.is_empty() {
                        app.saves_list(key, w, b);
                    }
                },
            );
        });
    }

    fn saves_restore(&mut self, key: &str, w: What, s: Saved) {
        if self.is_running(key) || self.is_starting(key) {
            self.toast(tr("mg_close_game"));
            return;
        }
        if self.saves.going.is_some() || dry() {
            return;
        }
        // Not started meanwhile.
        self.saves.going = Some(w.id.clone());
        let keep = self.cfg.saves_keep as usize;
        self.toast(tr("sv_putting"));
        self.saves_job(
            move || saves::restore(&w, &s, keep),
            |app, r| {
                app.saves.going = None;
                app.toast(r.map_or_else(|e| e, |()| tr("sv_put").to_string()));
            },
        );
    }
}
