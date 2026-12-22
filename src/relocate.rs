//! Moving a game that isn't Steam's (an own program, one of Lutris's) to
//! another drive or folder: its folder and its Wine prefix. Everything is
//! copied and checked first, then Lenta's and Lutris's records are changed
//! over, and only then the old copy goes; until that nothing is lost by
//! stopping. On one file system it is only renamed.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::game::{Game, Source};
use crate::i18n::tr;
use crate::steamlib::{self, Progress};

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub parts: Vec<Part>,
    pub bytes: u64,
}

/// A folder many things share: not a game's own.
fn shared(d: &Path) -> bool {
    let home = dirs::home_dir().unwrap_or_default();
    let known = [
        dirs::download_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        Some(home.join("Games")),
        Some(home.join("Games/Lenta")),
    ];
    let name = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    !crate::uninstall::deletable(d)
        || known.iter().flatten().any(|k| k == d)
        || ["games", "gog games", "prefixes", "drive_c", "program files", "program files (x86)", "common"]
            .contains(&name.as_str())
        || d.join("steamapps").is_dir()
        || d.join("Prefixes").is_dir()
        || steamlib::is_mount(d)
}

/// What may be the game's whole folder, given the one its program is in;
/// the likeliest first, the others from the inner ones out.
pub fn folders(program_in: &Path) -> Vec<PathBuf> {
    let up: Vec<PathBuf> = program_in
        .ancestors()
        .take_while(|d| !shared(d))
        .map(Path::to_path_buf)
        .collect();
    let Some(mut best) = crate::sources::hydra::game_dir(&program_in.join("game.exe")) else {
        return up;
    };
    // Unreal's: <game>/Engine beside <game>/<name>/Binaries/Win64.
    if let Some(d) = best.parent().filter(|d| d.join("Engine").is_dir()) {
        best = d.to_path_buf();
    }
    if !up.contains(&best) {
        return up;
    }
    let mut out = vec![best.clone()];
    // Only what holds it: less than the game is never moved.
    out.extend(up.into_iter().filter(|d| best.starts_with(d) && *d != best));
    out
}

/// The prefix, when it's one to move: not the user's common ~/.wine, not
/// one of another launcher's own.
fn own_prefix(g: &Game) -> Option<PathBuf> {
    let p = g.prefix.clone()?;
    let common = dirs::home_dir().map(|h| h.join(".wine"));
    (Some(&p) != common.as_ref() && p.join("drive_c").is_dir() && crate::uninstall::deletable(&p)).then_some(p)
}

/// The folders moved: the game's (unless it's in the prefix) and the prefix
/// (unless it's in the game's).
pub fn sources(g: &Game, folder: Option<&Path>) -> Vec<(PathBuf, bool)> {
    let prefix = own_prefix(g);
    let folder = folder.filter(|f| !prefix.as_ref().is_some_and(|p| f.starts_with(p)));
    let prefix = prefix.filter(|p| !folder.is_some_and(|f| p.starts_with(f)));
    folder.map(|f| (f.to_path_buf(), false)).into_iter().chain(prefix.map(|p| (p, true))).collect()
}

/// Where they'd be under `base`.
pub fn parts(sources: &[(PathBuf, bool)], base: &Path) -> Vec<Part> {
    sources
        .iter()
        .map(|(from, prefix)| {
            let name = from.file_name().unwrap_or_default();
            let to = if *prefix { base.join("Prefixes").join(name) } else { base.join(name) };
            Part { from: from.clone(), to }
        })
        .collect()
}

fn existing(p: &Path) -> &Path {
    p.ancestors().find(|a| a.exists()).unwrap_or(Path::new("/"))
}

fn same_drive(p: &Part) -> bool {
    let d = steamlib::dev(&p.from);
    d.is_some() && d == steamlib::dev(existing(&p.to))
}

pub fn plan(sources: &[(PathBuf, bool)], base: &Path) -> Result<Plan, String> {
    let mut parts = parts(sources, base);
    // One of them may be there already.
    parts.retain(|p| p.from != p.to);
    if parts.is_empty() {
        return Err(tr("rl_there").into());
    }
    let mut copied = 0;
    let mut bytes = 0;
    for p in &parts {
        if p.to.starts_with(&p.from) {
            return Err(tr("rl_inside").into());
        }
        if p.to.symlink_metadata().is_ok() {
            return Err(format!("{}: {}", tr("rl_exists"), p.to.display()));
        }
        let has_prefix = p.from.join("dosdevices").is_dir()
            || std::fs::read_dir(&p.from).is_ok_and(|r| r.flatten().any(|e| e.path().join("dosdevices").is_dir()));
        if has_prefix && steamlib::fs_of(existing(&p.to)).is_some_and(|f| steamlib::plain_fs(&f)) {
            return Err(tr("mg_no_links").into());
        }
        let n = steamlib::tree_size(&p.from);
        bytes += n;
        if !same_drive(p) {
            copied += n;
        }
    }
    if copied > 0 && steamlib::space(existing(base)).is_some_and(|(free, _)| free < copied + (1 << 30)) {
        return Err(tr("mg_no_room").into());
    }
    Ok(Plan { parts, bytes })
}

/// The games that have something in what is moved.
pub fn touched<'a>(games: impl Iterator<Item = &'a Game>, sources: &[(PathBuf, bool)]) -> Vec<&'a Game> {
    games
        .filter(|g| {
            [&g.prefix, &g.install_dir]
                .into_iter()
                .flatten()
                .any(|p| sources.iter().any(|(s, _)| p.starts_with(s)))
        })
        .collect()
}

/// Is there a launcher among these whose records Lenta can't change over?
pub fn foreign(games: &[&Game]) -> Option<(Source, String)> {
    games
        .iter()
        .find(|g| !matches!(g.source, Source::Own | Source::Lutris))
        .map(|g| (g.source, g.title.clone()))
}

// ------------------------------------------------------------- the paths

fn moved(p: &Path, parts: &[Part]) -> Option<PathBuf> {
    parts.iter().find_map(|x| {
        let rest = p.strip_prefix(&x.from).ok()?;
        Some(if rest.as_os_str().is_empty() { x.to.clone() } else { x.to.join(rest) })
    })
}

/// The paths in a text (a config, arguments) changed over; only whole ones
/// ("/a/b" isn't in "/a/bc" nor in "/x/a/b").
fn swap(text: &str, parts: &[Part]) -> String {
    let home = dirs::home_dir().unwrap_or_default();
    let mut s = text.to_string();
    for p in parts {
        let to = p.to.display().to_string();
        s = swap_one(&s, &p.from.display().to_string(), &to);
        if let Ok(r) = p.from.strip_prefix(&home) {
            s = swap_one(&s, &format!("~/{}", r.display()), &to);
        }
    }
    s
}

fn swap_one(s: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for (i, _) in s.match_indices(from) {
        let before = s[..i].chars().next_back();
        let after = s[i + from.len()..].chars().next();
        let whole = before.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '.' | '~' | '-' | '_'))
            && after.is_none_or(|c| matches!(c, '/' | '"' | '\'' | '\n' | '\r'));
        if whole && i >= at {
            out += &s[at..i];
            out += to;
            at = i + from.len();
        }
    }
    out + &s[at..]
}

/// A process of Wine's in one of these (a game, or what it left running).
pub(crate) fn in_use(dirs: &[&Path]) -> bool {
    let says = |v: &[u8]| {
        let v = String::from_utf8_lossy(v);
        ["WINEPREFIX=", "STEAM_COMPAT_DATA_PATH="]
            .iter()
            .filter_map(|k| v.strip_prefix(k))
            .any(|p| dirs.iter().any(|d| Path::new(p).starts_with(d)))
    };
    if crate::sandbox::flatpak() {
        // The sandbox has a /proc of its own: the host is asked.
        let mut c = std::process::Command::new("sh");
        c.args(["-c", HOST_PREFIXES]);
        return match crate::sandbox::host(c).output() {
            Ok(o) if o.status.success() => o.stdout.split(|b| *b == b'\n').any(says),
            // Not known: better not to touch it.
            _ => true,
        };
    }
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return false;
    };
    rd.flatten()
        .any(|e| std::fs::read(e.path().join("environ")).is_ok_and(|env| env.split(|b| *b == 0).any(says)))
}

/// The prefixes the user's processes were started with, a line each.
const HOST_PREFIXES: &str = "cat /proc/[0-9]*/environ 2>/dev/null | tr '\\0' '\\n' | grep -aE '^(WINEPREFIX|STEAM_COMPAT_DATA_PATH)=' | sort -u; true";

/// The latest change of a file in it.
pub(crate) fn newest(p: &Path) -> Option<std::time::SystemTime> {
    let m = p.symlink_metadata().ok()?;
    if m.is_dir() {
        std::fs::read_dir(p).ok()?.flatten().filter_map(|e| newest(&e.path())).max()
    } else {
        m.modified().ok()
    }
}

/// Absolute links into what was moved, inside it: to the new place.
fn mend_links(dir: &Path, parts: &[Part]) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            mend_links(&p, parts);
        } else if t.is_symlink()
            && let Ok(to) = std::fs::read_link(&p)
            && let Some(new) = moved(&to, parts)
        {
            let _ = std::fs::remove_file(&p);
            if let Err(e) = std::os::unix::fs::symlink(new, &p) {
                eprintln!("lenta: {}: {e}", p.display());
            }
        }
    }
}

// ----------------------------------------------------------- the records

/// Lenta's and Lutris's records changed over; as they were if one fails.
fn switch(parts: &[Part], lutris: &[PathBuf]) -> Result<(), String> {
    let mut undo: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let r = switch_configs(parts, lutris, &mut undo).and_then(|()| {
        // Last, all of its bases at a time being one's own transaction.
        crate::progs::edit(|s| {
            for p in &mut s.prefixes {
                if let Some(n) = moved(&p.path, parts) {
                    p.path = n;
                }
            }
            for p in &mut s.programs {
                for f in [&mut p.exe, &mut p.prefix] {
                    if let Some(n) = moved(f, parts) {
                        *f = n;
                    }
                }
                p.args = swap(&p.args, parts);
                p.env = swap(&p.env, parts);
            }
        })
        .map(|_| ())
    });
    if r.is_err() {
        for (f, was) in undo {
            let _ = std::fs::write(f, was);
        }
        let back: Vec<Part> = parts.iter().map(|p| Part { from: p.to.clone(), to: p.from.clone() }).collect();
        for root in lutris {
            let _ = lutris_db(&root.join("pga.db"), &back);
        }
    }
    r
}

fn switch_configs(parts: &[Part], lutris: &[PathBuf], undo: &mut Vec<(PathBuf, Vec<u8>)>) -> Result<(), String> {
    for root in lutris {
        for f in lutris_db(&root.join("pga.db"), parts)? {
            for f in crate::sources::lutris::config_places_of(root, &f) {
                let Ok(was) = std::fs::read_to_string(&f) else { continue };
                let new = swap(&was, parts);
                if new == was {
                    continue;
                }
                let tmp = f.with_extension("yml.lenta-tmp");
                std::fs::write(&tmp, new).map_err(|e| format!("{}: {e}", f.display()))?;
                std::fs::rename(&tmp, &f).map_err(|e| format!("{}: {e}", f.display()))?;
                undo.push((f, was.into_bytes()));
            }
        }
    }
    Ok(())
}

/// The games' folders in Lutris's base; the names of all its configs.
fn lutris_db(db: &Path, parts: &[Part]) -> Result<Vec<String>, String> {
    let say = |e: rusqlite::Error| format!("Lutris: {e}");
    let mut c = rusqlite::Connection::open(db).map_err(say)?;
    let t = c.transaction().map_err(say)?;
    let rows: Vec<(i64, Option<String>, Option<String>)> = {
        let mut st = t.prepare("SELECT id, directory, configpath FROM games").map_err(say)?;
        let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(say)?;
        r.collect::<Result<_, _>>().map_err(say)?
    };
    for (id, dir, _) in &rows {
        if let Some(n) = dir.as_ref().filter(|d| !d.is_empty()).and_then(|d| moved(Path::new(d), parts)) {
            t.execute("UPDATE games SET directory = ?1 WHERE id = ?2", (n.display().to_string(), id)).map_err(say)?;
        }
    }
    t.commit().map_err(say)?;
    Ok(rows.into_iter().filter_map(|r| r.2).filter(|c| !c.is_empty()).collect())
}

// --------------------------------------------------------------- the move

/// Do it. Said when all went but the old copy couldn't be deleted.
pub fn run(
    plan: &Plan,
    lutris: &[PathBuf],
    report: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<Option<String>, String> {
    let parts = &plan.parts;
    let from: Vec<&Path> = parts.iter().map(|p| p.from.as_path()).collect();
    if in_use(&from) {
        return Err(tr("mg_close_game").into());
    }
    let (renamed, copied): (Vec<&Part>, Vec<&Part>) = parts.iter().partition(|p| same_drive(p));
    let total: u64 = copied.iter().map(|p| steamlib::tree_size(&p.from)).sum();
    let before: Vec<_> = copied.iter().map(|p| newest(&p.from)).collect();
    let mut done = 0;
    let mut made: Vec<&Part> = Vec::new();
    let mut put: Vec<&Part> = Vec::new();
    let r = (|| {
        for p in parts {
            if let Some(d) = p.to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
        }
        for p in &copied {
            // Someone may have made it since.
            if p.to.symlink_metadata().is_ok() {
                return Err(format!("{}: {}", tr("rl_exists"), p.to.display()));
            }
            made.push(p);
            steamlib::copy_tree(
                &p.from,
                &p.to,
                &mut |n| {
                    done += n;
                    report(Progress { done, total, stage: "mg_copying" });
                },
                cancel,
            )
            .map_err(|e| if e == steamlib::CANCELLED { tr("mg_cancelled").to_string() } else { e })?;
        }
        report(Progress { done: total, total, stage: "rl_checking" });
        for (p, was) in copied.iter().zip(&before) {
            // Played meanwhile: the copy may be without the last save.
            if newest(&p.from) != *was {
                return Err(tr("rl_changed").into());
            }
            if steamlib::tree_size(&p.from) != steamlib::tree_size(&p.to) {
                return Err(format!("{}: {}", tr("rl_differs"), p.to.display()));
            }
        }
        if in_use(&from) {
            return Err(tr("rl_changed").into());
        }
        for p in &renamed {
            if p.to.symlink_metadata().is_ok() {
                return Err(format!("{}: {}", tr("rl_exists"), p.to.display()));
            }
            std::fs::rename(&p.from, &p.to).map_err(|e| format!("{}: {e}", p.from.display()))?;
            put.push(p);
        }
        switch(parts, lutris)
    })();
    if let Err(e) = r {
        for p in put {
            let _ = std::fs::rename(&p.to, &p.from);
        }
        for p in made {
            let _ = steamlib::remove_any(&p.to);
        }
        return Err(e);
    }
    crate::saves::follow(|p| moved(p, parts));
    let mut left = None;
    for p in parts {
        mend_links(&p.to, parts);
    }
    for p in &copied {
        if let Err(e) = steamlib::remove_any(&p.from) {
            eprintln!("lenta: {e}");
            left = Some(p.from.display().to_string());
        }
    }
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(n: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("lenta-relocate-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn part(a: &str, b: &str) -> Part {
        Part { from: a.into(), to: b.into() }
    }

    #[test]
    fn whole_paths_only() {
        let p = [part("/a/b", "/new")];
        assert_eq!(swap("exe: /a/b/x.exe\nprefix: /a/b\n", &p), "exe: /new/x.exe\nprefix: /new\n");
        assert_eq!(swap("/a/bc /x/a/b/c \"/a/b\"", &p), "/a/bc /x/a/b/c \"/new\"");
        assert_eq!(moved(Path::new("/a/bc"), &p), None);
        assert_eq!(moved(Path::new("/a/b"), &p), Some("/new".into()));
        let home = dirs::home_dir().unwrap();
        let p = [Part { from: home.join("G/x"), to: "/new".into() }];
        assert_eq!(swap("exe: ~/G/x/y.exe", &p), "exe: /new/y.exe");
    }

    #[test]
    fn the_whole_game() {
        let t = tmp("whole");
        let games = t.0.join("Games");
        let bin = games.join("Black Myth/b1/Binaries/Win64");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(games.join("Black Myth/Engine")).unwrap();
        assert_eq!(folders(&bin), [games.join("Black Myth")]);
        // Not known for sure: the inner one first, what holds it after.
        let deep = games.join("Shop/Game/bin/x64");
        fs::create_dir_all(&deep).unwrap();
        assert_eq!(folders(&deep), [games.join("Shop/Game"), games.join("Shop")]);
        // Right in a shared folder: none.
        assert!(folders(&games).is_empty());
    }

    fn lutris(root: &Path, exe: &Path, prefix: &Path) {
        fs::create_dir_all(root.join("games")).unwrap();
        let c = rusqlite::Connection::open(root.join("pga.db")).unwrap();
        c.execute_batch("CREATE TABLE games (id INTEGER, directory TEXT, configpath TEXT)").unwrap();
        c.execute("INSERT INTO games VALUES (1, ?1, 'g-1')", [exe.parent().unwrap().display().to_string()]).unwrap();
        let yml = format!("game:\n  exe: {}\n  prefix: {}\n", exe.display(), prefix.display());
        fs::write(root.join("games/g-1.yml"), yml).unwrap();
    }

    /// Between two real file systems when there are (/dev/shm), a Lutris
    /// game with its prefix inside.
    fn moves(n: &str, base: &Path) {
        let t = tmp(n);
        let game = t.0.join("sh");
        let pfx = game.join("pfx");
        fs::create_dir_all(pfx.join("drive_c")).unwrap();
        fs::create_dir_all(pfx.join("dosdevices")).unwrap();
        fs::write(game.join("G.exe"), vec![7u8; 3 << 20]).unwrap();
        std::os::unix::fs::symlink("../drive_c", pfx.join("dosdevices/c:")).unwrap();
        std::os::unix::fs::symlink(&game, pfx.join("dosdevices/g:")).unwrap();
        // Not of this minute.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let root = t.0.join("lutris");
        lutris(&root, &game.join("G.exe"), &pfx);
        let plan = plan(&[(game.clone(), false)], base).unwrap();
        assert_eq!(plan.bytes, 3 << 20);
        // Data dir's own store isn't touched: only Lutris's side here.
        let to = base.join("sh");
        let undo = &mut Vec::new();
        for p in &plan.parts {
            fs::create_dir_all(p.to.parent().unwrap()).unwrap();
            steamlib::copy_tree(&p.from, &p.to, &mut |_| {}, &AtomicBool::new(false)).unwrap();
        }
        switch_configs(&plan.parts, std::slice::from_ref(&root), undo).unwrap();
        mend_links(&to, &plan.parts);
        let yml = fs::read_to_string(root.join("games/g-1.yml")).unwrap();
        assert_eq!(yml, format!("game:\n  exe: {0}/G.exe\n  prefix: {0}/pfx\n", to.display()));
        let c = rusqlite::Connection::open(root.join("pga.db")).unwrap();
        let d: String = c.query_row("SELECT directory FROM games", [], |r| r.get(0)).unwrap();
        assert_eq!(d, to.display().to_string());
        assert_eq!(fs::read_link(to.join("pfx/dosdevices/g:")).unwrap(), to);
        assert_eq!(fs::read_link(to.join("pfx/dosdevices/c:")).unwrap(), Path::new("../drive_c"));
        assert_eq!(undo.len(), 1);
    }

    #[test]
    fn to_another_place() {
        let b = tmp("base");
        moves("near", &b.0);
        if Path::new("/dev/shm").is_dir() {
            let far = PathBuf::from(format!("/dev/shm/lenta-relocate-{}", std::process::id()));
            fs::create_dir_all(&far).unwrap();
            let _gone = Tmp(far.clone());
            moves("far", &far);
        }
    }

    #[test]
    fn refused() {
        let t = tmp("refused");
        let g = t.0.join("g");
        fs::create_dir_all(&g).unwrap();
        fs::write(g.join("a"), "a").unwrap();
        let s = [(g.clone(), false)];
        assert!(plan(&s, &t.0).is_err(), "it is there");
        assert!(plan(&s, &g.join("in")).is_err(), "into itself");
        fs::create_dir_all(t.0.join("b/g")).unwrap();
        assert!(plan(&s, &t.0.join("b")).is_err(), "something is there");
        assert!(plan(&s, &t.0.join("c")).is_ok());
    }

    /// What the host is asked in a Flatpak finds a prefix in use.
    #[test]
    fn prefixes_in_use() {
        let mine = std::env::temp_dir().join("lenta no such prefix");
        let mut child = std::process::Command::new("sleep").arg("20").env("WINEPREFIX", mine.join("pfx")).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let used = in_use(&[&mine]);
        let o = std::process::Command::new("sh").args(["-c", HOST_PREFIXES]).output().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(used && o.status.success());
        let line = format!("WINEPREFIX={}", mine.join("pfx").display());
        assert!(String::from_utf8_lossy(&o.stdout).lines().any(|l| l == line));
        assert!(!in_use(&[&mine]));
    }
}
