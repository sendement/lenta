//! The base: what is known of every game, kept for good in
//! ~/.local/share/lenta/base (the cache may be wiped, this may not) and
//! shown at once, with or without the network. The store's text, the
//! achievement list, the art and the achievements' icons; games from
//! elsewhere have the same as Steam's. Filled in the background after each
//! scan, never while a game runs; what's old is shown and renewed after.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::game::{Art, Arts, Game, Source};

pub fn dir() -> PathBuf {
    crate::progs::data_dir().join("base")
}

// ---------------------------------------------------------------- texts

/// The store's page of a game, as it answered.
pub fn info_file(appid: u32, lang: &str) -> PathBuf {
    dir().join(format!("info/{appid}-{lang}.json"))
}

/// Its achievements, as Steam answered.
pub fn ach_file(appid: u32, lang: &str) -> PathBuf {
    dir().join(format!("achievements/{appid}-{lang}.json"))
}

pub fn info_url(appid: u32, lang: &str) -> String {
    format!("https://store.steampowered.com/api/appdetails?appids={appid}&l={lang}")
}

type Check = fn(u32, &[u8]) -> bool;

/// One text to be had again.
struct Renew {
    file: PathBuf,
    url: String,
    appid: u32,
    ok: Check,
}

fn age(file: &Path) -> Option<Duration> {
    let t = std::fs::metadata(file).ok()?.modified().ok()?;
    // A file "from the future" (the clock was wrong) is a new one.
    Some(t.elapsed().unwrap_or_default())
}

fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = part(file);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, file)
}

/// A name of its own for each write: two threads may want the same file.
fn part(file: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    file.with_extension(format!("part{}", N.fetch_add(1, Ordering::Relaxed)))
}

fn fetch(file: &Path, url: &str, appid: u32, ok: Check) -> Result<Vec<u8>, String> {
    let b = crate::net::get(url)?;
    if !ok(appid, &b) {
        return Err("nothing there".into());
    }
    write(file, &b).map_err(|e| e.to_string())?;
    Ok(b)
}

/// A text from the base, at once, however old (older than `fresh`: renewed
/// behind, for the next time). Never had: from the cache of the versions
/// before (`old`), else from the network, waiting for it.
pub fn text(
    file: PathBuf,
    old: &Path,
    url: &str,
    appid: u32,
    fresh: Duration,
    ok: Check,
) -> Option<Vec<u8>> {
    if !file.is_file()
        && let Ok(b) = std::fs::read(old)
        && ok(appid, &b)
    {
        // Its age goes with it, or it would never be renewed.
        let _ = write(&file, &b);
        if let Ok(t) = std::fs::metadata(old).and_then(|m| m.modified())
            && let Ok(f) = std::fs::File::options().write(true).open(&file)
        {
            let _ = f.set_modified(t);
        }
    }
    if let Ok(b) = std::fs::read(&file)
        && ok(appid, &b)
    {
        if age(&file).is_none_or(|a| a > fresh) {
            renew(Renew { file, url: url.to_string(), appid, ok });
        }
        return Some(b);
    }
    fetch(&file, url, appid, ok).ok()
}

/// Renewed one after another, each address once a run.
fn renew(r: Renew) {
    static ASKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    static TX: OnceLock<crossbeam_channel::Sender<Renew>> = OnceLock::new();
    if !ASKED.lock().unwrap().get_or_insert_default().insert(r.url.clone()) {
        return;
    }
    let tx = TX.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::unbounded::<Renew>();
        let _ = std::thread::Builder::new().name("lenta-renew".into()).spawn(move || {
            for r in rx {
                let _ = fetch(&r.file, &r.url, r.appid, r.ok);
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        tx
    });
    let _ = tx.send(r);
}

// ---------------------------------------------------------------- pictures

/// Where a picture is kept in the base, by its address or its path.
fn picture_file(from: &str) -> PathBuf {
    let ext = from
        .rsplit('/')
        .next()
        .and_then(|n| n.split('?').next())
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, x)| x)
        .filter(|x| x.len() <= 4 && x.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    dir().join(format!("pictures/{:016x}.{ext}", crate::net::hash(from)))
}

fn from_of(art: &Art) -> String {
    match art {
        Art::Url(u) => u.clone(),
        Art::File(p) => p.to_string_lossy().into_owned(),
    }
}

/// The picture as a file: the launcher's own while it is there, else the
/// base's, else fetched.
pub fn picture(art: &Art) -> Option<PathBuf> {
    if let Art::File(p) = art
        && p.is_file()
    {
        return Some(p.clone());
    }
    let kept = picture_file(&from_of(art));
    if kept.is_file() {
        return Some(kept);
    }
    match art {
        Art::File(_) => None,
        Art::Url(u) => crate::net::cached(u, "art").ok(),
    }
}

/// Put it in the base if it isn't there. False: the network failed.
fn keep(art: &Art) -> bool {
    let to = picture_file(&from_of(art));
    let from = match art {
        Art::File(p) => {
            // The user may have changed their picture under the same name.
            let same = |a: &Path, b: &Path| {
                let (a, b) = (std::fs::metadata(a), std::fs::metadata(b));
                matches!((a, b), (Ok(a), Ok(b)) if a.len() == b.len())
            };
            if !p.is_file() || same(p, &to) {
                return true;
            }
            p.clone()
        }
        Art::Url(_) if to.is_file() => return true,
        Art::Url(u) => match crate::net::cached(u, "art") {
            Ok(p) => p,
            Err(e) => return e == "missing" || e.contains("404") || e.contains("403"),
        },
    };
    let tmp = part(&to);
    let done = to
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        // On btrfs the copy takes no room of its own.
        .and_then(|()| std::fs::copy(&from, &tmp))
        .and_then(|_| std::fs::rename(&tmp, &to));
    if done.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    true
}

// ---------------------------------------------------------------- games

/// A game as last seen: enough to show its card.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub art: Arts,
    #[serde(default)]
    pub store_appid: Option<u32>,
}

fn games_file() -> PathBuf {
    dir().join("games.json")
}

pub fn games() -> BTreeMap<String, Entry> {
    std::fs::read(games_file())
        // What the versions before kept in the cache.
        .or_else(|_| std::fs::read(crate::net::cache_dir().join("found-art.json")))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Remember the games as they are now; those gone from the list stay.
pub fn remember<'a>(list: impl Iterator<Item = &'a Game>) {
    if dry() {
        return;
    }
    let was = games();
    let mut all = was.clone();
    for g in list {
        all.insert(
            g.key.clone(),
            Entry {
                title: g.title.clone(),
                art: g.art.clone(),
                store_appid: g.store_appid,
            },
        );
    }
    if let Ok(b) = serde_json::to_vec(&all)
        && let Err(e) = write(&games_file(), &b)
    {
        eprintln!("lenta: the base: {e}");
    }
}

/// Give a game what the base has and it lacks. An address only guessed
/// (Steam's own games) gives way to the one that was found; before the
/// store has been asked (`asked`) any address does.
pub fn fill_game(g: &mut Game, e: &Entry, asked: bool) {
    // The versions before took Valve's test app for a game's own id: its
    // pictures may be Spacewar's too.
    if e.store_appid.is_some_and(|id| !crate::sources::emu::names_game(&id)) {
        return;
    }
    let guess = |u: &str| {
        let is = |f| matches!(crate::sources::steam::cdn(g.steam_appid.unwrap_or(0), f), Art::Url(c) if c == u);
        ["library_600x900.jpg", "header.jpg", "library_hero.jpg", "logo.png"].into_iter().any(is)
    };
    let found = |x: &mut Option<Art>, y: &Option<Art>| {
        let gives_way = match x {
            None => true,
            Some(Art::Url(u)) => !asked || guess(u),
            Some(Art::File(_)) => false,
        };
        if y.is_some() && gives_way {
            x.clone_from(y);
        }
    };
    let (a, b) = (&mut g.art, &e.art);
    if g.source == Source::Steam {
        // The store's sharper capsule goes before the local small one.
        if matches!(b.landscape, Some(Art::Url(_))) && b.landscape_alt == a.landscape {
            a.landscape_alt = a.landscape.take();
        }
    }
    found(&mut a.portrait, &b.portrait);
    found(&mut a.landscape, &b.landscape);
    found(&mut a.hero, &b.hero);
    found(&mut a.logo, &b.logo);
    for (x, y) in [
        (&mut a.portrait_alt, &b.portrait_alt),
        (&mut a.landscape_alt, &b.landscape_alt),
        (&mut a.icon, &b.icon),
    ] {
        if x.is_none() {
            x.clone_from(y);
        }
    }
    g.store_appid = g.store_appid.or(e.store_appid);
}

// ---------------------------------------------------------------- filling

/// How the base stands, for Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub games: usize,
    pub bytes: u64,
    /// Being filled: this many of so many done.
    pub doing: Option<(usize, usize)>,
}

static STATS: Mutex<Option<Stats>> = Mutex::new(None);

pub fn stats() -> Option<Stats> {
    *STATS.lock().unwrap()
}

fn dry() -> bool {
    std::env::var_os("LENTA_DRY_RUN").is_some() || std::env::var_os("LENTA_OFFLINE").is_some()
}

pub(crate) struct Todo {
    arts: Vec<Art>,
    appid: Option<u32>,
    /// With its achievements and their icons: the installed ones, and all
    /// from elsewhere (few, and a drive with them may be away). The Steam
    /// account's hundreds of others: the cover and the text.
    whole: bool,
}

pub(crate) fn todo_of(g: &Game) -> Todo {
    let a = &g.art;
    let whole = g.installed || g.source != Source::Steam;
    let some = |v: &[&Option<Art>]| v.iter().filter_map(|x| (*x).clone()).collect();
    Todo {
        arts: if whole {
            some(&[
                &a.portrait,
                &a.portrait_alt,
                &a.landscape,
                &a.landscape_alt,
                &a.hero,
                &a.logo,
                &a.icon,
            ])
        } else {
            some(&[&a.portrait, &a.landscape])
        },
        appid: g.info_appid(),
        whole,
    }
}

/// Fill the base for these games, the installed ones first. A new call
/// takes over from the one before.
pub fn fill<'a>(
    list: impl Iterator<Item = &'a Game>,
    running: crate::running::Shared,
    ctx: egui::Context,
) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    if dry() {
        return;
    }
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let mut todo: Vec<Todo> = list.map(todo_of).collect();
    todo.sort_by_key(|t| !t.whole);
    let lang = crate::i18n::steam_lang();
    let _ = std::thread::Builder::new().name("lenta-base".into()).spawn(move || {
        let ours = || TURN.load(Ordering::SeqCst) == turn;
        let all = todo.len();
        // Failures in a row: the network is gone, no use going on.
        let mut bad = 0;
        for (n, t) in todo.iter().enumerate() {
            // The game has the machine and the network to itself.
            while ours() && running.lock().is_ok_and(|r| !r.running.is_empty()) {
                std::thread::sleep(Duration::from_secs(5));
            }
            if !ours() {
                return;
            }
            if bad >= 4 {
                break;
            }
            set(Some((n, all)), &ctx);
            for ok in fill_one(t, lang) {
                bad = if ok { 0 } else { bad + 1 };
            }
        }
        if ours() {
            set(None, &ctx);
        }
    });
}

fn set(doing: Option<(usize, usize)>, ctx: &egui::Context) {
    let mut s = STATS.lock().unwrap();
    let was = s.unwrap_or_default();
    // The size is counted at the start and at the end.
    let now = if s.is_none() || doing.is_none() {
        let (games, bytes) = measure(&dir());
        Stats { games, bytes, doing }
    } else {
        Stats { doing, ..was }
    };
    if *s != Some(now) {
        *s = Some(now);
        ctx.request_repaint();
    }
}

/// How many games there are and what they take, bytes.
fn measure(dir: &Path) -> (usize, u64) {
    let sum = |d: &str| -> u64 {
        std::fs::read_dir(dir.join(d))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some(e.metadata().ok()?.len()))
            .sum()
    };
    (games().len(), sum("info") + sum("achievements") + sum("pictures"))
}

/// Each thing tried: did the network answer.
pub(crate) fn fill_one(t: &Todo, lang: &str) -> Vec<bool> {
    let mut went: Vec<bool> = t.arts.iter().map(keep).collect();
    let Some(id) = t.appid else { return went };
    if !info_file(id, lang).is_file() && !refused(id) {
        // The store lets one ask some 200 times in five minutes.
        std::thread::sleep(Duration::from_millis(1600));
        let ok = crate::store::keep_info(id, lang);
        // Not in the store (any more), or no network?
        if !ok {
            match crate::net::get(&info_url(id, lang)) {
                Ok(b) if says_no(id, &b) => {
                    let _ = write(&refused_file(id), b"");
                    went.push(true);
                }
                _ => went.push(false),
            }
        }
    }
    if t.whole
        && let Some(list) = crate::sources::web::achievement_list(id, lang)
    {
        for a in list {
            went.extend([a.icon, a.icon_gray].iter().flatten().map(keep));
        }
    }
    went
}

fn refused_file(appid: u32) -> PathBuf {
    dir().join(format!("info/{appid}.none"))
}

/// Not in the store a month ago or less: not asked again.
fn refused(appid: u32) -> bool {
    age(&refused_file(appid)).is_some_and(|a| a < Duration::from_secs(30 * 86400))
}

/// {"570": {"success": false}}
fn says_no(appid: u32, body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body)
        .is_ok_and(|v| v[appid.to_string()]["success"] == false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(source: Source, art: Arts) -> Game {
        Game {
            key: "k".into(),
            title: "T".into(),
            source,
            sub: None,
            art,
            playtime_min: None,
            last_played: None,
            steam_appid: None,
            store_appid: None,
            emu: None,
            prefix: None,
            installed: true,
            compat_id: None,
            install_dir: None,
            launch: vec![],
            dl: None,
        }
    }

    fn url(s: &str) -> Option<Art> {
        Some(Art::Url(s.into()))
    }

    fn file(s: &str) -> Option<Art> {
        Some(Art::File(s.into()))
    }

    #[test]
    fn found_before_guessed() {
        let e = Entry {
            title: "T".into(),
            art: Arts {
                portrait: url("found"),
                landscape: url("sharp"),
                landscape_alt: file("/small"),
                hero: url("hero"),
                ..Default::default()
            },
            store_appid: Some(7),
        };
        let mut g = game(
            Source::Steam,
            Arts {
                portrait: url("guess"),
                landscape: file("/small"),
                hero: file("/own"),
                ..Default::default()
            },
        );
        fill_game(&mut g, &e, false);
        assert_eq!(g.art.portrait, url("found"));
        assert_eq!((g.art.landscape, g.art.landscape_alt), (url("sharp"), file("/small")));
        // What is on disk stays.
        assert_eq!(g.art.hero, file("/own"));
        assert_eq!(g.store_appid, Some(7));
        // The user's own capsule, chosen since: stays too.
        let mut g = game(Source::Steam, Arts { landscape: file("/grid"), ..Default::default() });
        fill_game(&mut g, &e, false);
        assert_eq!(g.art.landscape, file("/grid"));
    }

    /// Kept while Valve's test app passed for the game: none of it is its own.
    #[test]
    fn nothing_of_the_test_app() {
        let e = Entry { title: "T".into(), art: Arts { logo: url("spacewar"), ..Default::default() }, store_appid: Some(480) };
        let mut g = game(Source::Own, Arts::default());
        fill_game(&mut g, &e, false);
        assert_eq!((g.art.logo, g.store_appid), (None, None));
    }

    /// After the store was asked: a new address goes before the kept one,
    /// a guess (nothing was found, no network) doesn't.
    #[test]
    fn asked_and_not_answered() {
        let e = Entry {
            title: "T".into(),
            art: Arts { portrait: url("kept"), logo: url("logo"), ..Default::default() },
            store_appid: Some(7),
        };
        let mut g = game(Source::Steam, Arts { portrait: url("new"), ..Default::default() });
        g.steam_appid = Some(7);
        fill_game(&mut g, &e, true);
        assert_eq!((&g.art.portrait, &g.art.logo), (&url("new"), &url("logo")));
        g.art.portrait = Some(crate::sources::steam::cdn(7, "library_600x900.jpg"));
        fill_game(&mut g, &e, true);
        assert_eq!(g.art.portrait, url("kept"));
    }

    #[test]
    fn names_of_pictures() {
        let ext = |s: &str| picture_file(s).extension().unwrap().to_string_lossy().into_owned();
        assert_eq!(ext("https://x/y/header.jpg?t=1"), "jpg");
        assert_eq!(ext("https://x/y/hash"), "bin");
        assert_eq!(ext("/a/b.c/../logo.png"), "png");
        assert_ne!(picture_file("a.jpg"), picture_file("b.jpg"));
    }

    #[test]
    fn not_in_the_store() {
        assert!(says_no(5, br#"{"5":{"success":false}}"#));
        assert!(!says_no(5, br#"{"5":{"success":true}}"#));
        assert!(!says_no(5, b"null") && !says_no(5, b"<html>"));
    }

    /// The old cache's text is taken over with its age, no network.
    #[test]
    fn text_from_the_cache_before() {
        let d = std::env::temp_dir().join(format!("lenta-base-{}", std::process::id()));
        let (old, new) = (d.join("old.json"), d.join("new/new.json"));
        write(&old, b"yes").unwrap();
        let month = std::time::SystemTime::now() - Duration::from_secs(30 * 86400);
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(month).unwrap();
        let year = Duration::from_secs(365 * 86400);
        let got = text(new.clone(), &old, "none:", 1, year, |_, b| b == b"yes");
        assert_eq!(got.as_deref(), Some(&b"yes"[..]));
        assert!(age(&new).unwrap() > Duration::from_secs(29 * 86400));
        std::fs::remove_dir_all(d).unwrap();
    }
}
