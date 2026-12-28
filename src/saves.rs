//! Saves through the hub, for games that aren't Steam's (Steam keeps its
//! own). Each version is a zip with a note beside it, in
//!
//!   profiles/<profile>/saves/<game>/<time>-<device>.{zip,json}
//!
//! written once by one device and never changed. A version says which ones
//! it came after (`seen`), so a newer one is told from one made apart: the
//! first is taken quietly before a start, of the second the user is asked.
//! What is on the disk is always given to the hub (and copied aside here)
//! before anything takes its place.
//!
//! Where a game keeps them is known from Ludusavi's open list (made from
//! PCGamingWiki), from the Steam emulators' own folders, or was picked by
//! the user among what changed while it ran. Paths are kept without the
//! device's part: "home/AppData/…", "game/Saves/…".

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::game::{Game, Source};
use crate::hub;
use crate::i18n::tr;

/// Versions kept of a game by each device.
const KEEP: usize = 5;
/// More than this isn't saves.
const MOST: u64 = 1 << 30;

/// The game, as far as its saves go.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct What {
    pub id: String,
    pub title: String,
    pub appid: Option<u32>,
    pub prefix: PathBuf,
    /// What may be its whole folder, the likeliest first.
    pub bases: Vec<PathBuf>,
}

impl What {
    pub fn of(g: &Game) -> Option<What> {
        if g.source == Source::Steam || !g.installed {
            return None;
        }
        let prefix = g.prefix.clone().filter(|p| !p.as_os_str().is_empty())?;
        let dir = g.install_dir.clone();
        let mut bases = dir.as_deref().map(crate::relocate::folders).unwrap_or_default();
        if bases.is_empty() {
            bases.extend(dir);
        }
        Some(What {
            id: hub::game_id(g.info_appid(), &g.title),
            title: g.title.clone(),
            appid: g.info_appid(),
            prefix,
            bases,
        })
    }

    /// Its name in `saves.json`: two launchers' records of one game in one
    /// prefix have one state.
    fn key(&self) -> String {
        format!("{}|{}", self.id, self.prefix.display())
    }

    fn user(&self) -> PathBuf {
        let users = self.prefix.join("drive_c/users");
        let steam = users.join("steamuser");
        if steam.is_dir() {
            return steam;
        }
        let mut all: Vec<PathBuf> = std::fs::read_dir(&users)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !p.ends_with("Public") && !p.ends_with("Default"))
            .collect();
        all.sort();
        all.into_iter().next().unwrap_or(steam)
    }

    fn root(&self, token: &str, base: &Path) -> Option<PathBuf> {
        let c = self.prefix.join("drive_c");
        Some(match token {
            "home" => self.user(),
            "public" => c.join("users/Public"),
            "programdata" => c.join("ProgramData"),
            "game" if !base.as_os_str().is_empty() => base.to_path_buf(),
            _ => return None,
        })
    }

    /// The game's folder these rules speak of: the one where they begin.
    fn base(&self, rules: &[String]) -> PathBuf {
        let firsts: Vec<&str> = rules
            .iter()
            .filter_map(|r| r.strip_prefix("game/")?.split('/').next())
            .filter(|s| !s.contains(['*', '?']))
            .collect();
        self.bases
            .iter()
            .find(|b| firsts.iter().any(|f| like(b, f).is_some()))
            .or(self.bases.first())
            .cloned()
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------- state

/// What is on this device's disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Whose the saves are (empty: the first profile's).
    pub profile: String,
    /// The version they came from or were given as.
    pub base: String,
    pub hash: String,
    /// Where they are, as the user said.
    pub rules: Vec<String>,
    pub off: bool,
    /// The user was asked where they are.
    pub asked: bool,
    /// An earlier copy was put here while the hub was away: it is new to
    /// it, though the same is among the old ones.
    pub back: bool,
    /// Minutes between the copies while it runs (0: none; not said: as in
    /// Settings).
    pub every: Option<u32>,
}

type States = BTreeMap<String, State>;

fn states_file() -> PathBuf {
    crate::progs::data_dir().join("saves.json")
}

fn states() -> States {
    hub::read(&states_file()).unwrap_or_default()
}

pub fn state(w: &What) -> State {
    states().remove(&w.key()).unwrap_or_default()
}

pub fn set_state(w: &What, f: impl FnOnce(&mut State)) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut all = states();
    f(all.entry(w.key()).or_default());
    hub::write(&states_file(), &all)
}

/// The files of what is in this prefix came from elsewhere, with saves of
/// any age among them: they don't follow what was here.
pub fn forget(prefix: &Path) {
    let mut all = states();
    let of = format!("|{}", prefix.display());
    let mut any = false;
    for (_, s) in all.iter_mut().filter(|(k, _)| k.ends_with(&of)) {
        s.base.clear();
        s.hash.clear();
        any = true;
    }
    if any && let Err(e) = hub::write(&states_file(), &all) {
        eprintln!("lenta: saves: {e}");
    }
}

/// A game was moved: its state goes with its prefix.
pub fn follow(moved: impl Fn(&Path) -> Option<PathBuf>) {
    let all = states();
    if all.is_empty() {
        return;
    }
    let new: States = all
        .into_iter()
        .map(|(k, s)| {
            let to = k
                .split_once('|')
                .and_then(|(id, p)| Some(format!("{id}|{}", moved(Path::new(p))?.display())));
            (to.unwrap_or(k), s)
        })
        .collect();
    if let Err(e) = hub::write(&states_file(), &new) {
        eprintln!("lenta: saves: {e}");
    }
}

// ----------------------------------------------------- where they are kept

const LIST: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Index {
    ids: HashMap<u32, Vec<String>>,
    names: HashMap<String, Vec<String>>,
}

fn index_file() -> PathBuf {
    crate::base::dir().join("saves.json")
}

/// Ludusavi's list, made short: fetched when there's none or it is a month
/// old; the old one serves without a network.
fn index() -> Index {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let f = index_file();
    let old = f
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|a| a > Duration::from_secs(30 * 86400));
    if old {
        match crate::net::get(LIST).and_then(|b| shorten(&b)) {
            Ok(i) => {
                if let Err(e) = hub::write(&f, &i) {
                    eprintln!("lenta: saves: {e}");
                }
                // As new, when nothing in it changed.
                if let Ok(f) = std::fs::File::options().append(true).open(&f) {
                    let _ = f.set_modified(SystemTime::now());
                }
                return i;
            }
            Err(e) => eprintln!("lenta: the list of saves: {e}"),
        }
    }
    hub::read(&f).unwrap_or_default()
}

fn shorten(yaml: &[u8]) -> Result<Index, String> {
    #[derive(Deserialize)]
    struct When {
        os: Option<String>,
    }
    #[derive(Deserialize)]
    struct F {
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        when: Vec<When>,
    }
    #[derive(Deserialize)]
    struct Steam {
        id: Option<u32>,
    }
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Ids {
        steam_extra: Vec<u32>,
    }
    #[derive(Deserialize)]
    struct G {
        files: Option<HashMap<String, F>>,
        steam: Option<Steam>,
        id: Option<Ids>,
    }
    let all: HashMap<String, G> = serde_yaml::from_slice(yaml).map_err(|e| e.to_string())?;
    let mut out = Index::default();
    for (name, g) in all {
        let mut rules: Vec<String> = g
            .files
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, f)| f.tags.is_empty() || f.tags.iter().any(|t| t == "save"))
            .filter(|(_, f)| {
                f.when.is_empty() || f.when.iter().any(|w| w.os.as_deref().is_none_or(|o| o == "windows"))
            })
            .filter_map(|(p, _)| rule(&p))
            .collect();
        if rules.is_empty() {
            continue;
        }
        rules.sort();
        rules.dedup();
        for id in g.steam.and_then(|s| s.id).into_iter().chain(g.id.unwrap_or_default().steam_extra) {
            out.ids.insert(id, rules.clone());
        }
        out.names.insert(hub::game_id(None, &name), rules);
    }
    Ok(out)
}

/// A path of Ludusavi's as one of ours; none for what isn't a place in a
/// prefix or the game's folder, or is a whole common folder.
fn rule(p: &str) -> Option<String> {
    let (first, rest) = p.split_once('/')?;
    let at = match first {
        "<base>" => "game",
        "<home>" => "home",
        "<winAppData>" => "home/AppData/Roaming",
        "<winLocalAppData>" => "home/AppData/Local",
        "<winLocalAppDataLow>" => "home/AppData/LocalLow",
        "<winDocuments>" => "home/Documents",
        "<winPublic>" => "public",
        "<winProgramData>" => "programdata",
        _ => return None,
    };
    let rest = rest.replace("<storeUserId>", "*").replace("<osUserName>", "*");
    let r = format!("{at}/{}", rest.trim_matches('/'));
    (!rest.contains('<') && sound(&r)).then_some(r)
}

/// Not a way out of its root, nor a folder everything is in.
fn sound(rule: &str) -> bool {
    let segs: Vec<&str> = rule.split('/').collect();
    let fixed = segs.iter().skip(1).any(|s| !s.trim_matches(['*', '?', '.']).is_empty());
    let common = ["home/appdata", "home/appdata/local", "home/appdata/locallow", "home/appdata/roaming", "home/documents", "public/documents"];
    segs.len() > 1
        && segs.iter().all(|s| !s.is_empty() && *s != "." && *s != "..")
        && fixed
        && !rule.contains('\\')
        && !common.contains(&rule.to_lowercase().trim_end_matches("/*"))
}

/// The emulators' folders of this game: their achievements and Steam's
/// cloud files.
fn emulators(appid: u32) -> Vec<String> {
    [
        "home/AppData/Roaming/GSE Saves/{}",
        "home/AppData/Roaming/Goldberg SteamEmu Saves/{}",
        "home/AppData/Roaming/EMPRESS/{}",
        "home/AppData/Roaming/Steam/CODEX/{}",
        "home/Documents/Steam/CODEX/{}",
        "public/Documents/Steam/*/{}",
        "public/Documents/OnlineFix/{}",
        "programdata/Steam/*/{}",
    ]
    .iter()
    .map(|r| r.replace("{}", &appid.to_string()))
    .collect()
}

/// The rules, and whether the game's own saves are among them (not only
/// the emulators').
fn rules(w: &What, st: &State, there: &[Version]) -> (Vec<String>, bool) {
    let picked = if st.rules.is_empty() {
        // Said on another device.
        there.iter().rev().map(|v| &v.rules).find(|r| !r.is_empty()).cloned().unwrap_or_default()
    } else {
        st.rules.clone()
    };
    let mut out: Vec<String> = picked.into_iter().filter(|r| sound(r)).collect();
    if out.is_empty() {
        let mut i = index();
        out = w
            .appid
            .and_then(|id| i.ids.remove(&id))
            .or_else(|| i.names.remove(&hub::game_id(None, &w.title)))
            .unwrap_or_default();
    }
    let known = !out.is_empty();
    out.extend(w.appid.map(emulators).unwrap_or_default());
    (out, known)
}

// ---------------------------------------------------------------- files

/// Windows' way: letters' case doesn't matter.
fn fits(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some(c) => n.first() == Some(c) && go(&p[1..], &n[1..]),
        }
    }
    let low = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    go(&low(pattern), &low(name))
}

/// What is there under this name, in any case.
fn like(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.symlink_metadata().is_ok() {
        return Some(exact);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == name.to_lowercase())
        .map(|e| e.path())
}

type Files = BTreeMap<String, PathBuf>;

/// Every file under it (links aren't followed).
fn all_in(dir: &Path, name: &str, out: &mut Files) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        let Ok(n) = e.file_name().into_string() else { continue };
        let name = format!("{name}/{n}");
        if t.is_dir() {
            all_in(&e.path(), &name, out);
        } else if t.is_file() && !n.ends_with(TMP) {
            out.insert(name, e.path());
        }
    }
}

fn find(dir: &Path, name: &str, segs: &[&str], out: &mut Files) {
    let Some((seg, rest)) = segs.split_first() else {
        return;
    };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(n) = e.file_name().into_string() else { continue };
        if !fits(seg, &n) || n.ends_with(TMP) {
            continue;
        }
        let (p, name) = (e.path(), format!("{name}/{n}"));
        match (p.is_dir(), rest.is_empty()) {
            (true, true) => all_in(&p, &name, out),
            (true, false) => find(&p, &name, rest, out),
            (false, true) if p.is_file() => drop(out.insert(name, p)),
            _ => {}
        }
    }
}

fn collect(w: &What, rules: &[String]) -> Files {
    let base = w.base(rules);
    let mut out = Files::new();
    for r in rules {
        let segs: Vec<&str> = r.split('/').collect();
        if let Some(root) = w.root(segs[0], &base) {
            find(&root, segs[0], &segs[1..], &mut out);
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub path: String,
    pub size: u64,
    pub time: u64,
    pub sha: String,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn look(files: &Files) -> Result<Vec<File>, String> {
    let mut total = 0;
    files
        .iter()
        .map(|(path, p)| {
            let say = |e: std::io::Error| format!("{}: {e}", p.display());
            let m = p.metadata().map_err(say)?;
            total += m.len();
            if total > MOST {
                return Err(tr("sv_too_big").to_string());
            }
            let b = std::fs::read(p).map_err(say)?;
            let time = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            Ok(File { path: path.clone(), size: b.len() as u64, time, sha: hex(&Sha256::digest(&b)) })
        })
        .collect()
}

/// One for the same files with the same in them.
fn hash(files: &[File]) -> String {
    let mut h = Sha256::new();
    for f in files {
        h.update(format!("{}\0{}\n", f.path, f.sha));
    }
    if files.is_empty() { String::new() } else { hex(&h.finalize()) }
}

// ------------------------------------------------------------- versions

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    #[serde(skip)]
    pub id: String,
    pub title: String,
    pub device: String,
    pub device_name: String,
    /// Unix seconds.
    pub time: u64,
    pub hash: String,
    /// All the versions it came after.
    pub seen: Vec<String>,
    /// The zip's size: one still on its way is not taken.
    pub zip: u64,
    /// Where the user said they are.
    pub rules: Vec<String>,
    pub files: Vec<File>,
    /// Of this device's own copies: KEPT, UNDO or nothing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mark: String,
}

impl Version {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// When the game last wrote.
    pub fn written(&self) -> u64 {
        self.files.iter().map(|f| f.time).max().unwrap_or(self.time)
    }
}

fn dir_of(root: &Path, profile: &str, w: &What) -> PathBuf {
    // Any script's letters are fine; what a file system isn't is not in it.
    root.join("profiles").join(profile).join("saves").join(&w.id)
}

/// The oldest first.
fn versions(dir: &Path) -> Vec<Version> {
    let mut v: Vec<Version> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "json" {
                return None;
            }
            let v: Version = hub::read(&p)?;
            let id = p.file_stem()?.to_str()?.to_string();
            (p.with_extension("zip").metadata().ok()?.len() == v.zip).then_some(Version { id, ..v })
        })
        .collect();
    v.sort_by(|a, b| (a.time, &a.id).cmp(&(b.time, &b.id)));
    v
}

/// Those nothing came after.
fn tips(all: &[Version]) -> Vec<Version> {
    let seen: HashSet<&String> = all.iter().flat_map(|v| &v.seen).collect();
    all.iter().filter(|v| !seen.contains(&v.id)).cloned().collect()
}

fn after_these<'a>(them: impl Iterator<Item = &'a Version>) -> Vec<String> {
    let mut s: Vec<String> = them.flat_map(|v| v.seen.iter().chain([&v.id])).cloned().collect();
    s.sort();
    s.dedup();
    // The oldest are long gone.
    s.drain(..s.len().saturating_sub(300));
    s
}

fn give(
    dir: &Path,
    w: &What,
    st: &State,
    files: &Files,
    seen: Vec<String>,
    device: &str,
) -> Result<Version, String> {
    let list = look(files)?;
    let mut time = crate::progs::now();
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = |t: u64| format!("{t:010}-{device}");
    while dir.join(format!("{}.zip", name(time))).exists() || dir.join(format!("{}.json", name(time))).exists() {
        time += 1;
    }
    let id = name(time);
    let (zip, tmp) = (dir.join(format!("{id}.zip")), dir.join(format!("{id}.zip.tmp")));
    let done = (|| {
        let say = |e: std::io::Error| format!("{}: {e}", zip.display());
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp).map_err(say)?);
        let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for f in &list {
            let b = std::fs::read(&files[&f.path]).map_err(say)?;
            if hex(&Sha256::digest(&b)) != f.sha {
                return Err(tr("sv_changing").to_string());
            }
            z.start_file(f.path.as_str(), how).map_err(|e| e.to_string())?;
            z.write_all(&b).map_err(say)?;
        }
        let out = z.finish().map_err(|e| e.to_string())?;
        out.sync_all().map_err(say)?;
        std::fs::rename(&tmp, &zip).map_err(say)?;
        let v = Version {
            id: id.clone(),
            title: w.title.clone(),
            device: device.into(),
            device_name: hub::device_name(),
            time,
            hash: hash(&list),
            seen,
            zip: zip.metadata().map_err(say)?.len(),
            rules: st.rules.clone(),
            files: list,
            mark: String::new(),
        };
        hub::write(&dir.join(format!("{id}.json")), &v)?;
        Ok(v)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&zip);
    }
    done
}

/// The device's own old ones go; never one nothing came after.
fn prune(dir: &Path, device: &str) {
    let all = versions(dir);
    let keep: HashSet<String> = tips(&all).into_iter().map(|v| v.id).collect();
    let mine: Vec<&Version> = all.iter().filter(|v| v.device == device).collect();
    for v in &mine[..mine.len().saturating_sub(KEEP)] {
        if !keep.contains(&v.id) {
            let _ = std::fs::remove_file(dir.join(format!("{}.json", v.id)));
            let _ = std::fs::remove_file(dir.join(format!("{}.zip", v.id)));
        }
    }
}

const TMP: &str = ".lenta-tmp";

fn put(from: &Path, to: &Path, time: u64) -> Result<(), String> {
    let say = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let mut n = to.as_os_str().to_owned();
    n.push(TMP);
    let tmp = PathBuf::from(n);
    std::fs::copy(from, &tmp).map_err(say)?;
    // Games tell the latest slot by its time.
    if let Ok(f) = std::fs::File::options().append(true).open(&tmp) {
        let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(time));
    }
    std::fs::rename(&tmp, to).map_err(say)
}

/// Where a file of a version goes here; none for a path that isn't one.
fn place(w: &What, base: &Path, path: &str) -> Option<PathBuf> {
    let (token, rel) = path.split_once('/')?;
    let mut at = w.root(token, base)?;
    let rel = Path::new(rel);
    if rel.as_os_str().is_empty() || path.contains('\\') || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    for c in rel {
        let c = c.to_str()?;
        at = like(&at, c).unwrap_or_else(|| at.join(c));
    }
    Some(at)
}

/// Unit tests keep out of the user's folder.
fn data() -> PathBuf {
    if cfg!(test) && std::env::var_os("LENTA_DATA").is_none() {
        std::env::temp_dir().join("lenta-test-data")
    } else {
        crate::progs::data_dir()
    }
}

fn before_dir(w: &What) -> PathBuf {
    data().join("saves-before").join(format!("{:016x}", crate::net::hash(&w.key())))
}

/// Put the version (none: no saves at all) in the place of what is here.
/// What was here stays in ~/.local/share/lenta/saves-before; if something
/// goes wrong on the way it is put back.
fn take(dir: &Path, w: &What, rules: &[String], v: Option<&Version>) -> Result<(), String> {
    let empty = Vec::new();
    let new = v.map_or(&empty, |v| &v.files);
    let base = w.base(rules);
    let aside = before_dir(w);
    let staged = aside.with_extension("new");
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged).map_err(|e| e.to_string())?;
    // Gone however this ends.
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(staged.clone());
    // All out of the zip and checked before anything is touched.
    let mut to: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    if let Some(v) = v {
        let broken = || format!("{}: {}", v.id, tr("sv_broken"));
        let f = std::fs::File::open(dir.join(format!("{}.zip", v.id))).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|_| broken())?;
        for (i, f) in new.iter().enumerate() {
            let at = place(w, &base, &f.path).ok_or_else(broken)?;
            if f.size > MOST {
                return Err(broken());
            }
            let mut b = Vec::new();
            z.by_name(&f.path)
                .map_err(|_| broken())?
                .take(f.size + 1)
                .read_to_end(&mut b)
                .map_err(|_| broken())?;
            if hex(&Sha256::digest(&b)) != f.sha {
                return Err(broken());
            }
            let s = staged.join(i.to_string());
            std::fs::write(&s, b).map_err(|e| e.to_string())?;
            to.push((s, at, f.time));
        }
    }
    let old = look(&collect(w, rules))?;
    let files = collect(w, rules);
    let _ = std::fs::remove_dir_all(&aside);
    let mut kept: Vec<(PathBuf, PathBuf, u64)> = Vec::new();
    for f in &old {
        let a = aside.join(&f.path);
        put(&files[&f.path], &a, f.time)?;
        kept.push((a, files[&f.path].clone(), f.time));
    }
    let r = (|| {
        for (s, at, t) in &to {
            put(s, at, *t)?;
        }
        let new: HashSet<&PathBuf> = to.iter().map(|(_, at, _)| at).collect();
        for (_, p, _) in kept.iter().filter(|(_, p, _)| !new.contains(p)) {
            std::fs::remove_file(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        Ok(())
    })();
    if r.is_err() {
        for (_, at, _) in &to {
            let _ = std::fs::remove_file(at);
        }
        for (a, p, t) in &kept {
            if let Err(e) = put(a, p, *t) {
                eprintln!("lenta: saves: {e}");
            }
        }
    }
    r
}

// ------------------------------------------------------------- the flow

/// Before a start.
#[derive(Debug)]
pub enum Before {
    /// Start it; from which device's save, when one was taken.
    Go(Option<String>),
    /// Played apart: which one to go on with. This device's own among them.
    Choose { mine: String, all: Vec<Version> },
    /// The hub is away; another profile's saves on the disk: whose.
    Away(Option<String>),
}

/// One at a time, whatever asked for it.
static BUSY: Mutex<()> = Mutex::new(());

struct Here {
    l: hub::Local,
    dir: PathBuf,
    st: State,
    /// Whose saves are on the disk.
    who: String,
}

fn here(w: &What, root: &Path) -> Here {
    let l = hub::local();
    let st = state(w);
    let who = if st.profile.is_empty() { l.first.clone() } else { st.profile.clone() };
    Here { dir: dir_of(root, &who, w), l, st, who }
}

/// What is on the disk is the hub's too; the version it is (none: no
/// saves), written down.
fn settle(w: &What, h: &mut Here, rules: &[String], seen: Option<Vec<String>>) -> Result<Option<Version>, String> {
    let files = collect(w, rules);
    let now = hash(&look(&files)?);
    h.st.profile = h.who.clone();
    if now.is_empty() {
        h.st.base.clear();
        h.st.hash.clear();
        let s = h.st.clone();
        set_state(w, |x| *x = s)?;
        return Ok(None);
    }
    let all = versions(&h.dir);
    let same = |v: &&Version| v.hash == now;
    let v = match all.iter().find(|v| v.id == h.st.base && v.hash == now).or(all.iter().rev().find(same)) {
        Some(v) if seen.is_none() && (!h.st.back || v.id == h.st.base) => v.clone(),
        _ => {
            // After the one it was, should that be known here.
            let was = all.iter().filter(|v| v.id == h.st.base);
            let mut s = seen.unwrap_or_else(|| after_these(was));
            if !h.st.base.is_empty() && !s.contains(&h.st.base) {
                s.push(h.st.base.clone());
            }
            let v = give(&h.dir, w, &h.st, &files, s, &h.l.device)?;
            prune(&h.dir, &h.l.device);
            v
        }
    };
    h.st.base = v.id.clone();
    h.st.back = false;
    h.st.hash = now;
    let s = h.st.clone();
    set_state(w, |x| *x = s)?;
    Ok(Some(v))
}

/// Put it on the disk and write that down.
fn go_on(w: &What, h: &mut Here, rules: &[String], v: Option<&Version>) -> Result<(), String> {
    take(&h.dir, w, rules, v)?;
    h.st.profile = h.who.clone();
    h.st.base = v.map(|v| v.id.clone()).unwrap_or_default();
    h.st.back = false;
    h.st.hash = hash(&look(&collect(w, rules))?);
    let s = h.st.clone();
    set_state(w, |x| *x = s)
}

pub fn before(w: &What) -> Result<Before, String> {
    let _one = BUSY.lock().unwrap();
    let l = hub::local();
    let st = state(w);
    if st.off {
        return Ok(Before::Go(None));
    }
    let root = match hub::reach(&l) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("lenta: saves: {e}");
            let who = if st.profile.is_empty() { &l.first } else { &st.profile };
            return Ok(Before::Away((*who != l.profile).then(|| hub::name_of(who))));
        }
    };
    let mut h = here(w, &root);
    if h.who != l.profile {
        let there = versions(&h.dir);
        let (r, _) = rules(w, &h.st, &there);
        if r.is_empty() {
            return Ok(Before::Go(None));
        }
        // Theirs given away, then this one's own (or none yet) here.
        settle(w, &mut h, &r, None)?;
        h.who = l.profile.clone();
        h.dir = dir_of(&root, &h.who, w);
        let all = versions(&h.dir);
        let mut t = tips(&all);
        t.sort_by_key(Version::written);
        let last = t.last().cloned();
        go_on(w, &mut h, &r, last.as_ref())?;
        // The emulator's list is this one's alone from now on.
        hub::fresh(&w.id)?;
        if t.len() > 1 {
            return Ok(Before::Choose { mine: h.st.base.clone(), all: t });
        }
        return Ok(Before::Go(None));
    }
    let (r, _) = rules(w, &h.st, &versions(&h.dir));
    if r.is_empty() {
        return Ok(Before::Go(None));
    }
    let mine = settle(w, &mut h, &r, None)?;
    let mut t = tips(&versions(&h.dir));
    t.sort_by_key(Version::written);
    let after_mine = |v: &Version| mine.as_ref().is_none_or(|m| v.seen.contains(&m.id));
    match t.as_slice() {
        [] => Ok(Before::Go(None)),
        [v] if mine.as_ref().is_some_and(|m| m.id == v.id) => Ok(Before::Go(None)),
        [v] if after_mine(v) => {
            go_on(w, &mut h, &r, Some(v))?;
            Ok(Before::Go(Some(v.device_name.clone())))
        }
        _ => {
            // The one here may be followed by another and yet be asked of.
            let mine = mine.map(|m| m.id).unwrap_or_default();
            Ok(Before::Choose { mine, all: t })
        }
    }
}

/// Go on with this version (chosen of several, or an old one): it comes
/// after all there are now, and those stay as copies.
pub fn choose(w: &What, id: &str) -> Result<(), String> {
    let _one = BUSY.lock().unwrap();
    let l = hub::local();
    let root = hub::reach(&l)?;
    let mut h = here(w, &root);
    if h.who != l.profile {
        return Err(tr("sv_other").into());
    }
    let (r, _) = rules(w, &h.st, &versions(&h.dir));
    let mine = settle(w, &mut h, &r, None)?;
    let all = versions(&h.dir);
    let v = all.iter().find(|v| v.id == id).ok_or_else(|| tr("sv_broken").to_string())?;
    if mine.is_none_or(|m| m.id != v.id) {
        go_on(w, &mut h, &r, Some(v))?;
    }
    let seen = after_these(all.iter());
    settle(w, &mut h, &r, Some(seen))?;
    Ok(())
}

/// After a session: given to the hub. True when it isn't known where the
/// game keeps its saves.
pub fn after(w: &What) -> Result<bool, String> {
    let _one = BUSY.lock().unwrap();
    let l = hub::local();
    if state(w).off {
        return Ok(false);
    }
    // To be given once the hub is back.
    set_state(w, |s| {
        if s.profile.is_empty() {
            s.profile = l.first.clone();
        }
    })?;
    let root = hub::reach(&l)?;
    let mut h = here(w, &root);
    let (r, known) = rules(w, &h.st, &versions(&h.dir));
    if !r.is_empty() {
        settle(w, &mut h, &r, None)?;
    }
    let own = |f: &String| w.appid.is_none_or(|id| !f.contains(&format!("/{id}/")));
    Ok(!h.st.asked && !(known && collect(w, &r).keys().any(own)))
}

/// Those played without the hub: given to it now.
pub fn sweep(games: &[What]) {
    let known = states();
    let mut done = HashSet::new();
    for w in games.iter().filter(|w| known.contains_key(&w.key())) {
        if done.insert(w.key())
            && let Err(e) = after(w)
        {
            eprintln!("lenta: saves of {}: {e}", w.title);
        }
    }
}

/// The versions there are, the latest first.
pub fn history(w: &What) -> Result<Vec<Version>, String> {
    let l = hub::local();
    let root = hub::reach(&l)?;
    let mut v = versions(&dir_of(&root, &l.profile, w));
    v.reverse();
    Ok(v)
}

/// Where they are found, for the user to see.
pub fn places(w: &What) -> Vec<String> {
    let there = history(w).unwrap_or_default();
    let (r, _) = rules(w, &state(w), &there);
    let mut dirs: Vec<String> = collect(w, &r)
        .keys()
        .filter_map(|k| k.rsplit_once('/').map(|x| x.0.to_string()))
        .collect();
    dirs.dedup();
    dirs
}

// --------------------------------------------------- copies on this device

/// Kept till the user deletes it.
pub const KEPT: &str = "kept";
/// Made before another was put in its place.
pub const UNDO: &str = "undo";
/// All the copies of one game that go by themselves.
const ROOM: u64 = 2 << 30;
/// Beyond the number kept: the last one of each of so many days.
const DAYS: usize = 7;
const HERE: &str = "here";

/// ~/.local/share/lenta/saves-copies/<own|profile>/<game>: no hub is
/// needed for these.
fn copies_dir(w: &What, l: &hub::Local, who: &str) -> PathBuf {
    let who = if l.profile.is_empty() || who.is_empty() || who == l.first { "own" } else { who };
    data().join("saves-copies").join(who).join(&w.id)
}

fn my_copies(w: &What) -> PathBuf {
    let l = hub::local();
    copies_dir(w, &l, &l.profile)
}

/// Where its saves are, the hub's word taken when it is there.
fn rules_now(w: &What, st: &State) -> (Vec<String>, bool) {
    let mut there = versions(&my_copies(w));
    let mut hubs = history(w).unwrap_or_default();
    hubs.reverse();
    there.extend(hubs);
    rules(w, st, &there)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Copied {
    New,
    /// There is one just like this.
    Same,
    /// No saves, or it isn't known where they are.
    Nothing,
}

/// A copy of the saves as they are, by its `mark`; `keep` of the ones made
/// by themselves stay.
pub fn copy(w: &What, mark: &str, keep: usize) -> Result<Copied, String> {
    let _one = BUSY.lock().unwrap();
    copy_now(w, mark, keep)
}

fn copy_now(w: &What, mark: &str, keep: usize) -> Result<Copied, String> {
    let (l, st) = (hub::local(), state(w));
    let who = if st.profile.is_empty() { l.first.clone() } else { st.profile.clone() };
    let dir = copies_dir(w, &l, &who);
    let (r, _) = rules_now(w, &st);
    // The game may be writing them this very moment.
    let mut tries = 0;
    let v = loop {
        let files = collect(w, &r);
        if files.is_empty() {
            return Ok(Copied::Nothing);
        }
        let made = copy_of(&dir, w, &st, &files, mark);
        match made {
            Err(_) if tries < 4 => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(2));
            }
            r => break r?,
        }
    };
    if v == Copied::New {
        thin(&dir, keep);
    }
    Ok(v)
}

fn copy_of(dir: &Path, w: &What, st: &State, files: &Files, mark: &str) -> Result<Copied, String> {
    let all = versions(dir);
    let mut stamps = Vec::new();
    for (path, p) in files {
        let say = |e: std::io::Error| format!("{}: {e}", p.display());
        let m = p.metadata().map_err(say)?;
        let t = m.modified().map_err(say)?;
        if t.elapsed().is_ok_and(|a| a < Duration::from_secs(3)) {
            return Err(tr("sv_changing").into());
        }
        stamps.push((path, m.len(), t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())));
    }
    // Not read again when nothing was written since the last one.
    let as_last = all.last().filter(|v| v.files.iter().map(|f| (&f.path, f.size, f.time)).eq(stamps));
    let same = match as_last {
        Some(v) => Some(v),
        None => {
            let now = hash(&look(files)?);
            all.iter().rev().find(|v| v.hash == now)
        }
    };
    if let Some(v) = same {
        if mark == KEPT && v.mark != KEPT {
            set_mark(dir, v, KEPT)?;
            return Ok(Copied::New);
        }
        return Ok(Copied::Same);
    }
    let v = give(dir, w, st, files, Vec::new(), HERE)?;
    if !mark.is_empty() {
        set_mark(dir, &v, mark)?;
    }
    Ok(Copied::New)
}

fn set_mark(dir: &Path, v: &Version, mark: &str) -> Result<(), String> {
    hub::write(&dir.join(format!("{}.json", v.id)), &Version { mark: mark.into(), ..v.clone() })
}

/// Those to go, of the ones not kept by the user: beyond the last `keep`
/// and the last of each of a few days before, or beyond the room.
fn extra(all: &[Version], keep: usize) -> Vec<String> {
    let (mut n, mut room, mut days) = (0, 0, HashSet::new());
    let mut out = Vec::new();
    for v in all.iter().rev().filter(|v| v.mark != KEPT) {
        n += 1;
        room += v.zip;
        let day = v.time / 86400;
        let stays = n <= keep || (days.len() < DAYS && !days.contains(&day));
        if n > keep && stays {
            days.insert(day);
        } else if n == keep {
            // Its day has one already.
            days.insert(day);
        }
        if !stays || (n > 3 && room > ROOM) {
            out.push(v.id.clone());
        }
    }
    out
}

fn thin(dir: &Path, keep: usize) {
    for id in extra(&versions(dir), keep) {
        let _ = remove(dir, &id);
    }
}

fn remove(dir: &Path, id: &str) -> Result<(), String> {
    for x in ["json", "zip"] {
        let f = dir.join(format!("{id}.{x}"));
        std::fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

/// One to go back to.
#[derive(Clone, Debug)]
pub struct Saved {
    pub v: Version,
    /// In the hub, not on this device.
    pub hub: bool,
}

/// All the game's Saves window tells of.
#[derive(Clone, Debug, Default)]
pub struct Book {
    /// The latest first; the same in both places once.
    pub list: Vec<Saved>,
    /// What is on the disk now, as `Version::hash`.
    pub now: String,
    pub places: Vec<String>,
    pub st: State,
    /// The hub: none when there's no such, or why it is away.
    pub hub: Option<Result<(), String>>,
}

pub fn book(w: &What) -> Book {
    let st = state(w);
    let mut list: Vec<Saved> = versions(&my_copies(w)).into_iter().map(|v| Saved { v, hub: false }).collect();
    let there = hub::active().then(|| history(w));
    let have: HashSet<String> = list.iter().map(|s| s.v.hash.clone()).collect();
    if let Some(Ok(v)) = &there {
        list.extend(v.iter().filter(|v| !have.contains(&v.hash)).map(|v| Saved { v: v.clone(), hub: true }));
    }
    list.sort_by_key(|s| std::cmp::Reverse((s.v.written(), s.v.time)));
    let files = collect(w, &rules_now(w, &st).0);
    Book {
        now: look(&files).map(|f| hash(&f)).unwrap_or_default(),
        list,
        places: places(w),
        st,
        hub: there.map(|r| r.map(drop)),
    }
}

/// Kept for good, or no more.
pub fn keep_copy(w: &What, s: &Saved, on: bool) -> Result<(), String> {
    let _one = BUSY.lock().unwrap();
    set_mark(&my_copies(w), &s.v, if on { KEPT } else { "" })
}

pub fn drop_copy(w: &What, s: &Saved) -> Result<(), String> {
    let _one = BUSY.lock().unwrap();
    if s.hub { Err("?".into()) } else { remove(&my_copies(w), &s.v.id) }
}

/// Go back to this one. What is there now is copied first; achievements
/// earned since stay earned. For the hub it is the newest from now on.
pub fn restore(w: &What, s: &Saved, keep: usize) -> Result<(), String> {
    let _one = BUSY.lock().unwrap();
    let l = hub::local();
    let st = state(w);
    let who = if st.profile.is_empty() { &l.first } else { &st.profile };
    if !l.profile.is_empty() && *who != l.profile {
        return Err(tr("sv_other").into());
    }
    let r = rules_now(w, &st).0;
    let root = hub::active().then(|| hub::reach(&l).ok()).flatten();
    let dir = match (&root, s.hub) {
        (_, false) => my_copies(w),
        (Some(root), true) => dir_of(root, &l.profile, w),
        (None, true) => return Err(tr("sv_away").into()),
    };
    // Thinned only after: the one chosen must not go.
    copy_now(w, UNDO, usize::MAX)?;
    let mut h = root.as_ref().filter(|_| !st.off).map(|root| here(w, root));
    if let Some(h) = &mut h {
        settle(w, h, &r, None)?;
    }
    let earned: Vec<(PathBuf, Vec<u8>)> = collect(w, &w.appid.map(emulators).unwrap_or_default())
        .into_iter()
        .filter(|(n, _)| n.rsplit('/').next().is_some_and(|n| n.to_lowercase().contains("achiev")))
        .filter_map(|(_, p)| Some((p.clone(), std::fs::read(p).ok()?)))
        .collect();
    take(&dir, w, &r, Some(&s.v))?;
    for (p, b) in earned {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(&p, b).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    match &mut h {
        Some(h) => {
            let seen = after_these(versions(&h.dir).iter());
            settle(w, h, &r, Some(seen))?;
        }
        None => set_state(w, |s| s.back = true)?,
    }
    thin(&my_copies(w), keep);
    Ok(())
}

// ----------------------------------------------------- while a game runs

/// What the thread that copies by the clock goes by.
#[derive(Default)]
pub struct Clock {
    pub games: Vec<Game>,
    /// Minutes; 0: none.
    pub every: u32,
    pub keep: usize,
}

/// When each running game was last copied.
#[derive(Default)]
struct Turns(HashMap<String, (What, Option<Duration>)>);

impl Turns {
    /// Those whose turn it is at this moment: just started, the interval
    /// gone by, or just closed.
    fn due(
        &mut self,
        now: Duration,
        running: &HashSet<String>,
        what: impl Fn(&str) -> Option<What>,
        every: impl Fn(&What) -> u32,
    ) -> Vec<(String, What)> {
        let mut out = Vec::new();
        self.0.retain(|k, (w, _)| {
            let on = running.contains(k);
            if !on && every(w) > 0 {
                out.push((k.clone(), w.clone()));
            }
            on
        });
        for k in running {
            if !self.0.contains_key(k)
                && let Some(w) = what(k)
            {
                self.0.insert(k.clone(), (w, None));
            }
            if let Some((w, last)) = self.0.get(k) {
                let m = every(w) as u64 * 60;
                if m > 0 && last.is_none_or(|l| now.saturating_sub(l).as_secs() >= m) {
                    out.push((k.clone(), w.clone()));
                }
            }
        }
        out
    }

    fn done(&mut self, key: &str, now: Duration) {
        if let Some(t) = self.0.get_mut(key) {
            t.1 = Some(now);
        }
    }
}

/// Copies by the clock, for as long as Lenta runs. Its own thread: a window
/// under a game may not be drawn at all.
pub fn watch(clock: std::sync::Arc<Mutex<Clock>>, running: impl Fn() -> HashSet<String> + Send + 'static) {
    let of = clock.clone();
    copies(
        move || clock.lock().map_or((0, 20), |c| (c.every, c.keep)),
        move |k| {
            let g = of.lock().ok()?.games.iter().find(|g| g.key == k).cloned()?;
            What::of(&g)
        },
        running,
    );
}

/// The one being made is done, and no more are begun: before the process
/// goes.
pub fn rest() -> impl Drop {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

/// `set`: every so many minutes (0: none), how many stay.
pub fn copies(
    set: impl Fn() -> (u32, usize) + Send + 'static,
    what: impl Fn(&str) -> Option<What> + Send + 'static,
    running: impl Fn() -> HashSet<String> + Send + 'static,
) {
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let mut turns = Turns::default();
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let on = running();
            if on.is_empty() && turns.0.is_empty() {
                continue;
            }
            let (every, keep) = set();
            let due = turns.due(start.elapsed(), &on, &what, |w| state(w).every.unwrap_or(every));
            for (k, w) in due {
                match copy(&w, "", keep) {
                    Ok(_) => turns.done(&k, start.elapsed()),
                    // Again in a moment.
                    Err(e) => eprintln!("lenta: a copy of the saves of {}: {e}", w.title),
                }
            }
        }
    });
}

// ----------------------------------------------------- found by a session

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub rule: String,
    pub files: usize,
    pub bytes: u64,
}

fn junk(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "temp", "tmp", "logs", "log", "crashes", "crashreportclient", "config", "microsoft", "dxvk", "cef", "webcache",
        "pipelinecaches", "gse saves", "goldberg steamemu saves", "nvidia", "inetcache", "engine", "binaries", "content", "saved_web",
    ]
    .contains(&n.as_str())
        || n.contains("cache")
        || [
            ".log", ".dmp", ".lock", ".tmp", ".ushaderprecache", ".exe", ".dll", ".pak", ".ucas", ".utoc", ".lut", ".reg",
            ".lnk", TMP,
        ]
        .iter()
        .any(|x| n.ends_with(x))
}

/// What changed since then where games write: folders, those named for
/// saves first.
pub fn changed(w: &What, since: u64) -> Vec<Candidate> {
    let since = UNIX_EPOCH + Duration::from_secs(since);
    let base = w.bases.last().cloned().unwrap_or_default();
    let mut found: Vec<(String, u64)> = Vec::new();
    fn walk(dir: &Path, name: &str, since: SystemTime, out: &mut Vec<(String, u64)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (Ok(t), Ok(n)) = (e.file_type(), e.file_name().into_string()) else {
                continue;
            };
            if junk(&n) {
                continue;
            }
            let name = format!("{name}/{n}");
            if t.is_dir() {
                walk(&e.path(), &name, since, out);
            } else if t.is_file()
                && let Ok(m) = e.metadata()
                && m.modified().is_ok_and(|t| t >= since)
            {
                out.push((name, m.len()));
            }
        }
    }
    // Its prefix is not walked twice when it is inside the game's folder.
    let mut roots = vec![("home", w.user()), ("public", w.prefix.join("drive_c/users/Public")), ("programdata", w.prefix.join("drive_c/ProgramData"))];
    if !w.prefix.starts_with(&base) && !base.as_os_str().is_empty() {
        roots.push(("game", base));
    }
    for (t, d) in roots {
        walk(&d, t, since, &mut found);
    }
    let emu = w.appid.map(emulators).unwrap_or_default();
    let mut out: BTreeMap<String, Candidate> = BTreeMap::new();
    for (f, size) in found {
        let r = folder(&f);
        if !sound(&r) || emu.iter().any(|e| under(e, &f)) {
            continue;
        }
        let c = out.entry(r.clone()).or_insert(Candidate { rule: r, files: 0, bytes: 0 });
        c.files += 1;
        c.bytes += size;
    }
    // A folder in another one is a part of it.
    let mut v: Vec<Candidate> = Vec::new();
    for c in out.into_values() {
        match v.iter_mut().find(|p| named(&p.rule) == named(&c.rule) && c.rule.starts_with(&format!("{}/", p.rule))) {
            Some(p) => {
                p.files += c.files;
                p.bytes += c.bytes;
            }
            None => v.push(c),
        }
    }
    // The game itself, just installed.
    v.retain(|c| c.bytes < 200 << 20);
    v.sort_by_key(|c| (!named(&c.rule), c.rule.starts_with("game/"), c.rule.clone()));
    v.truncate(8);
    v
}

fn under(rule: &str, file: &str) -> bool {
    let (r, f): (Vec<&str>, Vec<&str>) = (rule.split('/').collect(), file.split('/').collect());
    f.len() > r.len() && r.iter().zip(&f).all(|(r, f)| fits(r, f))
}

/// "SaveGames", "Saves"; not Unreal's "Saved", which holds everything.
fn saves_name(s: &str) -> bool {
    let s = s.to_lowercase();
    s.contains("save") && s != "saved"
}

fn named(rule: &str) -> bool {
    rule.split('/').any(saves_name)
}

/// The folder a changed file speaks of: the one named for saves, or its
/// own; the file itself when that is a common one.
fn folder(file: &str) -> String {
    let segs: Vec<&str> = file.split('/').collect();
    let dirs = &segs[..segs.len() - 1];
    let to = dirs.iter().position(|s| saves_name(s)).map_or(dirs.len(), |i| i + 1);
    let d = dirs[..to].join("/");
    if sound(&d) { d } else { file.to_string() }
}

/// A folder the user showed, as a rule.
pub fn rule_of(w: &What, dir: &Path) -> Option<String> {
    let dir = dir.canonicalize().ok()?;
    let base = w.base(&[]);
    ["home", "public", "programdata", "game"].iter().find_map(|t| {
        let root = w.root(t, &base)?.canonicalize().ok()?;
        let r = format!("{t}/{}", dir.strip_prefix(root).ok()?.to_str()?);
        sound(&r).then_some(r)
    })
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
