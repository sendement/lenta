//! The hub: a folder of the user's (an external drive, a Syncthing or cloud
//! folder) where their devices meet. What each profile played and earned
//! lies there, a subfolder to a device:
//!
//!   Lenta Hub/lenta-hub.json
//!   Lenta Hub/profiles/<profile>/profile.json
//!   Lenta Hub/profiles/<profile>/<device>/{device,journal,achievements}.json
//!
//! A device writes only its own subfolder and reads the others', so two of
//! them never write one file and there's nothing to be in conflict; what is
//! shown is the sum. What was read is kept here too: the folder away (drive
//! unplugged), it is still shown. Steam's own games' achievements are the
//! Steam account's and don't come here, only their sessions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::game::Game;
use crate::journal::Session;
use crate::sources::steam::Achievement;

const FOLDER: &str = "Lenta Hub";
const MARK: &str = "lenta-hub.json";
const VERSION: u32 = 1;

/// Achievement → when (unix seconds; 0: not known).
type Unlocks = BTreeMap<String, u64>;

/// This device's side of it, in ~/.local/share/lenta/hub.json.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    /// The hub's folder; empty: none.
    pub folder: PathBuf,
    pub device: String,
    pub profile: String,
    pub profile_name: String,
    /// The profile that was first here: what was played before there were
    /// any is its.
    pub first: String,
    /// Who earned what on this device: game → achievement → profile. The
    /// emulators keep one list for whoever plays.
    pub owners: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Earned {
    pub title: String,
    pub got: Unlocks,
}

/// What one device has to tell of a profile.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    name: String,
    sessions: Vec<Session>,
    earned: BTreeMap<String, Earned>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Others {
    profile: String,
    devices: BTreeMap<String, Device>,
}

#[derive(Serialize, Deserialize)]
struct Mark {
    version: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    #[serde(skip)]
    pub id: String,
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Name {
    name: String,
}

// ---------------------------------------------------------------- files

fn dry() -> bool {
    std::env::var_os("LENTA_DRY_RUN").is_some()
}

fn local_file() -> PathBuf {
    crate::progs::data_dir().join("hub.json")
}

fn others_file() -> PathBuf {
    crate::progs::data_dir().join("hub-others.json")
}

pub fn read<T: DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Whole or not at all, and only when it says something new (a synced
/// folder isn't stirred for nothing).
pub fn write<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    let b = serde_json::to_vec(v).map_err(|e| e.to_string())?;
    if std::fs::read(p).is_ok_and(|was| was == b) {
        return Ok(());
    }
    let say = |e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, b).map_err(say)?;
    std::fs::rename(&tmp, p).map_err(say)
}

fn new_id() -> String {
    let mut b = [0u8; 6];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut f, &mut b);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn device_name() -> String {
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// A name made elsewhere, safe as a folder's.
fn plain(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------- state

static LOCAL: RwLock<Option<Local>> = RwLock::new(None);
static OTHERS: RwLock<Option<Others>> = RwLock::new(None);
static TURN: AtomicU64 = AtomicU64::new(1);
/// How the last exchange went.
static WENT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
/// One exchange at a time.
static BUSY: Mutex<()> = Mutex::new(());

pub fn local() -> Local {
    if let Some(l) = LOCAL.read().unwrap().as_ref() {
        return l.clone();
    }
    let l: Local = read(&local_file()).unwrap_or_default();
    *LOCAL.write().unwrap() = Some(l.clone());
    l
}

pub fn set_local(l: Local) -> Result<(), String> {
    if !dry() {
        write(&local_file(), &l)?;
    }
    *LOCAL.write().unwrap() = Some(l);
    TURN.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

fn with_others<T>(f: impl FnOnce(&Others) -> T) -> T {
    if OTHERS.read().unwrap().is_none() {
        let o = read(&others_file()).unwrap_or_default();
        *OTHERS.write().unwrap() = Some(o);
    }
    let g = OTHERS.read().unwrap();
    f(g.as_ref().unwrap_or(&Others::default()))
}

/// Moves on when there's something new to show.
pub fn turn() -> u64 {
    TURN.load(Ordering::SeqCst)
}

pub fn went() -> Option<Result<(), String>> {
    WENT.lock().unwrap().clone()
}

/// The other devices' names.
pub fn devices() -> Vec<String> {
    let l = local();
    with_others(|o| {
        o.devices
            .iter()
            .filter(|(id, _)| o.profile == l.profile && **id != l.device)
            .map(|(_, d)| d.name.clone())
            .collect()
    })
}

// ---------------------------------------------------------------- games

/// A game's name for all devices: its Steam id, else its title's words.
pub fn game_id(appid: Option<u32>, title: &str) -> String {
    match appid {
        Some(id) => format!("app{id}"),
        None => crate::sources::web::words(title).join("-"),
    }
}

impl Local {
    /// Played by the profile chosen now.
    fn mine(&self, s: &Session) -> bool {
        self.profile.is_empty() || s.profile == self.profile || (s.profile.is_empty() && self.first == self.profile)
    }

    fn mine_ach(&self, game: &str, id: &str) -> bool {
        self.profile.is_empty()
            || self.owners.get(game).and_then(|g| g.get(id)).is_none_or(|p| *p == self.profile)
    }
}

/// The profile sessions are written down for.
pub fn profile() -> String {
    local().profile
}

/// This device's sessions of the profile with the other devices' ones,
/// under this device's keys of the games, the earliest first.
pub fn sessions(here: &[Session], games: &[(String, String)]) -> Vec<Session> {
    let l = local();
    let mut out: Vec<Session> = here.iter().filter(|s| l.mine(s)).cloned().collect();
    if l.profile.is_empty() {
        return out;
    }
    let keys: HashMap<&str, &str> = games.iter().map(|(id, k)| (id.as_str(), k.as_str())).collect();
    let mut have: HashSet<(String, u64)> = out.iter().map(|s| (game_id(s.appid, &s.title), s.start)).collect();
    with_others(|o| {
        if o.profile != l.profile {
            return;
        }
        for s in o.devices.values().flat_map(|d| &d.sessions) {
            let id = game_id(s.appid, &s.title);
            if !have.insert((id.clone(), s.start)) {
                continue;
            }
            let mut s = s.clone();
            s.key = keys.get(id.as_str()).map_or_else(|| format!("hub:{id}"), |k| k.to_string());
            out.push(s);
        }
    });
    out.sort_by_key(|s| s.start);
    out
}

/// A game from elsewhere: what the other devices earned added, what other
/// profiles earned here taken off.
pub fn mix(appid: u32, list: &mut [Achievement]) {
    let l = local();
    if l.profile.is_empty() {
        return;
    }
    let id = game_id(Some(appid), "");
    with_others(|o| mix_in(&l, o, &id, list));
}

fn mix_in(l: &Local, o: &Others, game: &str, list: &mut [Achievement]) {
    let mut there: HashMap<String, u64> = HashMap::new();
    if o.profile == l.profile {
        for (k, t) in o.devices.values().filter_map(|d| d.earned.get(game)).flat_map(|e| &e.got) {
            let was = there.entry(k.to_lowercase()).or_insert(*t);
            *was = earlier(*was, *t);
        }
    }
    for a in list {
        let low = a.id.to_lowercase();
        if a.unlocked.is_some() && !l.mine_ach(game, &low) {
            a.unlocked = None;
        }
        if let Some(t) = there.get(&low) {
            a.unlocked = Some(a.unlocked.map_or(*t, |x| earlier(x, *t)));
        }
    }
}

/// The earlier of two times, 0 being none.
fn earlier(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (a, b) => a.min(b),
    }
}

// ---------------------------------------------------------------- hub

/// The hub in the folder chosen: found (it, or its parent, was chosen) or
/// made there.
pub fn prepare(chosen: &Path) -> Result<PathBuf, String> {
    let root = [chosen.to_path_buf(), chosen.join(FOLDER)]
        .into_iter()
        .find(|d| d.join(MARK).is_file());
    let root = root.unwrap_or_else(|| chosen.join(FOLDER));
    let mark = root.join(MARK);
    match read::<Mark>(&mark) {
        Some(m) if m.version > VERSION => return Err(crate::i18n::tr("hub_newer").into()),
        Some(_) => {}
        None if mark.exists() => return Err(format!("{}: ?", mark.display())),
        None => write(&mark, &Mark { version: VERSION })?,
    }
    Ok(root)
}

pub fn profiles(root: &Path) -> Vec<Profile> {
    let mut v: Vec<Profile> = std::fs::read_dir(root.join("profiles"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().into_string().ok().filter(|i| plain(i))?;
            let p: Profile = read(&e.path().join("profile.json"))?;
            Some(Profile { id, ..p })
        })
        .collect();
    v.sort_by_key(|p| p.name.to_lowercase());
    v
}

pub fn new_profile(root: &Path, name: &str) -> Result<Profile, String> {
    let p = Profile { id: new_id(), name: name.trim().to_string() };
    write(&root.join("profiles").join(&p.id).join("profile.json"), &p)?;
    Ok(p)
}

/// This device plays as that profile, through that hub.
pub fn join(root: &Path, p: &Profile) -> Result<(), String> {
    let mut l = local();
    if l.device.is_empty() {
        l.device = new_id();
    }
    if l.first.is_empty() {
        l.first = p.id.clone();
    }
    l.folder = root.to_path_buf();
    l.profile = p.id.clone();
    l.profile_name = p.name.clone();
    set_local(l)
}

/// Without a hub from now on; the profile and what was read stay.
pub fn leave() -> Result<(), String> {
    let mut l = local();
    l.folder = PathBuf::new();
    *WENT.lock().unwrap() = None;
    set_local(l)
}

/// What is earned in the games from elsewhere, as their emulators have it.
pub fn earned_here(games: &[Game]) -> BTreeMap<String, Earned> {
    let mut out: BTreeMap<String, Earned> = BTreeMap::new();
    for g in games.iter().filter(|g| g.steam_appid.is_none()) {
        let Some(save) = &g.emu else { continue };
        let e = out.entry(game_id(Some(save.appid), "")).or_default();
        e.title = g.title.clone();
        for (k, t) in crate::sources::emu::unlocked(&save.file) {
            let was = e.got.entry(k.to_lowercase()).or_insert(t);
            *was = earlier(*was, t);
        }
    }
    out.retain(|_, e| !e.got.is_empty());
    out
}

/// Give the hub what is new here and take what is new there.
pub fn exchange(here: &[Session], earned: BTreeMap<String, Earned>) {
    let _one = BUSY.lock().unwrap();
    let mut l = local();
    if dry() || l.profile.is_empty() {
        return;
    }
    // Whose they are is settled the first time they're seen.
    let before = l.owners.clone();
    own(&mut l, &earned);
    if l.owners != before
        && let Err(e) = set_local(l.clone())
    {
        // Not written down, they'd be the next profile's: nothing given.
        *WENT.lock().unwrap() = Some(Err(e));
        return;
    }
    if l.folder.as_os_str().is_empty() {
        return;
    }
    let was = with_others(Others::clone);
    let r = meet(&l, here, &earned, &was).map(|o| {
        if let Err(e) = write(&others_file(), &o) {
            eprintln!("lenta: the hub: {e}");
        }
        *OTHERS.write().unwrap() = Some(o);
        TURN.fetch_add(1, Ordering::SeqCst);
    });
    if let Err(e) = &r {
        eprintln!("lenta: the hub: {e}");
    }
    *WENT.lock().unwrap() = Some(r);
}

fn own(l: &mut Local, earned: &BTreeMap<String, Earned>) {
    for (game, e) in earned {
        // Known games: a new one is the profile's that plays now. Those of
        // before the first profile are the first's, and it plays then.
        let o = l.owners.entry(game.clone()).or_default();
        for id in e.got.keys() {
            o.entry(id.clone()).or_insert_with(|| l.profile.clone());
        }
    }
}

/// The hub's folder, there and with the profile in it. It may be a
/// drive's that is away: nothing is made in its place then.
pub fn reach(l: &Local) -> Result<PathBuf, String> {
    match read::<Mark>(&l.folder.join(MARK)) {
        None => return Err(crate::i18n::tr("hub_away").into()),
        Some(m) if m.version > VERSION => return Err(crate::i18n::tr("hub_newer").into()),
        Some(_) => {}
    }
    if !l.folder.join("profiles").join(&l.profile).join("profile.json").is_file() {
        return Err(crate::i18n::tr("hub_no_profile").into());
    }
    Ok(l.folder.clone())
}

/// There is a hub and someone plays.
pub fn active() -> bool {
    let l = local();
    !l.profile.is_empty() && !l.folder.as_os_str().is_empty()
}

/// A profile's name (its id when the hub is away).
pub fn name_of(id: &str) -> String {
    let l = local();
    if id == l.profile {
        return l.profile_name;
    }
    profiles(&l.folder).into_iter().find(|p| p.id == id).map_or_else(|| id.to_string(), |p| p.name)
}

/// The game's list on this device is all of the profile's now playing.
pub fn fresh(game: &str) -> Result<(), String> {
    let _one = BUSY.lock().unwrap();
    let mut l = local();
    if l.owners.remove(game).is_some() {
        set_local(l)?;
    }
    Ok(())
}

fn meet(l: &Local, here: &[Session], earned: &BTreeMap<String, Earned>, was: &Others) -> Result<Others, String> {
    let profile = reach(l)?.join("profiles").join(&l.profile);
    let mine = profile.join(&l.device);
    // What this device gave before stays there, should it have been lost
    // here (the journal broken, the emulator's save gone with its prefix).
    let gave = match read_device(&mine) {
        Read::There(d) => d,
        Read::None => Device::default(),
        Read::Broken(e) => return Err(e),
    };
    let mut sessions: Vec<Session> = here.iter().filter(|s| l.mine(s)).cloned().collect();
    for s in &mut sessions {
        s.profile = l.profile.clone();
    }
    let have: HashSet<(String, u64)> = sessions.iter().map(|s| (s.key.clone(), s.start)).collect();
    sessions.extend(gave.sessions.iter().filter(|s| !have.contains(&(s.key.clone(), s.start))).cloned());
    sessions.sort_by_key(|s| s.start);
    let mut all = gave.earned.clone();
    for (game, e) in earned {
        let to = all.entry(game.clone()).or_default();
        to.title = e.title.clone();
        for (id, t) in e.got.iter().filter(|(id, _)| l.mine_ach(game, id)) {
            let was = to.got.entry(id.clone()).or_insert(*t);
            *was = earlier(*was, *t);
        }
    }
    all.retain(|_, e| !e.got.is_empty());
    write(&mine.join("device.json"), &Name { name: device_name() })?;
    write(&mine.join("journal.json"), &sessions)?;
    write(&mine.join("achievements.json"), &all)?;

    let mut o = Others { profile: l.profile.clone(), ..Default::default() };
    for e in std::fs::read_dir(&profile).map_err(|e| e.to_string())?.flatten() {
        let Some(id) = e.file_name().into_string().ok().filter(|i| plain(i)) else { continue };
        if !e.path().is_dir() {
            continue;
        }
        match read_device(&e.path()) {
            Read::There(d) => drop(o.devices.insert(id, d)),
            // Half come yet: as it was the last time.
            Read::Broken(_) if was.profile == l.profile => {
                if let Some(d) = was.devices.get(&id) {
                    o.devices.insert(id, d.clone());
                }
            }
            _ => {}
        }
    }
    Ok(o)
}

enum Read {
    None,
    Broken(String),
    There(Device),
}

fn read_device(dir: &Path) -> Read {
    let mut d = Device { name: read::<Name>(&dir.join("device.json")).unwrap_or_default().name, ..Default::default() };
    let (j, a) = (dir.join("journal.json"), dir.join("achievements.json"));
    if !j.exists() && !a.exists() {
        return Read::None;
    }
    for f in [&j, &a] {
        if !f.exists() {
            continue;
        }
        let ok = if f == &j {
            read(f).map(|v| d.sessions = v)
        } else {
            read(f).map(|v| d.earned = v)
        };
        if ok.is_none() {
            return Read::Broken(format!("{}: {}", f.display(), crate::i18n::tr("hub_broken")));
        }
    }
    Read::There(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(n: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("lenta-hub-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn session(key: &str, title: &str, start: u64) -> Session {
        Session { key: key.into(), title: title.into(), start, end: start + 60, secs: 60, ..Default::default() }
    }

    fn device(root: &Path, p: &Profile, id: &str) -> Local {
        Local {
            folder: root.into(),
            device: id.into(),
            profile: p.id.clone(),
            first: p.id.clone(),
            ..Default::default()
        }
    }

    fn won(ids: &[(&str, u64)]) -> BTreeMap<String, Earned> {
        let got = ids.iter().map(|(i, t)| (i.to_string(), *t)).collect();
        BTreeMap::from([("app7".to_string(), Earned { title: "G".into(), got })])
    }

    fn ach(id: &str, unlocked: Option<u64>) -> Achievement {
        Achievement {
            id: id.into(),
            name: id.into(),
            desc: String::new(),
            icon: None,
            icon_gray: None,
            hidden: false,
            unlocked,
            percent: None,
        }
    }

    #[test]
    fn two_devices_meet() {
        let t = tmp("two");
        let root = prepare(&t.0).unwrap();
        // Chosen again by itself or by its parent: the same one.
        assert_eq!(prepare(&root).unwrap(), root);
        assert_eq!(prepare(&t.0).unwrap(), root);
        let p = new_profile(&root, " Ник ").unwrap();
        assert_eq!(profiles(&root), [Profile { id: p.id.clone(), name: "Ник".into() }]);
        let (mut a, mut b) = (device(&root, &p, "aaa"), device(&root, &p, "bbb"));
        let (ea, eb) = (won(&[("one", 50), ("two", 0)]), won(&[("two", 90), ("three", 95)]));
        own(&mut a, &ea);
        own(&mut b, &eb);
        let none = Others::default();
        meet(&a, &[session("own:1", "Game", 10)], &ea, &none).unwrap();
        let there = meet(&b, &[session("own:2", "Game", 20)], &eb, &none).unwrap();
        assert_eq!(there.devices.len(), 2);
        let mut l = [ach("ONE", None), ach("TWO", Some(90)), ach("FOUR", None)];
        mix_in(&b, &there, "app7", &mut l);
        assert_eq!(l.each_ref().map(|a| a.unlocked), [Some(50), Some(90), None]);
        // A journal lost here is not lost there.
        let again = meet(&a, &[], &BTreeMap::new(), &there).unwrap();
        assert_eq!(again.devices["aaa"].sessions.len(), 1);
        assert_eq!(again.devices["aaa"].earned, won(&[("one", 50), ("two", 0)]));
    }

    #[test]
    fn each_profile_its_own() {
        let t = tmp("profiles");
        let root = prepare(&t.0).unwrap();
        let (p, q) = (new_profile(&root, "P").unwrap(), new_profile(&root, "Q").unwrap());
        let mut l = device(&root, &p, "aaa");
        own(&mut l, &won(&[("one", 1)]));
        // Another plays on the same machine: the emulator's list has both.
        l.profile = q.id.clone();
        let both = won(&[("one", 1), ("two", 2)]);
        own(&mut l, &both);
        let old = session("k", "G", 1);
        let new = Session { profile: q.id.clone(), ..session("k", "G", 2) };
        let o = meet(&l, &[old.clone(), new.clone()], &both, &Others::default()).unwrap();
        let d = &o.devices["aaa"];
        assert_eq!(d.sessions.iter().map(|s| s.start).collect::<Vec<_>>(), [2]);
        assert_eq!(d.earned, won(&[("two", 2)]));
        let mut list = [ach("ONE", Some(1)), ach("TWO", Some(2))];
        mix_in(&l, &o, "app7", &mut list);
        assert_eq!(list.each_ref().map(|a| a.unlocked), [None, Some(2)]);
        assert!(!l.mine(&old) && l.mine(&new));
    }

    #[test]
    fn a_folder_that_is_away_is_not_made() {
        let t = tmp("away");
        let root = prepare(&t.0).unwrap();
        let p = new_profile(&root, "P").unwrap();
        let l = device(&root, &p, "aaa");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(meet(&l, &[session("k", "G", 1)], &BTreeMap::new(), &Others::default()).is_err());
        assert!(!root.exists());
    }

    /// Half synced files are neither taken nor written over.
    #[test]
    fn broken_files() {
        let t = tmp("broken");
        let root = prepare(&t.0).unwrap();
        let p = new_profile(&root, "P").unwrap();
        let (a, b) = (device(&root, &p, "aaa"), device(&root, &p, "bbb"));
        meet(&a, &[session("k", "G", 1)], &BTreeMap::new(), &Others::default()).unwrap();
        let was = meet(&b, &[], &BTreeMap::new(), &Others::default()).unwrap();
        let f = root.join("profiles").join(&p.id).join("aaa/journal.json");
        std::fs::write(&f, "[{\"key\":").unwrap();
        assert_eq!(meet(&b, &[], &BTreeMap::new(), &was).unwrap().devices["aaa"].sessions.len(), 1);
        assert!(meet(&a, &[], &BTreeMap::new(), &was).is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"[{\"key\":");
    }

    #[test]
    fn one_game_on_all_devices() {
        assert_eq!(game_id(Some(5), "Any"), "app5");
        assert_eq!(game_id(None, "Hades: Battle™"), game_id(None, "hades battle"));
    }
}
