//! What a game needs to run, carried through the hub (hub.rs): how it is
//! set up — its recipe — and the files that takes, so that another device
//! does the same without downloading it again.
//!
//!   profiles/<profile>/recipes/<game>/<device>.json   the recipe
//!   kit/files/<sha256>                                winetricks' downloads
//!   kit/index/<device>.json                           their names
//!   kit/packs/<name>__<device>.{tar.zst,json}         Protons, umu's runtime,
//!                                                     prefixes given by hand
//!
//! As in all of the hub, a device writes only files of its own (or ones
//! named by what is in them), and a pack is taken only whole: its size and
//! sum are in the note beside it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hub;
use crate::i18n::tr;
use crate::progs::{Prefix, Program, Store};
use crate::steamlib::{self, Progress};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub title: String,
    pub device: String,
    pub device_name: String,
    /// "wine", a Proton's folder name, or empty: umu's own.
    pub runner: String,
    /// winetricks'.
    pub verbs: Vec<String>,
    pub args: String,
    pub env: String,
    pub shader_gb: u32,
    pub steam_id: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Proton,
    Runtime,
    Prefix,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    #[serde(skip)]
    pub file: PathBuf,
    pub kind: Kind,
    /// The folder in it.
    pub name: String,
    /// For the runtime: which one it is.
    pub version: String,
    pub device: String,
    pub device_name: String,
    pub time: u64,
    pub size: u64,
    pub sha: String,
    /// Unpacked.
    pub bytes: u64,
    /// A prefix's: its name, and the programs inside it (their paths from
    /// the prefix on).
    pub title: String,
    pub recipe: Recipe,
    pub programs: Vec<Program>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Part {
    path: String,
    size: u64,
    sha: String,
}

// --------------------------------------------------------------- the places

/// The user's own folders, not a sandbox's.
fn home(var: &str, sub: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|_| !crate::sandbox::flatpak())
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(sub))
}

/// winetricks' downloads.
fn tricks_cache() -> PathBuf {
    home("XDG_CACHE_HOME", ".cache").join("winetricks")
}

fn umu_dir() -> PathBuf {
    home("XDG_DATA_HOME", ".local/share").join("umu")
}

fn packs_dir(root: &Path) -> PathBuf {
    root.join("kit/packs")
}

/// Whole ones, the latest first.
pub fn packs(root: &Path) -> Vec<Pack> {
    let mut v: Vec<Pack> = std::fs::read_dir(packs_dir(root))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "json" {
                return None;
            }
            let k: Pack = hub::read(&p)?;
            let file = p.with_extension("tar.zst");
            (file.metadata().ok()?.len() == k.size && one_name(&k.name)).then_some(Pack { file, ..k })
        })
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.time));
    v
}

/// One folder's name, nothing that leads elsewhere.
fn one_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0']) && !s.starts_with('-')
}

pub(crate) fn sum(p: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut h = Sha256::new();
    let mut b = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut b).map_err(|e| format!("{}: {e}", p.display()))?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}

// ------------------------------------------------------------- the recipes

pub(crate) fn recipe_of(s: &Store, p: &Program) -> Recipe {
    let l = hub::local();
    let runner = s.prefix(&p.prefix).map(|x| x.runner.clone()).unwrap_or_default();
    // What speaks of this machine's folders is of no use on another.
    let own = |t: &str| {
        let home = dirs::home_dir().unwrap_or_default().display().to_string();
        let dir = p.exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
        if t.contains(&home) || (!dir.is_empty() && t.contains(&dir)) { String::new() } else { t.to_string() }
    };
    Recipe {
        title: p.title.clone(),
        device: l.device,
        device_name: hub::device_name(),
        runner: Path::new(&runner).file_name().unwrap_or_default().to_string_lossy().to_string(),
        verbs: crate::progs::installed_verbs(&p.prefix).into_iter().collect(),
        args: own(&p.args),
        env: own(&p.env),
        shader_gb: p.shader_gb,
        steam_id: p.steam_id,
    }
}

/// The recipes there are for a game, by its Steam id or its title; other
/// devices' first.
pub fn recipes(root: &Path, appid: Option<u32>, title: &str) -> Vec<Recipe> {
    let l = hub::local();
    let dir = root.join("profiles").join(&l.profile).join("recipes");
    let (id, name) = (hub::game_id(appid, title), hub::game_id(None, title));
    let mut out: Vec<Recipe> = Vec::new();
    for g in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let same = g.file_name().to_string_lossy() == id.as_str();
        for f in std::fs::read_dir(g.path()).into_iter().flatten().flatten() {
            if f.path().extension().is_none_or(|x| x != "json") {
                continue;
            }
            let Some(r) = hub::read::<Recipe>(&f.path()) else { continue };
            if same || hub::game_id(None, &r.title) == name {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| (r.device == l.device, r.device_name.clone()));
    out.dedup();
    out
}

/// Every recipe's Proton, whoever's it is.
fn used(root: &Path) -> HashSet<String> {
    let dirs = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    dirs(root.join("profiles"))
        .into_iter()
        .flat_map(|p| dirs(p.join("recipes")))
        .flat_map(dirs)
        .filter_map(|f| hub::read::<Recipe>(&f))
        .map(|r| r.runner)
        .collect()
}

// ---------------------------------------------------------- the components

/// The folders of winetricks' cache these verbs use; none: can't be told.
fn folders(verbs: &[String], have: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for v in verbs {
        if have.contains(v) {
            out.insert(v.clone());
        } else if ["d3dx", "xact", "xinput", "d3dcompiler_4", "directx", "dsound", "dinput"].iter().any(|p| v.starts_with(p))
            && have.contains("directx9")
        {
            out.insert("directx9".into());
        } else {
            return None;
        }
    }
    Some(out)
}

fn top(path: &str) -> &str {
    path.split('/').next().unwrap_or(path)
}

fn wanted(verbs: &[String], all: &[Part]) -> Vec<Part> {
    let have: BTreeSet<String> = all.iter().map(|p| top(&p.path).to_string()).collect();
    let dirs = folders(verbs, &have);
    all.iter()
        .filter(|p| match &dirs {
            Some(d) => d.contains(top(&p.path)),
            // DXVK and VKD3D are each Proton's own, never put in for a game.
            None => !["dxvk", "vkd3d"].contains(&top(&p.path)),
        })
        .cloned()
        .collect()
}

fn walk(dir: &Path, name: &str, out: &mut Vec<(String, PathBuf, u64)>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (Ok(t), Ok(n)) = (e.file_type(), e.file_name().into_string()) else { continue };
        let name = if name.is_empty() { n } else { format!("{name}/{n}") };
        if t.is_dir() {
            walk(&e.path(), &name, out);
        } else if t.is_file()
            && let Ok(m) = e.metadata()
            && m.len() > 0
        {
            out.push((name, e.path(), m.len()));
        }
    }
}

fn copy_whole(from: &Path, to: &Path) -> Result<(), String> {
    let say = |e: std::io::Error| format!("{}: {e}", to.display());
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(say)?;
    }
    let tmp = to.with_extension(format!("{}.lenta-tmp", std::process::id()));
    let r = std::fs::copy(from, &tmp).and_then(|_| std::fs::rename(&tmp, to)).map_err(say);
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// winetricks' downloads the recipes here speak of, to the hub.
fn give_parts(root: &Path, device: &str, verbs: &[String]) -> Result<(), String> {
    if verbs.is_empty() {
        return Ok(());
    }
    let f = root.join(format!("kit/index/{device}.json"));
    let was: Vec<Part> = hub::read(&f).unwrap_or_default();
    let mut found = Vec::new();
    walk(&tricks_cache(), "", &mut found);
    let names: Vec<Part> = found.iter().map(|(n, _, size)| Part { path: n.clone(), size: *size, sha: String::new() }).collect();
    let want: HashSet<String> = wanted(verbs, &names).into_iter().map(|p| p.path).collect();
    // What it gave before stays known, though the cache was cleaned.
    let mut all: BTreeMap<String, Part> = was.iter().map(|p| (p.path.clone(), p.clone())).collect();
    for (path, file, size) in found.into_iter().filter(|(n, ..)| want.contains(n)) {
        let at = |sha: &str| root.join("kit/files").join(sha);
        if all.get(&path).is_some_and(|p| p.size == size && at(&p.sha).is_file()) {
            continue;
        }
        let sha = sum(&file)?;
        if !at(&sha).is_file() {
            copy_whole(&file, &at(&sha))?;
        }
        all.insert(path.clone(), Part { path, size, sha });
    }
    hub::write(&f, &all.into_values().collect::<Vec<_>>())
}

/// The downloads these verbs take, from the hub to where winetricks looks
/// for them; how many. It checks their sums itself too.
fn take_parts(root: &Path, from: &str, verbs: &[String]) -> usize {
    if verbs.is_empty() {
        return 0;
    }
    let mut lists: Vec<(bool, Vec<Part>)> = std::fs::read_dir(root.join("kit/index"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.path().file_stem()? != from, hub::read(&e.path())?)))
        .collect();
    lists.sort_by_key(|l| l.0);
    let (cache, mut n) = (tricks_cache(), 0);
    for p in lists.iter().flat_map(|(_, l)| wanted(verbs, l)) {
        let to = cache.join(&p.path);
        let straight = Path::new(&p.path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if !straight || to.exists() || !one_name(&p.sha) {
            continue;
        }
        let file = root.join("kit/files").join(&p.sha);
        if sum(&file).is_ok_and(|s| s == p.sha) {
            match copy_whole(&file, &to) {
                Ok(()) => n += 1,
                Err(e) => eprintln!("lenta: {e}"),
            }
        }
    }
    n
}

// --------------------------------------------------------------- the packs

/// Pack `parent/name` for the hub. `stop` is looked at all the while (a
/// game began, the job was cancelled).
fn pack(root: &Path, parent: &Path, leave: &[&str], mut k: Pack, stop: &dyn Fn(u64) -> bool) -> Result<Pack, String> {
    let dir = packs_dir(root);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    k.bytes = steamlib::tree_size(&parent.join(&k.name));
    if steamlib::space(&dir).is_some_and(|(free, _)| free < k.bytes / 2 + (1 << 30)) {
        return Err(tr("mg_no_room").into());
    }
    let l = hub::local();
    k.device = l.device.clone();
    k.device_name = hub::device_name();
    k.time = crate::progs::now();
    let version = if k.version.is_empty() { String::new() } else { format!("-{}", k.version) };
    let stem = format!("{}{version}__{}", k.name, l.device);
    let (file, tmp) = (dir.join(format!("{stem}.tar.zst")), dir.join(format!("{stem}.tar.zst.tmp")));
    let r = (|| {
        let out = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        let mut tar = Command::new("nice");
        tar.args(["-n", "19", "tar", "-C"]).arg(parent);
        for x in leave {
            tar.arg(format!("--exclude={}/{x}", k.name));
        }
        let mut tar = tar
            .args(["-cf", "-", "--"])
            .arg(&k.name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("tar: {e}"))?;
        let from = tar.stdout.take().ok_or("tar")?;
        let zstd = Command::new("nice").args(["-n", "19", "zstd", "-q", "-T0", "-9", "-c"]).stdin(from).stdout(out).spawn();
        let mut zstd = match zstd {
            Ok(z) => z,
            Err(e) => {
                let _ = tar.kill();
                let _ = tar.wait();
                return Err(format!("zstd: {e}"));
            }
        };
        let ok = loop {
            if let Some(st) = zstd.try_wait().map_err(|e| e.to_string())? {
                break st.success();
            }
            if stop(tmp.metadata().map_or(0, |m| m.len())) {
                for c in [&mut tar, &mut zstd] {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                return Err(steamlib::CANCELLED.to_string());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        let whole = tar.wait().is_ok_and(|s| s.success());
        if !ok || !whole {
            return Err(format!("{}: {}", k.name, tr("kit_not_packed")));
        }
        k.size = tmp.metadata().map_err(|e| e.to_string())?.len();
        k.sha = sum(&tmp)?;
        std::fs::rename(&tmp, &file).map_err(|e| e.to_string())?;
        hub::write(&dir.join(format!("{stem}.json")), &k)?;
        Ok(Pack { file: file.clone(), ..k })
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Unpack it into `dest` as `name`: beside first, then put in place whole.
fn unpack(k: &Pack, dest: &Path, name: &str, report: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<PathBuf, String> {
    let to = dest.join(name);
    if to.symlink_metadata().is_ok() {
        return Err(format!("{}: {}", tr("rl_exists"), to.display()));
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    if steamlib::space(dest).is_some_and(|(free, _)| free < k.bytes + (1 << 30)) {
        return Err(tr("mg_no_room").into());
    }
    let say = |stage| report(Progress { done: 0, total: 0, stage });
    say("rl_checking");
    if sum(&k.file)? != k.sha {
        return Err(format!("{}: {}", k.name, tr("sv_broken")));
    }
    say("kit_unpacking");
    let stage = dest.join(format!(".lenta-unpack-{}", std::process::id()));
    let _ = steamlib::remove_any(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let r = (|| {
        let mut c = Command::new("tar")
            .args(["--zstd", "-xf"])
            .arg(&k.file)
            .arg("-C")
            .arg(&stage)
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("tar: {e}"))?;
        loop {
            if let Some(st) = c.try_wait().map_err(|e| e.to_string())? {
                if !st.success() {
                    return Err(format!("{}: {}", k.name, tr("sv_broken")));
                }
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = c.kill();
                let _ = c.wait();
                return Err(tr("mg_cancelled").to_string());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::fs::rename(stage.join(&k.name), &to).map_err(|e| format!("{}: {e}", to.display()))
    })();
    let _ = steamlib::remove_any(&stage);
    r.map(|()| to)
}

/// umu's runtime: (its folder, which one it is).
fn runtimes() -> Vec<(String, String)> {
    std::fs::read_dir(umu_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            if !n.starts_with("steamrt") || !e.path().join(".installed.ok").is_file() {
                return None;
            }
            let v = std::fs::read_dir(e.path()).ok()?.flatten().find_map(|d| {
                let d = d.file_name().into_string().ok()?;
                d.split_once("_platform_").map(|(_, v)| v.to_string())
            })?;
            Some((n, v))
        })
        .collect()
}

/// Given to the hub after a look at the games: the recipes, the downloads,
/// and with `big` the Protons they use and umu's runtime. `busy`: a game
/// runs, the packing waits for another time.
pub fn give(whats: &[(Program, Option<u32>)], big: bool, busy: &dyn Fn() -> bool) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let Ok(_one) = ONE.try_lock() else {
        return Ok(());
    };
    let l = hub::local();
    let root = hub::reach(&l)?;
    let s = Store::load();
    let mut verbs = BTreeSet::new();
    let mut protons: BTreeMap<String, PathBuf> = BTreeMap::new();
    let tools = crate::protonup::tools_dir();
    let mut umu = false;
    for (p, appid) in whats {
        let r = recipe_of(&s, p);
        let f = root
            .join("profiles")
            .join(&l.profile)
            .join("recipes")
            .join(hub::game_id(*appid, &p.title))
            .join(format!("{}.json", l.device));
        hub::write(&f, &r)?;
        verbs.extend(r.verbs);
        let runner = s.prefix(&p.prefix).map(|x| PathBuf::from(&x.runner)).unwrap_or_default();
        umu |= r.runner != "wine";
        // Steam's own Protons are Steam's to fetch.
        if tools.as_ref().is_some_and(|t| runner.parent() == Some(t)) && runner.join("proton").is_file() {
            protons.insert(r.runner, runner);
        }
    }
    give_parts(&root, &l.device, &verbs.into_iter().collect::<Vec<_>>())?;
    if !big {
        return Ok(());
    }
    let stop = |_| busy();
    let there = packs(&root);
    for (name, dir) in protons {
        if busy() {
            return Ok(());
        }
        if there.iter().any(|k| k.kind == Kind::Proton && k.name == name) {
            continue;
        }
        let Some(parent) = dir.parent() else { continue };
        match pack(&root, parent, &[], Pack { name, ..Default::default() }, &stop) {
            Err(e) if e == steamlib::CANCELLED => return Ok(()),
            r => drop(r?),
        }
    }
    for (name, version) in runtimes().into_iter().filter(|_| umu) {
        if there.iter().any(|k| k.kind == Kind::Runtime && k.name == name && k.version >= version) {
            continue;
        }
        let k = Pack { kind: Kind::Runtime, name, version, ..Default::default() };
        match pack(&root, &umu_dir(), &["var"], k, &stop) {
            Err(e) if e == steamlib::CANCELLED => return Ok(()),
            r => drop(r?),
        }
    }
    tidy(&root, &l.device);
    Ok(())
}

/// This device's own packs nothing needs any more: a Proton no recipe
/// names, a runtime there is a later one of.
fn tidy(root: &Path, device: &str) {
    let (used, all) = (used(root), packs(root));
    for k in all.iter().filter(|k| k.device == device) {
        let old = match k.kind {
            Kind::Proton => !used.contains(&k.name),
            Kind::Runtime => all.iter().any(|o| o.kind == Kind::Runtime && o.name == k.name && o.version > k.version),
            Kind::Prefix => false,
        };
        if old {
            let _ = drop_pack(k);
        }
    }
}

/// The note first: without it the rest isn't seen.
pub(crate) fn drop_pack(k: &Pack) -> Result<(), String> {
    for f in [note_of(&k.file), k.file.clone()] {
        std::fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

/// "x.tar.zst" → "x.json".
fn note_of(file: &Path) -> PathBuf {
    file.with_extension("").with_extension("json")
}

// ------------------------------------------------------------- setting up

/// What runs a recipe's game here: found, taken from the hub, or
/// downloaded.
pub fn runner(root: Option<&Path>, name: &str, report: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<String, String> {
    if name.is_empty() || name == "wine" {
        return Ok(name.to_string());
    }
    let here = || {
        crate::progs::runners()
            .into_iter()
            .find(|r| Path::new(&r.id).file_name().is_some_and(|n| n == name))
            .map(|r| r.id)
    };
    if let Some(id) = here() {
        return Ok(id);
    }
    let dest = crate::protonup::tools_dir().ok_or("Steam not found")?;
    let kept = root.map(packs).unwrap_or_default().into_iter().find(|k| k.kind == Kind::Proton && k.name == name);
    if let Some(k) = kept {
        match unpack(&k, &dest, name, report, cancel) {
            Ok(d) => return Ok(d.display().to_string()),
            Err(e) if cancel.load(Ordering::Relaxed) => return Err(e),
            Err(e) => eprintln!("lenta: {e}"),
        }
    }
    let r = crate::protonup::by_folder(name).ok_or_else(|| format!("{}: {name}", tr("kit_no_proton")))?;
    let d = crate::protonup::install(&r, cancel, &|p| {
        report(Progress {
            done: p.done,
            total: p.total,
            stage: if p.unpacking { "kit_unpacking" } else { "kit_downloading" },
        })
    })?;
    Ok(d.display().to_string())
}

/// umu's runtime from the hub, when there's none here (umu looks for a
/// later one itself).
fn runtime(root: &Path, report: &dyn Fn(Progress), cancel: &AtomicBool) {
    let here: HashSet<String> = runtimes().into_iter().map(|r| r.0).collect();
    let mut seen = HashSet::new();
    let mut all = packs(root);
    all.sort_by(|a, b| b.version.cmp(&a.version));
    for k in all.iter().filter(|k| k.kind == Kind::Runtime) {
        if here.contains(&k.name) || !seen.insert(&k.name) || umu_dir().join(&k.name).exists() {
            continue;
        }
        if let Err(e) = unpack(k, &umu_dir(), &k.name, report, cancel) {
            eprintln!("lenta: {e}");
        }
    }
}

/// Make the prefix as the recipe says. What it is run with, and what of
/// the libraries didn't go in.
pub fn cook(
    r: &Recipe,
    name: &str,
    path: &Path,
    report: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<(Prefix, Option<String>), String> {
    let root = hub::reach(&hub::local()).ok();
    let runner = runner(root.as_deref(), &r.runner, report, cancel)?;
    if let Some(root) = &root {
        if runner != "wine" {
            runtime(root, report, cancel);
        }
        report(Progress { stage: "kit_parts", ..Default::default() });
        take_parts(root, &r.device, &r.verbs);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(tr("mg_cancelled").into());
    }
    let p = Prefix { name: name.to_string(), path: path.to_path_buf(), runner };
    report(Progress { stage: "pg_making_prefix", ..Default::default() });
    crate::progs::make_prefix(&p)?;
    let mut left = None;
    if !r.verbs.is_empty() {
        report(Progress { stage: "kit_parts", ..Default::default() });
        let t = crate::progs::Tricks::Prefix { name: p.name.clone(), path: p.path.clone(), runner: p.runner.clone() };
        left = crate::progs::install(&t, &r.verbs).err();
    }
    Ok((p, left))
}

// --------------------------------------------------------- whole prefixes

/// A prefix as it is, by hand.
pub fn give_prefix(p: &Prefix, report: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<Pack, String> {
    let l = hub::local();
    let root = hub::reach(&l)?;
    let s = Store::load();
    let mine: Vec<&Program> = s.programs.iter().filter(|x| x.prefix == p.path).collect();
    let recipe = mine.first().map(|x| recipe_of(&s, x)).unwrap_or_else(|| Recipe {
        runner: Path::new(&p.runner).file_name().unwrap_or_default().to_string_lossy().to_string(),
        ..Default::default()
    });
    let programs = mine
        .iter()
        .filter_map(|x| {
            let exe = x.exe.strip_prefix(&p.path).ok()?.to_path_buf();
            let r = recipe_of(&s, x);
            Some(Program { exe, prefix: PathBuf::new(), args: r.args, env: r.env, last_played: 0, ..(*x).clone() })
        })
        .collect();
    let (Some(parent), Some(name)) = (p.path.parent(), p.path.file_name()) else {
        return Err("?".into());
    };
    let k = Pack {
        kind: Kind::Prefix,
        name: name.to_string_lossy().to_string(),
        title: p.name.clone(),
        recipe,
        programs,
        ..Default::default()
    };
    pack(&root, parent, &[], k, &|done| {
        report(Progress { done, total: 0, stage: "kit_packing" });
        cancel.load(Ordering::Relaxed)
    })
    .map_err(|e| if e == steamlib::CANCELLED { tr("mg_cancelled").to_string() } else { e })
}

pub fn prefixes() -> Vec<Pack> {
    let l = hub::local();
    let Ok(root) = hub::reach(&l) else {
        return Vec::new();
    };
    packs(&root).into_iter().filter(|k| k.kind == Kind::Prefix).collect()
}

/// A whole prefix put here, with what runs it; the programs in it.
pub fn take_prefix(k: &Pack, path: &Path, report: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<(Prefix, Vec<Program>), String> {
    let root = hub::reach(&hub::local())?;
    let runner = runner(Some(&root), &k.recipe.runner, report, cancel)?;
    if runner != "wine" {
        runtime(&root, report, cancel);
    }
    let (Some(dest), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Err("?".into());
    };
    let path = unpack(k, dest, name, report, cancel)?;
    let programs = k
        .programs
        .iter()
        .filter(|p| p.exe.components().all(|c| matches!(c, std::path::Component::Normal(_))))
        .map(|p| Program { id: 0, exe: path.join(&p.exe), prefix: path.clone(), added: 0, ..p.clone() })
        .collect();
    let name = if k.title.is_empty() { k.name.clone() } else { k.title.clone() };
    Ok((Prefix { name, path, runner }, programs))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn what_the_verbs_take() {
        let all: Vec<Part> = ["vcrun2022/a.exe", "directx9/b.exe", "d3dcompiler_47/c.dll", "dxvk/d.tar", "dotnet48/e.exe"]
            .iter()
            .map(|p| Part { path: p.to_string(), ..Default::default() })
            .collect();
        let got = |v: &[&str]| wanted(&s(v), &all).into_iter().map(|p| p.path).collect::<Vec<_>>();
        assert_eq!(got(&["vcrun2022", "d3dx9", "xact"]), ["vcrun2022/a.exe", "directx9/b.exe"]);
        // Not known which: all but the Protons' own.
        assert_eq!(got(&["whatever"]).len(), 4);
        assert_eq!(got(&[]).len(), 0);
    }

    #[test]
    fn names() {
        assert!(one_name("GE-Proton11-16-x86_64"));
        for bad in ["", ".", "..", "a/b", "-x", "a\\b"] {
            assert!(!one_name(bad), "{bad}");
        }
        assert_eq!(note_of(Path::new("/k/GE-Proton11.0-1__ab.tar.zst")), Path::new("/k/GE-Proton11.0-1__ab.json"));
    }

    #[test]
    fn packed_and_unpacked() {
        let t = std::env::temp_dir().join(format!("lenta-kit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (root, from, to) = (t.join("hub"), t.join("from"), t.join("to"));
        std::fs::create_dir_all(from.join("P 1/var")).unwrap();
        std::fs::write(from.join("P 1/proton"), "x").unwrap();
        std::fs::write(from.join("P 1/var/junk"), "x").unwrap();
        std::os::unix::fs::symlink("proton", from.join("P 1/link")).unwrap();
        let k = pack(&root, &from, &["var"], Pack { name: "P 1".into(), ..Default::default() }, &|_| false).unwrap();
        assert_eq!(packs(&root), [k.clone()]);
        let no = AtomicBool::new(false);
        let d = unpack(&k, &to, "P 1", &|_| {}, &no).unwrap();
        assert_eq!(std::fs::read(d.join("link")).unwrap(), b"x");
        assert!(!d.join("var").exists());
        assert!(unpack(&k, &to, "P 1", &|_| {}, &no).is_err(), "it is there");
        // Damaged, of the same size: not taken, nothing left behind.
        let mut b = std::fs::read(&k.file).unwrap();
        b[20] ^= 1;
        std::fs::write(&k.file, &b).unwrap();
        assert!(unpack(&k, &to, "P 2", &|_| {}, &no).is_err());
        // Not whole yet: not seen.
        std::fs::write(&k.file, &b[..10]).unwrap();
        assert!(packs(&root).is_empty());
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
        assert!(pack(&root, &from, &[], Pack { name: "P 1".into(), ..Default::default() }, &|_| true).is_err());
        std::fs::remove_dir_all(t).unwrap();
    }
}
