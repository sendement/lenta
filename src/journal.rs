//! The journal of what was played: every session of every game, with its
//! time and what was earned in it. Kept on a thread of its own (a game is
//! in front, Lenta may not be drawing), saved as it goes, so closing Lenta
//! mid-game keeps the time so far. It is also where Lenta's own games get
//! their play time from.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::game::Art;
use crate::sources::steam::Achievement;
use crate::store::Want;
use crate::trophy::{Tally, Tier};

/// One achievement earned in a session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Got {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub icon: Option<Art>,
    pub percent: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub key: String,
    pub title: String,
    pub appid: Option<u32>,
    /// Unix seconds.
    pub start: u64,
    /// When it was last seen running (0: start and its time).
    pub end: u64,
    /// Time it ran (sleep and Lenta's absence not counted).
    pub secs: u64,
    /// The rarest first.
    pub got: Vec<Got>,
    pub before: Tally,
    pub after: Tally,
    /// Who played (hub.rs); empty: before there were profiles.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub profile: String,
}

impl Session {
    pub fn end(&self) -> u64 {
        if self.end > self.start {
            self.end
        } else {
            self.start + self.secs
        }
    }

    /// The grade this session reached, when it's a new one.
    pub fn tier_reached(&self) -> Option<Tier> {
        self.after
            .tier()
            .filter(|_| self.after.tier() > self.before.tier())
    }
}

/// What the journal needs to know of a game.
#[derive(Clone, Serialize, Deserialize)]
pub struct Info {
    pub title: String,
    pub appid: Option<u32>,
    /// Where its achievements are read from, if it has any.
    pub want: Option<Want>,
}

pub type Games = Arc<Mutex<HashMap<String, Info>>>;
pub type Shared = Arc<Mutex<Vec<Session>>>;

/// A session going on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Open {
    start: u64,
    secs: u64,
    seen: u64,
    /// What was earned before it began.
    before: Option<HashSet<String>>,
    /// From a checkpoint of an earlier run of Lenta.
    #[serde(skip)]
    stale: bool,
}

/// Not running for this long: the game was closed (launchers and
/// restarts blink).
const GONE: u64 = 6;
/// A longer step between two looks is sleep or a stall: not counted.
const STEP: u64 = 15;
/// A checkpoint older than this is a session of its own, over.
const RESUME: u64 = 120;
/// Shorter than this with nothing earned: not a session.
const SHORT: u64 = 10;

#[derive(Default)]
struct Tracker {
    open: HashMap<String, Open>,
}

impl Tracker {
    /// One look at what runs at `now`: the games that started, and the
    /// sessions that are over. With `settled` false (just started, what
    /// runs isn't known yet) nothing is closed for not running.
    fn tick(
        &mut self,
        running: &HashSet<String>,
        now: u64,
        settled: bool,
    ) -> (Vec<String>, Vec<(String, Open)>) {
        let mut over = Vec::new();
        // Checkpoints too old to be this run of the game.
        let old: Vec<String> = self
            .open
            .iter()
            .filter(|(_, o)| o.stale && now.saturating_sub(o.seen) > RESUME)
            .map(|(k, _)| k.clone())
            .collect();
        for k in old {
            if let Some(o) = self.open.remove(&k) {
                over.push((k, o));
            }
        }
        let mut started = Vec::new();
        for k in running {
            match self.open.get_mut(k) {
                Some(o) => {
                    let step = now.saturating_sub(o.seen);
                    if step <= STEP {
                        o.secs += step;
                    }
                    o.seen = now;
                    o.stale = false;
                }
                None => {
                    self.open.insert(
                        k.clone(),
                        Open {
                            start: now,
                            seen: now,
                            ..Default::default()
                        },
                    );
                    started.push(k.clone());
                }
            }
        }
        if settled {
            let gone: Vec<String> = self
                .open
                .iter()
                .filter(|(k, o)| !running.contains(*k) && now.saturating_sub(o.seen) >= GONE)
                .map(|(k, _)| k.clone())
                .collect();
            for k in gone {
                if let Some(o) = self.open.remove(&k) {
                    over.push((k, o));
                }
            }
        }
        (started, over)
    }
}

/// The ones of `list` earned in a session that began at `start` (unix
/// seconds): by their time, or by not being in what was had then (some
/// emulators keep no time). The rarest first.
pub fn earned_since(
    list: &[Achievement],
    before: Option<&HashSet<String>>,
    start: u64,
) -> Vec<Got> {
    let mut got: Vec<Got> = list
        .iter()
        .filter(|a| {
            a.unlocked.is_some_and(|t| {
                t >= start.saturating_sub(5) || before.is_some_and(|b| !b.contains(&a.id))
            })
        })
        .map(|a| Got {
            id: a.id.clone(),
            name: a.name.clone(),
            desc: a.desc.clone(),
            icon: a.icon.clone(),
            percent: a.percent,
        })
        .collect();
    got.sort_by(|a, b| {
        a.percent
            .unwrap_or(100.0)
            .total_cmp(&b.percent.unwrap_or(100.0))
    });
    got
}

fn file() -> PathBuf {
    crate::progs::data_dir().join("journal.json")
}

fn open_file() -> PathBuf {
    crate::progs::data_dir().join("journal-open.json")
}

/// The journal as kept on disk. One that can't be read is set aside, not
/// written over.
pub fn load() -> Vec<Session> {
    let Ok(b) = std::fs::read(file()) else {
        return Vec::new();
    };
    match serde_json::from_slice(&b) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("lenta: journal: {e}");
            if std::env::var_os("LENTA_DRY_RUN").is_none() {
                let _ = std::fs::rename(file(), file().with_extension("json.bad"));
            }
            Vec::new()
        }
    }
}

fn write<T: Serialize>(path: PathBuf, v: &T) {
    // Tests read the user's journal but never change it.
    if std::env::var_os("LENTA_DRY_RUN").is_some() {
        return;
    }
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(b) = serde_json::to_vec(v) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

/// Minutes and sessions of one game, all time.
pub fn played(all: &[Session], key: &str) -> (u64, usize) {
    let mine = all.iter().filter(|s| s.key == key);
    let (secs, n) = mine.fold((0, 0), |(s, n), x| (s + x.secs, n + 1));
    (secs / 60, n)
}

/// A game known by another key from now on.
pub fn rename(all: &Shared, old: &str, new: &str) {
    if let Ok(mut j) = all.lock() {
        let mut any = false;
        for s in j.iter_mut().filter(|s| s.key == old) {
            s.key = new.to_string();
            any = true;
        }
        if any {
            write(file(), &*j);
        }
    }
}

fn unix_now() -> u64 {
    crate::progs::now()
}

/// The session as it ends: what was earned in it, read now.
fn finish(key: String, info: Info, o: Open) -> Option<Session> {
    let mut s = Session {
        key,
        title: info.title,
        appid: info.appid,
        start: o.start,
        end: o.seen,
        secs: o.secs,
        profile: crate::hub::profile(),
        ..Default::default()
    };
    if let Some(list) = info.want.and_then(|w| w.load(true)) {
        s.got = earned_since(&list, o.before.as_ref(), o.start);
        s.after = Tally::of(&list);
        s.before = Tally {
            got: s.after.got.saturating_sub(s.got.len() as u32),
            total: s.after.total,
        };
    }
    (s.secs >= SHORT || !s.got.is_empty()).then_some(s)
}

/// Follow `running` for the games in `games` (kept fresh by the caller);
/// each session that ends goes into `journal` and to `ended`.
pub fn spawn(
    games: Games,
    running: crate::running::Shared,
    journal: Shared,
    ended: impl Fn(Session) + Send + Sync + 'static,
) {
    let ended = Arc::new(ended);
    let _ = std::thread::Builder::new()
        .name("lenta-journal".into())
        .spawn(move || {
            let mut t = Tracker::default();
            if let Ok(b) = std::fs::read(open_file())
                && let Ok(open) = serde_json::from_slice::<HashMap<String, Open>>(&b)
            {
                t.open = open;
                for o in t.open.values_mut() {
                    o.stale = true;
                }
            }
            let (before_tx, before_rx) = std::sync::mpsc::channel::<(String, HashSet<String>)>();
            let mut ready: Option<Instant> = None;
            let mut saved = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let known = games.lock().map(|g| g.clone()).unwrap_or_default();
                // Nothing to say till the games are found.
                if known.is_empty() {
                    continue;
                }
                let since = *ready.get_or_insert_with(Instant::now);
                let on: HashSet<String> = running
                    .lock()
                    .map(|s| s.running.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|k| known.contains_key(k))
                    .collect();
                let (started, over) =
                    t.tick(&on, unix_now(), since.elapsed() > Duration::from_secs(10));
                for (key, list) in before_rx.try_iter() {
                    if let Some(o) = t.open.get_mut(&key) {
                        o.before = Some(list);
                    }
                }
                let changed = !started.is_empty() || !over.is_empty();
                for key in started {
                    let Some(want) = known.get(&key).and_then(|i| i.want.clone()) else {
                        continue;
                    };
                    let tx = before_tx.clone();
                    std::thread::spawn(move || {
                        if let Some(l) = want.load(false) {
                            let had = l
                                .into_iter()
                                .filter(|a| a.unlocked.is_some())
                                .map(|a| a.id)
                                .collect();
                            let _ = tx.send((key, had));
                        }
                    });
                }
                for (key, o) in over {
                    let Some(info) = known.get(&key).cloned() else {
                        continue;
                    };
                    let (journal, ended) = (journal.clone(), ended.clone());
                    std::thread::spawn(move || {
                        let Some(s) = finish(key, info, o) else {
                            return;
                        };
                        if let Ok(mut j) = journal.lock() {
                            j.push(s.clone());
                            j.sort_by_key(|s| s.start);
                            write(file(), &*j);
                        }
                        ended(s);
                    });
                }
                let due = !t.open.is_empty() && saved.elapsed() > Duration::from_secs(20);
                if changed || due {
                    write(open_file(), &t.open);
                    saved = Instant::now();
                }
            }
        });
}

/// A session shorter than this may be joined with another short one…
const SHORT_VISIT: u64 = 3600;
/// …of the same game, begun less than this after it ended.
const JOIN_GAP: u64 = 3600;

/// What the diary shows as one: a session, or several short ones close
/// together (the journal keeps each).
#[derive(Clone, Debug, Default)]
pub struct Visit {
    pub key: String,
    pub title: String,
    /// (start, end) of each session in it, the earliest first.
    pub parts: Vec<(u64, u64)>,
    /// Time played in all of them.
    pub secs: u64,
    /// The last one's own time (what the next is joined by).
    pub last_secs: u64,
    /// Everything earned in them, the rarest first.
    pub got: Vec<Got>,
    pub before: Tally,
    pub after: Tally,
}

impl Visit {
    pub fn start(&self) -> u64 {
        self.parts.first().map_or(0, |p| p.0)
    }

    pub fn end(&self) -> u64 {
        self.parts.last().map_or(0, |p| p.1)
    }

    pub fn tier_reached(&self) -> Option<Tier> {
        self.after
            .tier()
            .filter(|_| self.after.tier() > self.before.tier())
    }

    fn add(&mut self, s: &Session) {
        self.parts.push((s.start, s.end()));
        self.secs += s.secs;
        self.last_secs = s.secs;
        for a in &s.got {
            if !self.got.iter().any(|g| g.id == a.id) {
                self.got.push(a.clone());
            }
        }
        self.got.sort_by(|a, b| {
            a.percent
                .unwrap_or(100.0)
                .total_cmp(&b.percent.unwrap_or(100.0))
        });
        // A session that couldn't read the achievements tells nothing.
        if s.after.total > 0 {
            if self.after.total == 0 {
                self.before = s.before;
            }
            self.after = s.after;
        }
    }
}

/// The journal (earliest first) as visits, the latest first.
pub fn visits(all: &[Session]) -> Vec<Visit> {
    let mut out: Vec<Visit> = Vec::new();
    // Each game's latest visit.
    let mut last: HashMap<&str, usize> = HashMap::new();
    for s in all {
        let joins = last.get(s.key.as_str()).copied().filter(|i| {
            let v = &out[*i];
            v.last_secs < SHORT_VISIT
                && s.secs < SHORT_VISIT
                && s.start.saturating_sub(v.end()) < JOIN_GAP
        });
        match joins {
            Some(i) => out[i].add(s),
            None => {
                let mut v = Visit {
                    key: s.key.clone(),
                    title: s.title.clone(),
                    ..Default::default()
                };
                v.add(s);
                last.insert(&s.key, out.len());
                out.push(v);
            }
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.start()));
    out
}

/// Days since 1970 by the local calendar.
pub fn local_day(t: u64) -> i64 {
    let tt = t as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let off = if unsafe { libc::localtime_r(&tt, &mut tm) }.is_null() {
        0
    } else {
        tm.tm_gmtoff as i64
    };
    (t as i64 + off).div_euclid(86400)
}

/// What a span of days held.
#[derive(Default)]
pub struct Summary {
    pub secs: u64,
    pub sessions: usize,
    pub got: usize,
    /// Grades reached: bronze, silver, gold, platinum.
    pub tiers: [usize; 4],
    /// By game, the most played first: (key, title, sessions, secs, got).
    pub games: Vec<PerGame>,
}

#[derive(Debug)]
pub struct PerGame {
    pub key: String,
    pub title: String,
    pub sessions: usize,
    pub secs: u64,
    pub got: usize,
}

/// The sessions from the local day `from` on.
pub fn summary(all: &[Session], from: i64) -> Summary {
    let mut out = Summary::default();
    let mut games: HashMap<&str, PerGame> = HashMap::new();
    for s in all.iter().filter(|s| local_day(s.start) >= from) {
        out.secs += s.secs;
        out.sessions += 1;
        out.got += s.got.len();
        if let Some(t) = s.tier_reached() {
            out.tiers[t as usize] += 1;
        }
        let g = games.entry(&s.key).or_insert_with(|| PerGame {
            key: s.key.clone(),
            title: s.title.clone(),
            sessions: 0,
            secs: 0,
            got: 0,
        });
        g.sessions += 1;
        g.secs += s.secs;
        g.got += s.got.len();
    }
    out.games = games.into_values().collect();
    out.games
        .sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| a.title.cmp(&b.title)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn a_session_from_start_to_end() {
        let mut t = Tracker::default();
        let (started, over) = t.tick(&set(&["a"]), 1000, true);
        assert_eq!(started, ["a"]);
        assert!(over.is_empty());
        for now in (1002..=1060).step_by(2) {
            t.tick(&set(&["a"]), now, true);
        }
        // A blink is the same session.
        assert!(t.tick(&set(&[]), 1062, true).1.is_empty());
        t.tick(&set(&["a"]), 1064, true);
        // Sleep isn't counted.
        t.tick(&set(&["a"]), 5000, true);
        assert!(t.tick(&set(&[]), 5002, true).1.is_empty());
        let (_, over) = t.tick(&set(&[]), 5006, true);
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].1.start, 1000);
        assert_eq!(over[0].1.secs, 64);
    }

    #[test]
    fn checkpoints_resume_or_close() {
        let open = |seen| Open {
            start: 100,
            secs: 50,
            seen,
            stale: true,
            ..Default::default()
        };
        let mut t = Tracker::default();
        t.open.insert("fresh".into(), open(1000));
        t.open.insert("old".into(), open(200));
        // Not settled: a fresh one waits, an old one is closed and, still
        // running, starts anew.
        let (started, over) = t.tick(&set(&["old"]), 1004, false);
        assert_eq!(started, ["old"]);
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].1.secs, 50);
        assert!(t.open.contains_key("fresh"));
        t.tick(&set(&["fresh", "old"]), 1006, true);
        assert_eq!(t.open["fresh"].secs, 56);
    }

    fn ach(id: &str, unlocked: Option<u64>, percent: f32) -> Achievement {
        Achievement {
            id: id.into(),
            name: id.into(),
            desc: String::new(),
            icon: None,
            icon_gray: None,
            hidden: false,
            unlocked,
            percent: Some(percent),
        }
    }

    #[test]
    fn earned_in_the_session() {
        let list = [
            ach("old", Some(100), 50.0),
            ach("timed", Some(2000), 30.0),
            ach("no_time", Some(0), 2.0),
            ach("not_yet", None, 1.0),
        ];
        let before = set(&["old"]);
        let ids = |v: Vec<Got>| v.into_iter().map(|a| a.id).collect::<Vec<_>>();
        // The rarest first.
        assert_eq!(
            ids(earned_since(&list, Some(&before), 1000)),
            ["no_time", "timed"]
        );
        // Nothing known of before: only what its time tells.
        assert_eq!(ids(earned_since(&list, None, 1000)), ["timed"]);
    }

    #[test]
    fn short_ones_joined() {
        let s = |key: &str, start, secs, ids: &[&str], got| Session {
            key: key.into(),
            start,
            secs,
            got: ids
                .iter()
                .map(|i| Got {
                    id: i.to_string(),
                    ..Default::default()
                })
                .collect(),
            before: Tally {
                got: got - ids.len() as u32,
                total: 20,
            },
            after: Tally { got, total: 20 },
            ..Default::default()
        };
        let h = 3600;
        let all = [
            s("a", 10 * h, 600, &["one"], 4),
            // Another game between doesn't part them.
            s("b", 10 * h + 700, 300, &[], 0),
            s("a", 10 * h + 1800, 900, &["two"], 5),
            // Long: by itself, close as it is.
            s("a", 10 * h + 3000, 2 * h, &[], 5),
            // Short after a long one: by itself.
            s("a", 13 * h + 100, 60, &[], 5),
            // Short, but hours later.
            s("a", 20 * h, 60, &[], 5),
        ];
        let v = visits(&all);
        assert_eq!(v.len(), 5);
        let joined = v.last().unwrap();
        assert_eq!(
            joined.parts,
            [(10 * h, 10 * h + 600), (10 * h + 1800, 10 * h + 2700)]
        );
        assert_eq!(joined.secs, 1500);
        assert_eq!(joined.got.len(), 2);
        assert_eq!((joined.before.got, joined.after.got), (3, 5));
        // 3 → 5 of 20 reaches bronze.
        assert_eq!(joined.tier_reached(), Some(Tier::Bronze));
    }

    #[test]
    fn summed_up() {
        let s = |key: &str, start: u64, secs, got: u32| Session {
            key: key.into(),
            title: key.into(),
            start,
            secs,
            got: (0..got).map(|_| Got::default()).collect(),
            before: Tally { got: 4, total: 20 },
            after: Tally {
                got: 4 + got,
                total: 20,
            },
            ..Default::default()
        };
        let day = 86400;
        let all = [
            s("a", 10 * day, 600, 0),
            s("b", 20 * day, 100, 1),
            s("a", 20 * day + 100, 900, 0),
        ];
        let sum = summary(&all, local_day(15 * day));
        assert_eq!((sum.secs, sum.sessions, sum.got), (1000, 2, 1));
        // 4 → 5 of 20 reaches bronze.
        assert_eq!(sum.tiers, [1, 0, 0, 0]);
        assert_eq!(sum.games[0].key, "a");
        assert_eq!(played(&all, "a"), (25, 2));
    }
}

/// The thread itself with a game that "runs" for a while (run by hand,
/// takes half a minute):
/// `LENTA_DRY_RUN=1 cargo test journal::live -- --ignored`.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore]
    fn a_session_is_told() {
        assert!(std::env::var_os("LENTA_DRY_RUN").is_some());
        let games: Games = Default::default();
        games.lock().unwrap().insert(
            "own:test".into(),
            Info {
                title: "Test".into(),
                appid: None,
                want: None,
            },
        );
        let running: crate::running::Shared = Default::default();
        running.lock().unwrap().running.insert("own:test".into());
        let journal: Shared = Default::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        spawn(games, running.clone(), journal.clone(), move |s| {
            let _ = tx.lock().unwrap().send(s);
        });
        std::thread::sleep(Duration::from_secs(16));
        running.lock().unwrap().running.clear();
        let s = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        println!("{s:?}");
        assert!((10..=16).contains(&s.secs), "{}", s.secs);
        assert_eq!(journal.lock().unwrap().len(), 1);
    }
}
