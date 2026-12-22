//! Whole games in the hub: copied or moved there, and from there to any
//! device. Own programs only.
//!
//!   games/<game>__<device>/game.json        what it is, whole or not yet
//!   games/<game>__<device>/<folder>/…       the game's folder as it is
//!
//! A game that lives inside its prefix goes with all of it, as a prefix's
//! pack (kit.rs). Moving is copying, a look that all is there, and only
//! then deleting; the game stays in Lenta's list, to be brought back.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::hub;
use crate::i18n::tr;
use crate::kit::{self, Pack, Recipe};
use crate::progs::{Prefix, Program, Store};
use crate::steamlib::{self, Progress};

const NOTE: &str = "game.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copy {
    /// games/<game>__<device>.
    #[serde(skip)]
    pub dir: PathBuf,
    /// Not a folder: a prefix's pack.
    #[serde(skip)]
    pub pack: Option<Pack>,
    /// All of it is there.
    pub whole: bool,
    pub title: String,
    pub folder: String,
    /// The program, from the folder on.
    pub exe: PathBuf,
    pub recipe: Recipe,
    pub device: String,
    pub device_name: String,
    pub time: u64,
    pub bytes: u64,
}

fn one_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', '\0'])
}

fn inside(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// The games there, by name.
pub fn list() -> Result<Vec<Copy>, String> {
    let root = hub::reach(&hub::local())?;
    let mut v: Vec<Copy> = std::fs::read_dir(root.join("games"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let c: Copy = hub::read(&dir.join(NOTE))?;
            (one_name(&c.folder) && inside(&c.exe) && dir.join(&c.folder).is_dir()).then_some(Copy { dir, ..c })
        })
        .collect();
    for k in kit::packs(&root) {
        let Some(p) = k.programs.first().filter(|_| k.kind == kit::Kind::Prefix) else {
            continue;
        };
        v.push(Copy {
            whole: true,
            title: p.title.clone(),
            folder: k.name.clone(),
            exe: p.exe.clone(),
            recipe: k.recipe.clone(),
            device: k.device.clone(),
            device_name: k.device_name.clone(),
            time: k.time,
            bytes: k.bytes,
            dir: PathBuf::new(),
            pack: Some(k),
        });
    }
    v.sort_by_key(|c| (c.title.to_lowercase(), std::cmp::Reverse(c.time)));
    Ok(v)
}

/// Those of one game.
pub fn of(title: &str) -> Vec<Copy> {
    let id = hub::game_id(None, title);
    list().unwrap_or_default().into_iter().filter(|c| hub::game_id(None, &c.title) == id).collect()
}

// --------------------------------------------------------------- copying

#[derive(Debug, PartialEq)]
enum Thing {
    Dir,
    File(u64),
    Link(PathBuf),
}

fn tree(dir: &Path) -> Result<BTreeMap<PathBuf, Thing>, String> {
    fn walk(top: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Thing>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let (p, m) = (e.path(), e.metadata()?);
            let rel = p.strip_prefix(top).unwrap_or(&p).to_path_buf();
            if m.is_dir() {
                out.insert(rel, Thing::Dir);
                walk(top, &p, out)?;
            } else if m.is_symlink() {
                out.insert(rel, Thing::Link(std::fs::read_link(&p)?));
            } else if m.is_file() {
                out.insert(rel, Thing::File(m.len()));
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(out)
}

fn time_of(p: &Path) -> Option<SystemTime> {
    p.metadata().ok()?.modified().ok()
}

/// The same moment, as far as exFAT can tell.
fn same_time(a: &Path, b: &Path) -> bool {
    let (Some(a), Some(b)) = (time_of(a), time_of(b)) else {
        return false;
    };
    a.duration_since(b).unwrap_or_else(|e| e.duration()) <= Duration::from_secs(2)
}

/// Make `dst` as `src` is: what is the same there already isn't copied
/// again, what isn't in `src` goes. Checked at the end.
fn mirror(src: &Path, dst: &Path, report: &dyn Fn(Progress), cancel: &AtomicBool) -> Result<(), String> {
    let say = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    std::fs::create_dir_all(dst).map_err(|e| say(dst, e))?;
    let (from, there) = (tree(src)?, tree(dst)?);
    for (p, t) in there.iter().rev() {
        let keep = match (from.get(p), t) {
            (Some(Thing::File(_)), Thing::File(_)) => true,
            (a, b) => a == Some(b),
        };
        if !keep {
            steamlib::remove_any(&dst.join(p))?;
        }
    }
    let todo: Vec<(&PathBuf, u64)> = from
        .iter()
        .filter_map(|(p, t)| match t {
            Thing::File(n) if there.get(p) != Some(t) || !same_time(&src.join(p), &dst.join(p)) => Some((p, *n)),
            _ => None,
        })
        .collect();
    let total: u64 = todo.iter().map(|t| t.1).sum();
    if steamlib::space(dst).is_some_and(|(free, _)| free < total + (1 << 30)) {
        return Err(tr("mg_no_room").into());
    }
    for (p, t) in &from {
        let to = dst.join(p);
        match t {
            Thing::Dir => std::fs::create_dir_all(&to).map_err(|e| say(&to, e))?,
            Thing::Link(l) if to.symlink_metadata().is_err() => {
                std::os::unix::fs::symlink(l, &to).map_err(|e| say(&to, e))?
            }
            _ => {}
        }
    }
    let mut done = 0;
    for (p, _) in todo {
        let (a, b) = (src.join(p), dst.join(p));
        let time = time_of(&a);
        steamlib::copy_file(
            &a,
            &b,
            &mut |n| {
                done += n;
                report(Progress { done, total, stage: "mg_copying" });
            },
            cancel,
        )
        .map_err(|e| if e == steamlib::CANCELLED { tr("mg_cancelled").to_string() } else { e })?;
        // Last: one half copied is not taken for the same.
        if let (Some(t), Ok(f)) = (time, std::fs::File::options().append(true).open(&b)) {
            let _ = f.set_modified(t);
        }
    }
    report(Progress { done: total, total, stage: "rl_checking" });
    let (a, b) = (tree(src)?, tree(dst)?);
    let times = a.iter().all(|(p, t)| !matches!(t, Thing::File(_)) || same_time(&src.join(p), &dst.join(p)));
    if a != b || !times {
        return Err(tr("rl_differs").into());
    }
    Ok(())
}

// ------------------------------------------------------------ to the hub

/// The game to the hub; with `away` it goes from here once it is there.
/// `folder`: the whole game, none when it's in its prefix.
pub fn give(
    p: &Program,
    folder: Option<&Path>,
    away: bool,
    report: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let l = hub::local();
    let root = hub::reach(&l)?;
    let s = Store::load();
    let gone = folder.unwrap_or(&p.prefix);
    if gone.starts_with(&root) || root.starts_with(gone) {
        return Err(tr("rl_inside").into());
    }
    let busy = || crate::relocate::in_use(&[gone, &p.prefix]);
    if busy() {
        return Err(tr("mg_close_game").into());
    }
    if away
        && let Some(o) = s
            .programs
            .iter()
            .find(|o| o.id != p.id && (o.exe.starts_with(gone) || (folder.is_none() && o.prefix == p.prefix)))
    {
        return Err(format!("{}: {}", tr("gh_shared"), o.title));
    }
    let before = crate::relocate::newest(gone);
    let Some(folder) = folder else {
        let pfx = s.prefix(&p.prefix).cloned().unwrap_or(Prefix {
            name: p.title.clone(),
            path: p.prefix.clone(),
            runner: String::new(),
        });
        let k = kit::give_prefix(&pfx, report, cancel)?;
        if away {
            report(Progress { stage: "rl_checking", ..Default::default() });
            if busy() || crate::relocate::newest(gone) != before {
                return Err(tr("gh_changed").into());
            }
            if kit::sum(&k.file)? != k.sha {
                return Err(tr("rl_differs").into());
            }
            steamlib::remove_any(gone)?;
        }
        return Ok(());
    };
    let name = folder.file_name().and_then(|n| n.to_str()).ok_or("?")?.to_string();
    let exe = p.exe.strip_prefix(folder).map_err(|_| "?")?.to_path_buf();
    let dir = root.join("games").join(format!("{}__{}", hub::game_id(None, &p.title), l.device));
    let new = !dir.exists();
    let mut c = Copy {
        dir: dir.clone(),
        pack: None,
        whole: false,
        title: p.title.clone(),
        folder: name.clone(),
        exe,
        recipe: kit::recipe_of(&s, p),
        device: l.device,
        device_name: hub::device_name(),
        time: crate::progs::now(),
        bytes: steamlib::tree_size(folder),
    };
    let r = (|| {
        // Not whole till it is.
        hub::write(&dir.join(NOTE), &c)?;
        mirror(folder, &dir.join(&name), report, cancel)?;
        if busy() || crate::relocate::newest(folder) != before {
            return Err(tr("gh_changed").to_string());
        }
        c.whole = true;
        hub::write(&dir.join(NOTE), &c)
    })();
    if let Err(e) = r {
        // Begun now: nothing of it stays. An earlier one is gone on with
        // the next time.
        if new {
            let _ = steamlib::remove_any(&dir);
        }
        return Err(e);
    }
    if away {
        steamlib::remove_any(folder)?;
    }
    Ok(())
}

/// Gone from the hub.
pub fn drop_copy(c: &Copy) -> Result<(), String> {
    let root = hub::reach(&hub::local())?;
    match &c.pack {
        Some(k) => kit::drop_pack(k),
        None if c.dir.parent() == Some(&root.join("games")) => steamlib::remove_any(&c.dir),
        None => Err("?".into()),
    }
}

// ----------------------------------------------------------- from the hub

/// The game of the list this is a copy of, its files not here.
fn missing<'a>(s: &'a Store, c: &Copy) -> Option<&'a Program> {
    let id = hub::game_id(None, &c.title);
    s.programs.iter().find(|p| !p.exe.is_file() && hub::game_id(None, &p.title) == id)
}

/// The game from the hub into `base`, with a prefix as its recipe says when
/// it has none here; with `away` it goes from the hub after. What of the
/// libraries didn't go in.
pub fn take(
    c: &Copy,
    base: &Path,
    prefix: &Path,
    away: bool,
    report: &dyn Fn(Progress),
    cancel: &AtomicBool,
) -> Result<Option<String>, String> {
    if !c.whole {
        return Err(tr("gh_part").into());
    }
    let s = Store::load();
    let was = missing(&s, c).cloned();
    if let Some(k) = &c.pack {
        let (p, programs) = kit::take_prefix(k, &base.join("Prefixes").join(&c.folder), report, cancel)?;
        crate::saves::forget(&p.path);
        crate::progs::edit(|s| {
            s.prefixes.retain(|x| was.as_ref().is_none_or(|w| x.path != w.prefix || x.path.exists()));
            s.prefixes.push(p);
            for x in programs {
                put(s, was.as_ref().filter(|w| w.title == x.title), x);
            }
        })?;
    } else {
        let to = base.join(&c.folder);
        if to.symlink_metadata().is_ok() {
            return Err(format!("{}: {}", tr("rl_exists"), to.display()));
        }
        // The prefix first: what can go wrong there does before the long
        // copying.
        let kept = was.as_ref().filter(|w| w.prefix.join("drive_c").is_dir()).map(|w| w.prefix.clone());
        let (made, left) = match &kept {
            Some(_) => (None, None),
            None => {
                let (p, left) = kit::cook(&c.recipe, &c.title, prefix, report, cancel)?;
                (Some(p), left)
            }
        };
        let stage = base.join(format!(".lenta-{}", c.folder));
        let r = mirror(&c.dir.join(&c.folder), &stage, report, cancel)
            .and_then(|()| std::fs::rename(&stage, &to).map_err(|e| format!("{}: {e}", to.display())))
            .and_then(|()| {
                // Before it can be started.
                crate::saves::forget(kept.as_deref().unwrap_or(prefix));
                let r = &c.recipe;
                let x = Program {
                    title: c.title.clone(),
                    exe: to.join(&c.exe),
                    prefix: kept.unwrap_or_else(|| prefix.to_path_buf()),
                    args: r.args.clone(),
                    env: r.env.clone(),
                    shader_gb: r.shader_gb,
                    steam_id: r.steam_id,
                    ..Default::default()
                };
                let made = made.clone();
                crate::progs::edit(|s| {
                    s.prefixes.extend(made);
                    put(s, was.as_ref(), x);
                })
                .map(|_| ())
            });
        if let Err(e) = r {
            let _ = steamlib::remove_any(&stage);
            if let Some(p) = made {
                let _ = steamlib::remove_any(&p.path);
            }
            return Err(e);
        }
        if away {
            drop_copy(c)?;
        }
        return Ok(left);
    }
    if away {
        drop_copy(c)?;
    }
    Ok(None)
}

/// In the place of the one whose files were not here, its own settings
/// kept, or a new one.
fn put(s: &mut Store, was: Option<&Program>, x: Program) {
    match was.and_then(|w| s.programs.iter_mut().find(|p| p.id == w.id)) {
        Some(p) => {
            p.exe = x.exe;
            p.prefix = x.prefix;
        }
        None => drop(s.add_program(x)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn only_what_changed() {
        let t = std::env::temp_dir().join(format!("lenta-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (a, b) = (t.join("a"), t.join("b"));
        std::fs::create_dir_all(a.join("d/empty")).unwrap();
        std::fs::write(a.join("d/one"), "one").unwrap();
        std::fs::write(a.join("two"), "two!").unwrap();
        std::os::unix::fs::symlink("two", a.join("l")).unwrap();
        let no = AtomicBool::new(false);
        let copied = AtomicU64::new(0);
        let go = || {
            copied.store(0, Ordering::Relaxed);
            mirror(&a, &b, &|p| copied.store(p.done, Ordering::Relaxed), &no).unwrap();
            assert_eq!(tree(&a).unwrap(), tree(&b).unwrap());
            copied.load(Ordering::Relaxed)
        };
        assert_eq!(go(), 7);
        assert_eq!(go(), 0);
        // One changed though as long, one gone, a file where a folder was.
        std::fs::write(a.join("d/one"), "ONE").unwrap();
        let f = std::fs::File::options().append(true).open(a.join("d/one")).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
        std::fs::remove_file(a.join("l")).unwrap();
        std::fs::remove_dir(a.join("d/empty")).unwrap();
        std::fs::write(a.join("d/empty"), "").unwrap();
        assert_eq!(go(), 3);
        assert_eq!(std::fs::read(b.join("d/one")).unwrap(), b"ONE");
        assert!(mirror(&a, &t.join("c"), &|_| {}, &AtomicBool::new(true)).is_err());
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn paths_stay_inside() {
        assert!(inside(Path::new("bin/g.exe")));
        for bad in ["", "/x", "../x", "a/../../x"] {
            assert!(!inside(Path::new(bad)), "{bad}");
        }
    }
}
