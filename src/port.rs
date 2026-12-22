//! A game of Lutris's or Hydra's made Lenta's own: the same files in the
//! same prefix, run by the same Proton, where they are. Its time, diary,
//! covers and places in collections come along; in the launcher it stays in
//! the library, not installed.

use std::path::{Path, PathBuf};

use crate::game::{Game, Source};
use crate::i18n::tr;
use crate::launch::words;
use crate::progs::{Prefix, Program, Runner, Store};

/// How the launcher runs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub exe: PathBuf,
    pub prefix: PathBuf,
    /// As a prefix stores it; none: not known here, the user is asked.
    pub runner: Option<String>,
    /// What the launcher calls it.
    pub runner_name: String,
    pub args: String,
    pub env: String,
    /// What Lenta has no place for.
    pub lost: Vec<String>,
}

/// Is it a game that can be?
pub fn can(g: &Game) -> bool {
    g.installed
        && match g.source {
            // Its runner: native games have nothing to run them here.
            Source::Lutris => g.sub.as_deref() == Some("wine"),
            Source::Hydra => true,
            _ => false,
        }
}

/// A word for `Program::args` and `env` (progs::split_args); none for one
/// they can't hold.
fn word(s: &str) -> Option<String> {
    if s.contains(['"', '\n']) {
        None
    } else if s.is_empty() || s.contains(char::is_whitespace) {
        Some(format!("\"{s}\""))
    } else {
        Some(s.to_string())
    }
}

/// Steam-like options ("NAME=1 wrapper %command% -arg") put in their places.
fn options(line: &str, s: &mut Setup) {
    let w = words(line);
    let (before, after) = match w.iter().position(|x| x == "%command%") {
        Some(i) => (&w[..i], &w[i + 1..]),
        None => (&w[..0], &w[..]),
    };
    let mut env: Vec<String> = Vec::new();
    let mut rest: Vec<&str> = Vec::new();
    for x in before {
        let var = x
            .split_once('=')
            .is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
        match word(x) {
            Some(q) if rest.is_empty() && var => env.push(q),
            _ if x == "mangohud" => env.push("MANGOHUD=1".into()),
            _ if x == "env" => {}
            _ => rest.push(x),
        }
    }
    if !rest.is_empty() {
        s.lost.push(rest.join(" "));
    }
    let mut args = Vec::new();
    for x in after {
        match word(x) {
            Some(q) => args.push(q),
            None => s.lost.push(x.clone()),
        }
    }
    s.args = args.join(" ");
    s.env = env.join(" ");
}

fn add_env(s: &mut Setup, kv: &str) {
    if let Some(q) = word(kv)
        && !crate::progs::split_args(&s.env).iter().any(|x| x.split('=').next() == kv.split('=').next())
    {
        s.env = format!("{} {q}", s.env).trim().to_string();
    }
}

/// Lutris's name of a Wine or Proton as one of ours.
fn runner(version: &str, all: &[Runner]) -> Option<String> {
    let v = version.trim().to_lowercase();
    if v == "system" || v.starts_with("winehq") {
        return Some("wine".into());
    }
    let folder = |r: &Runner| Path::new(&r.id).file_name().map(|n| n.to_string_lossy().to_lowercase());
    if let Some(r) = all.iter().find(|r| r.id.starts_with('/') && (folder(r).as_ref() == Some(&v) || r.name.to_lowercase() == v)) {
        return Some(r.id.clone());
    }
    // "GE-Proton (Latest)": umu's word for the newest.
    if v == "ge-proton" || v.starts_with("ge-proton (") {
        let num = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect::<Vec<u32>>();
        return all
            .iter()
            .filter(|r| folder(r).is_some_and(|f| f.starts_with("ge-proton")))
            .max_by_key(|r| num(&folder(r).unwrap_or_default()))
            .map(|r| r.id.clone());
    }
    None
}

pub fn lutris(yml: &serde_yaml::Value, dir: Option<&Path>, home: &Path, all: &[Runner]) -> Result<Setup, String> {
    let text = |a: &str, b: &str| {
        let v = yml.get(a)?.get(b)?.as_str()?.trim();
        (!v.is_empty()).then(|| v.to_string())
    };
    let path = |v: String| match v.strip_prefix("~/") {
        Some(r) => home.join(r),
        None => PathBuf::from(v),
    };
    let exe = path(text("game", "exe").ok_or(tr("pt_no_exe"))?);
    let exe = match dir {
        Some(d) if !exe.is_absolute() => d.join(exe),
        _ => exe,
    };
    let version = text("wine", "version").unwrap_or_default();
    let mut s = Setup {
        prefix: text("game", "prefix").map(path).unwrap_or_else(|| home.join(".wine")),
        runner: runner(&version, all),
        runner_name: version,
        ..Default::default()
    };
    options(&crate::launch::lutris_line(yml), &mut s);
    let on = |a: &str, b: &str| yml.get(a).and_then(|x| x.get(b)).and_then(|x| x.as_bool()) == Some(true);
    if on("system", "mangohud") {
        add_env(&mut s, "MANGOHUD=1");
    }
    let dlls: Vec<String> = yml
        .get("wine")
        .and_then(|w| w.get("overrides"))
        .and_then(|o| o.as_mapping())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some(format!("{}={}", k.as_str()?, v.as_str().unwrap_or("").replace("disabled", ""))))
        .collect();
    if !dlls.is_empty() {
        add_env(&mut s, &format!("WINEDLLOVERRIDES={}", dlls.join(";")));
    }
    // Lenta starts a program in its own folder.
    if let Some(d) = text("game", "working_dir").map(path)
        && Some(d.as_path()) != exe.parent()
    {
        s.lost.push(d.display().to_string());
    }
    s.exe = exe;
    Ok(s)
}

pub fn hydra(rec: &serde_json::Value, root: &Path, id: &str) -> Result<Setup, String> {
    let text = |k: &str| rec.get(k)?.as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let object = id.split_once(':').map_or(id, |x| x.1);
    let proton = text("protonPath");
    let mut s = Setup {
        exe: text("executablePath").map(PathBuf::from).ok_or(tr("pt_no_exe"))?,
        prefix: text("winePrefixPath").map_or_else(|| root.join("wine-prefixes").join(object), PathBuf::from),
        // None chosen: umu's own, the same here.
        runner: match &proton {
            None => Some(String::new()),
            Some(p) => Path::new(p).join("proton").is_file().then(|| p.clone()),
        },
        runner_name: proton.unwrap_or_default(),
        ..Default::default()
    };
    options(&text("launchOptions").unwrap_or_default(), &mut s);
    if rec.get("autoRunMangohud").and_then(|x| x.as_bool()) == Some(true) {
        add_env(&mut s, "MANGOHUD=1");
    }
    Ok(s)
}

/// How this game is run where it is now.
pub fn look(g: &Game) -> Result<Setup, String> {
    let s = match g.source {
        Source::Lutris => {
            let id = crate::uninstall::lutris_id(&g.key).ok_or("bad key")?;
            let f = crate::sources::lutris::config_file(id).ok_or(tr("pt_no_exe"))?;
            let t = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            let yml = serde_yaml::from_str(&t).map_err(|e| e.to_string())?;
            let home = dirs::home_dir().unwrap_or_default();
            lutris(&yml, g.install_dir.as_deref(), &home, &crate::progs::runners())?
        }
        Source::Hydra => {
            let (root, id) = crate::uninstall::hydra_ids(g)?;
            let all = crate::uninstall::hydra_records(&root)?;
            let games = crate::sources::hydra::sublevel(&all, "games");
            hydra(games.get(&id).ok_or(tr("pt_no_exe"))?, &root, &id)?
        }
        _ => return Err("not here".into()),
    };
    if s.exe.is_file() { Ok(s) } else { Err(format!("{}: {}", tr("pt_no_exe"), s.exe.display())) }
}

/// Into Lenta's list: its id there. `before`: minutes the journal doesn't
/// know of. One with the same program is only given what it lacks.
pub fn put(store: &mut Store, g: &Game, s: &Setup, before: u64) -> u64 {
    if store.prefix(&s.prefix).is_none() {
        store.prefixes.push(Prefix {
            name: g.title.clone(),
            path: s.prefix.clone(),
            runner: s.runner.clone().unwrap_or_default(),
        });
    }
    if let Some(p) = store.programs.iter_mut().find(|p| p.exe == s.exe) {
        p.last_played = p.last_played.max(g.last_played.unwrap_or(0));
        p.played_before = p.played_before.max(before);
        return p.id;
    }
    store.add_program(Program {
        title: g.title.clone(),
        exe: s.exe.clone(),
        prefix: s.prefix.clone(),
        args: s.args.clone(),
        env: s.env.clone(),
        last_played: g.last_played.unwrap_or(0),
        steam_id: g.info_appid(),
        played_before: before,
        ..Default::default()
    })
}

/// No longer installed for its launcher; nothing on the disk is touched.
pub fn forget(g: &Game) -> Result<(), String> {
    match g.source {
        Source::Lutris => {
            let id = crate::uninstall::lutris_id(&g.key).ok_or("bad key")?;
            for (root, _) in crate::sources::lutris::roots() {
                crate::uninstall::lutris_forget(&root.join("pga.db"), id)?;
            }
            Ok(())
        }
        Source::Hydra => {
            let (root, id) = crate::uninstall::hydra_ids(g)?;
            crate::uninstall::hydra_forget(&root, &id, false)
        }
        _ => Err("not here".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Runner> {
        ["/t/GE-Proton9-27", "/t/GE-Proton11-16-x86_64", "/t/UMU-Proton-11.0", "", "wine"]
            .map(|id| Runner { id: id.into(), name: crate::progs::runner_name(id) })
            .into()
    }

    #[test]
    fn lutris_setups() {
        let get = |y: &str| lutris(&serde_yaml::from_str(y).unwrap(), Some(Path::new("/g")), Path::new("/h"), &all()).unwrap();
        let s = get("game:\n  exe: /g/T.exe\n  prefix: ~/pfx\nsystem:\n  env: {}\nwine:\n  version: GE-Proton11-16-x86_64\n");
        assert_eq!(s.exe, Path::new("/g/T.exe"));
        assert_eq!(s.prefix, Path::new("/h/pfx"));
        assert_eq!(s.runner.as_deref(), Some("/t/GE-Proton11-16-x86_64"));
        assert_eq!((s.args.as_str(), s.env.as_str(), s.lost.len()), ("", "", 0));
        let s = get(concat!(
            "game:\n  exe: bin/T.exe\n  args: -w \"a b\"\n  working_dir: /g\n",
            "system:\n  env: {A: '1', B: x y}\n  prefix_command: mangohud gamemoderun\n",
            "wine:\n  version: ge-proton\n  overrides: {dxgi: 'n,b', winmm: disabled}\n",
        ));
        assert_eq!(s.exe, Path::new("/g/bin/T.exe"));
        assert_eq!(s.prefix, Path::new("/h/.wine"));
        assert_eq!(s.runner.as_deref(), Some("/t/GE-Proton11-16-x86_64"));
        assert_eq!(crate::progs::split_args(&s.args), ["-w", "a b"]);
        assert_eq!(crate::progs::split_args(&s.env), ["A=1", "B=x y", "MANGOHUD=1", "WINEDLLOVERRIDES=dxgi=n,b;winmm="]);
        assert_eq!(s.lost, ["gamemoderun", "/g"]);
        // One there isn't here: asked about.
        assert_eq!(get("game: {exe: /g/a.exe}\nwine: {version: wine-ge-8-26-x86_64}").runner, None);
        assert_eq!(get("game: {exe: /g/a.exe}").runner, None);
        assert_eq!(get("game: {exe: /g/a.exe}\nwine: {version: system}").runner.as_deref(), Some("wine"));
    }

    #[test]
    fn hydra_setups() {
        let get = |v| hydra(&v, Path::new("/hy"), "steam:570940").unwrap();
        let s = get(serde_json::json!({"executablePath": "/g/D.exe", "protonPath": null}));
        assert_eq!((s.prefix.as_path(), s.runner.as_deref()), (Path::new("/hy/wine-prefixes/570940"), Some("")));
        let s = get(serde_json::json!({
            "executablePath": "/g/D.exe", "winePrefixPath": "/p", "protonPath": "/none",
            "launchOptions": "X=1 %command% -a", "autoRunMangohud": true,
        }));
        assert_eq!((s.prefix.as_path(), s.runner), (Path::new("/p"), None));
        assert_eq!((s.args.as_str(), s.env.as_str()), ("-a", "X=1 MANGOHUD=1"));
        assert!(hydra(&serde_json::json!({}), Path::new("/hy"), "steam:1").is_err());
    }
}
