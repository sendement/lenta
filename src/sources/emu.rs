//! Achievements kept by the Steam emulators cracked games ship with
//! (CODEX, RUNE, EMPRESS, Goldberg/GSE, OnlineFix…), in the game's Wine
//! prefix. Their folders are named by the Steam app id, which also tells
//! which game it is.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where an emulator keeps one game's achievements.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Save {
    pub appid: u32,
    pub file: PathBuf,
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// `<dir>/<appid>/<rest>` for every numeric child of `dir`.
fn by_appid(dir: &Path, rest: &[&str], out: &mut Vec<Save>) {
    for d in subdirs(dir) {
        let Some(appid) = d
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|&n| n > 0)
        else {
            continue;
        };
        for r in rest {
            let file = d.join(r.replace("{id}", &appid.to_string()));
            if file.is_file() {
                out.push(Save { appid, file });
                break;
            }
        }
    }
}

/// What the emulator in a game's folder was told of where to keep saves
/// (Goldberg's and GSE's settings), when not in the usual place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// Beside the game: `<dir>/<appid>/achievements.json`.
    dirs: Vec<PathBuf>,
    /// Folders in AppData/Roaming.
    names: Vec<String>,
}

/// By the exe's folder; read anew with each scan, so that the interface
/// never looks through a game's folder itself.
static TOLD: Mutex<BTreeMap<PathBuf, Told>> = Mutex::new(BTreeMap::new());

fn read_told(dir: &Path) -> Told {
    let mut t = Told::default();
    let root = crate::gamedir::root(dir);
    crate::gamedir::search(&root, |d, files| {
        for (name, p) in files {
            // GSE's lie in steam_settings beside the library, the older
            // Goldberg's one beside the library itself.
            let base = match name.as_str() {
                "configs.user.ini" => d.parent().unwrap_or(d),
                "local_save.txt" => d,
                _ => continue,
            };
            if crate::gamedir::is_put_by(&root, d) {
                continue;
            }
            let Ok(b) = std::fs::read(p) else { continue };
            let s = String::from_utf8_lossy(&b);
            let (mut local, mut folder) = (None, None);
            if name == "local_save.txt" {
                local = s.lines().next();
            } else {
                for (k, v) in s.lines().filter_map(|l| l.split_once('=')) {
                    match k.trim() {
                        "local_save_path" => local = Some(v),
                        "saves_folder_name" => folder = Some(v),
                        _ => {}
                    }
                }
            }
            let local = local.unwrap_or_default().trim().replace('\\', "/");
            // A path of Windows' own (C:/…) is not looked for.
            if !local.is_empty() && !local.contains(':') && !local.starts_with('/') {
                t.dirs.push(base.join(local.trim_start_matches("./")));
            }
            let folder = folder.unwrap_or_default().trim();
            if !folder.is_empty() && folder != "GSE Saves" && !folder.contains(['/', '\\']) {
                t.names.push(folder.into());
            }
        }
        None::<()>
    });
    t
}

/// What was read with the last scan.
fn told(dir: Option<&Path>) -> Told {
    let Some(dir) = dir else { return Told::default() };
    if let Some(t) = TOLD.lock().unwrap().get(dir) {
        return t.clone();
    }
    look(dir)
}

fn look(dir: &Path) -> Told {
    let t = read_told(dir);
    TOLD.lock().unwrap().insert(dir.into(), t.clone());
    t
}

/// Every emulator save beside the game and in its Wine prefix.
fn all_saves(prefix: Option<&Path>, told: &Told) -> Vec<Save> {
    let mut out = Vec::new();
    for d in &told.dirs {
        by_appid(d, &["achievements.json"], &mut out);
    }
    let Some(prefix) = prefix else { return out };
    for user in subdirs(&prefix.join("drive_c/users")) {
        for n in &told.names {
            by_appid(&user.join("AppData/Roaming").join(n), &["achievements.json"], &mut out);
        }
    }
    out.extend(saves(prefix));
    out
}

/// Every emulator save in the usual places of a Wine prefix.
fn saves(prefix: &Path) -> Vec<Save> {
    let c = prefix.join("drive_c");
    let mut out = Vec::new();
    let public = c.join("users/Public/Documents");
    // CODEX, RUNE and friends: Public/Documents/Steam/<group>/<appid>.
    for group in subdirs(&public.join("Steam")) {
        by_appid(&group, &["achievements.ini"], &mut out);
    }
    by_appid(
        &public.join("OnlineFix"),
        &["Stats/Achievements.ini", "Stats/achievements.ini"],
        &mut out,
    );
    for user in subdirs(&c.join("users")) {
        let roaming = user.join("AppData/Roaming");
        for d in ["Goldberg SteamEmu Saves", "GSE Saves"] {
            by_appid(&roaming.join(d), &["achievements.json"], &mut out);
        }
        by_appid(
            &roaming.join("EMPRESS"),
            &["remote/{id}/achievements.json", "achievements.json"],
            &mut out,
        );
        by_appid(
            &roaming.join("Steam/CODEX"),
            &["achievements.ini"],
            &mut out,
        );
        by_appid(
            &user.join("Documents/Steam/CODEX"),
            &["achievements.ini"],
            &mut out,
        );
    }
    // RLD!, DODI and others under ProgramData/Steam/<group>/<appid>/stats.
    for group in subdirs(&c.join("ProgramData/Steam")) {
        by_appid(&group, &["stats/achievements.ini"], &mut out);
    }
    out
}

/// Where emulators would put this game's achievements once it earns the
/// first one (nothing is there before). `dir`: the exe's.
pub fn candidates(prefix: &Path, dir: Option<&Path>, appid: u32) -> Vec<PathBuf> {
    let told = told(dir);
    let c = prefix.join("drive_c");
    let id = appid.to_string();
    let mut users = subdirs(&c.join("users"));
    users.retain(|u| u.file_name().is_some_and(|n| n != "Public"));
    if users.is_empty() {
        users.push(c.join("users/steamuser"));
    }
    let mut out: Vec<PathBuf> = told.dirs.iter().map(|d| d.join(&id).join("achievements.json")).collect();
    for u in &users {
        let r = u.join("AppData/Roaming");
        out.extend(told.names.iter().map(|n| r.join(n).join(&id).join("achievements.json")));
        out.push(r.join("GSE Saves").join(&id).join("achievements.json"));
        out.push(
            r.join("Goldberg SteamEmu Saves")
                .join(&id)
                .join("achievements.json"),
        );
        out.push(
            r.join("EMPRESS")
                .join(&id)
                .join("remote")
                .join(&id)
                .join("achievements.json"),
        );
        out.push(r.join("Steam/CODEX").join(&id).join("achievements.ini"));
        out.push(
            u.join("Documents/Steam/CODEX")
                .join(&id)
                .join("achievements.ini"),
        );
    }
    let public = c.join("users/Public/Documents");
    for g in ["CODEX", "RUNE", "EMPRESS"] {
        out.push(
            public
                .join("Steam")
                .join(g)
                .join(&id)
                .join("achievements.ini"),
        );
    }
    out.push(
        public
            .join("OnlineFix")
            .join(&id)
            .join("Stats/Achievements.ini"),
    );
    out.push(
        c.join("ProgramData/Steam/RLD!")
            .join(&id)
            .join("stats/achievements.ini"),
    );
    out
}

/// The save of `appid` in `prefix`, when one is there by now.
pub fn save_of(prefix: &Path, dir: Option<&Path>, appid: u32) -> Option<Save> {
    all_saves(Some(prefix), &told(dir))
        .into_iter()
        .find(|s| s.appid == appid)
        .or_else(|| {
            candidates(prefix, dir, appid)
                .into_iter()
                .find(|f| f.is_file())
                .map(|file| Save { appid, file })
        })
}

/// Valve's test app, Spacewar: studios leave its id beside their game's exe,
/// and online fixes play under it. It never names the game itself.
const TEST_APP: u32 = 480;

pub fn names_game(id: &u32) -> bool {
    *id > 0 && *id != TEST_APP
}

/// The Steam app id a game folder names: steam_appid.txt, or an
/// emulator's settings (AppId=…); the one nearest to the folder.
pub fn appid_in(dir: &Path) -> Option<u32> {
    crate::gamedir::search(dir, |_, files| {
        files.iter().find_map(|(name, p)| {
            let id = match name.as_str() {
                "steam_appid.txt" => std::fs::read_to_string(p)
                    .ok()
                    .and_then(|s| s.trim().parse().ok()),
                "steam_emu.ini" | "codex.ini" | "rune.ini" | "steam_api.ini" | "onlinefix.ini"
                | "cream_api.ini" | "ds.ini" => ini_appid(p),
                _ => None,
            };
            id.filter(names_game)
        })
    })
}

fn ini_appid(p: &Path) -> Option<u32> {
    let s = std::fs::read(p).ok()?;
    let s = String::from_utf8_lossy(&s);
    s.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        let k = k.trim().to_lowercase();
        (k == "appid" || k == "realappid")
            .then(|| v.trim().parse().ok())
            .flatten()
            .filter(names_game)
    })
}

/// [`appid_in`] of the exe's folder, then of the whole game's.
pub fn appid_near(dir: &Path) -> Option<u32> {
    let root = crate::gamedir::root(dir);
    appid_in(dir).or_else(|| (root != dir).then(|| appid_in(&root)).flatten())
}

/// This game's app id and emulator save, from its prefix and folder. A
/// prefix shared by several games needs the folder's id to pick one.
pub fn resolve(prefix: Option<&Path>, dir: Option<&Path>) -> (Option<u32>, Option<Save>) {
    resolve_as(prefix, dir, None)
}

/// [`resolve`], with the app id given by the user when there is one.
pub fn resolve_as(
    prefix: Option<&Path>,
    dir: Option<&Path>,
    id: Option<u32>,
) -> (Option<u32>, Option<Save>) {
    let from_dir = id.or_else(|| dir.and_then(appid_near));
    let mut all = all_saves(prefix, &dir.map(look).unwrap_or_default());
    if id.is_none() {
        all.retain(|s| names_game(&s.appid));
    }
    let save = match from_dir {
        Some(id) => all.into_iter().find(|s| s.appid == id),
        None => {
            let mut ids: Vec<u32> = all.iter().map(|s| s.appid).collect();
            ids.sort_unstable();
            ids.dedup();
            if ids.len() == 1 {
                all.into_iter().next()
            } else {
                None
            }
        }
    };
    (from_dir.or(save.as_ref().map(|s| s.appid)), save)
}

/// The achievements a save marks as earned (API name → unix time, 0 when
/// none was kept).
pub fn unlocked(file: &Path) -> HashMap<String, u64> {
    let Ok(b) = std::fs::read(file) else {
        return HashMap::new();
    };
    let is_json = file
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"));
    if is_json {
        parse_json(&b)
    } else {
        parse_ini(&String::from_utf8_lossy(&b))
    }
}

fn parse_json(b: &[u8]) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let Ok(serde_json::Value::Object(m)) = serde_json::from_slice::<serde_json::Value>(b) else {
        return out;
    };
    for (k, v) in m {
        let earned = v
            .get("earned")
            .or_else(|| v.get("achieved"))
            .is_some_and(|e| e.as_bool() == Some(true) || e.as_i64() == Some(1));
        if earned {
            let t = ["earned_time", "unlock_time", "time"]
                .iter()
                .find_map(|f| v.get(*f).and_then(|t| t.as_u64()))
                .unwrap_or(0);
            out.insert(k, t);
        }
    }
    out
}

fn truthy(v: &str) -> bool {
    let v = v.trim().to_lowercase();
    v == "1" || v == "true"
}

fn parse_ini(s: &str) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let mut section: Option<String> = None;
    let mut got = false;
    let mut time = 0u64;
    let mut flush = |name: &Option<String>, got: bool, time: u64| {
        if let Some(n) = name
            && got
            && !n.eq_ignore_ascii_case("SteamAchievements")
        {
            out.insert(n.clone(), time);
        }
    };
    for line in s.lines() {
        let line = line.trim();
        if let Some(n) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            flush(&section, got, time);
            section = Some(n.to_string());
            got = false;
            time = 0;
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim().to_lowercase().as_str() {
            "achieved" | "unlocked" | "haveachieved" | "state" => got = truthy(v),
            "unlocktime" | "unlock_time" | "timestamp" | "haveachievedtime" | "time" => {
                time = v.trim().parse().unwrap_or(0)
            }
            _ => {}
        }
    }
    flush(&section, got, time);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_ini() {
        let m = parse_ini(
            "[ACH_1]\nAchieved=1\nCurProgress=0\nMaxProgress=0\nUnlockTime=1700000000\n\
             [ACH_2]\nAchieved=0\nUnlockTime=0\n\
             [SteamAchievements]\nCount=1\n00000=ACH_1\n",
        );
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("ACH_1"), Some(&1700000000));
    }

    #[test]
    fn onlinefix_ini() {
        let m = parse_ini("[NEW_ACH]\nachieved=true\ntimestamp=1600000000\n");
        assert_eq!(m.get("NEW_ACH"), Some(&1600000000));
    }

    #[test]
    fn goldberg_json() {
        let m = parse_json(
            br#"{"A":{"earned":true,"earned_time":5},"B":{"earned":false,"earned_time":0}}"#,
        );
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("A"), Some(&5));
    }

    #[test]
    fn save_shows_up_later() {
        let t = std::env::temp_dir().join(format!("lenta-emu-later-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(t.join("drive_c/users/steamuser/AppData/Roaming/GSE Saves"))
            .unwrap();
        assert_eq!(save_of(&t, None, 42), None);
        let f = candidates(&t, None, 42)[0].clone();
        assert!(f.ends_with("GSE Saves/42/achievements.json"));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, r#"{"A":{"earned":true,"earned_time":5}}"#).unwrap();
        assert_eq!(save_of(&t, None, 42).map(|s| s.file), Some(f));
        let _ = std::fs::remove_dir_all(&t);
    }

    /// GSE told to keep them beside the game, or in a folder of its own.
    #[test]
    fn saves_where_told() {
        let t = std::env::temp_dir().join(format!("lenta-emu-told-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (pfx, game) = (t.join("pfx"), t.join("Games/Some"));
        let dll = game.join("Some_Data/Plugins/x86_64");
        std::fs::create_dir_all(dll.join("steam_settings")).unwrap();
        std::fs::create_dir_all(pfx.join("drive_c/users/steamuser")).unwrap();
        let ini = dll.join("steam_settings/configs.user.ini");
        std::fs::write(&ini, "[user::saves]\r\n# local_save_path=./no\r\nlocal_save_path=.\\path/to\r\nsaves_folder_name=GSE Saves\r\n").unwrap();
        std::fs::write(dll.join("steam_settings/steam_appid.txt"), "42").unwrap();
        // Before the first one is earned, and after.
        assert_eq!(resolve(Some(&pfx), Some(&game)), (Some(42), None));
        let f = dll.join("path/to/42/achievements.json");
        assert_eq!(candidates(&pfx, Some(&game), 42)[0], f);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, r#"{"A":{"earned":true,"earned_time":5}}"#).unwrap();
        assert_eq!(save_of(&pfx, Some(&game), 42).unwrap().file, f);
        assert_eq!(resolve(Some(&pfx), Some(&game)).1.unwrap().file, f);
        // Another name in AppData.
        std::fs::write(&ini, "saves_folder_name=Mine\n").unwrap();
        let f = pfx.join("drive_c/users/steamuser/AppData/Roaming/Mine/42/achievements.json");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "{}").unwrap();
        assert_eq!(resolve(Some(&pfx), Some(&game)).1.unwrap().file, f);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn id_above_binaries() {
        let t = std::env::temp_dir().join(format!("lenta-emu-up-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let win64 = t.join("Games/Some/Game/Binaries/Win64");
        std::fs::create_dir_all(&win64).unwrap();
        std::fs::write(t.join("Games/Some/steam_appid.txt"), "4242\n").unwrap();
        assert_eq!(appid_near(&win64), Some(4242));
        // Valve's test app beside the exe is nobody's id.
        std::fs::write(win64.join("steam_appid.txt"), "480").unwrap();
        assert_eq!(appid_near(&win64), Some(4242));
        let fix = win64.join("OnlineFix.ini");
        std::fs::write(&fix, "FakeAppId=480\nAppId=480\nRealAppId=77\n").unwrap();
        assert_eq!(ini_appid(&fix), Some(77));
        std::fs::remove_file(&fix).unwrap();
        // A game right in Games/ doesn't look at its neighbours.
        let other = t.join("Games/Other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(t.join("Games/Third")).unwrap();
        std::fs::write(t.join("Games/Third/steam_appid.txt"), "7").unwrap();
        assert_eq!(appid_near(&other), None);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn finds_save_in_prefix() {
        let root = std::env::temp_dir().join(format!("lenta-emu-{}", std::process::id()));
        let pfx = root.join("pfx");
        let rune = pfx.join("drive_c/users/Public/Documents/Steam/RUNE/1636440");
        std::fs::create_dir_all(&rune).unwrap();
        std::fs::write(
            rune.join("achievements.ini"),
            "[ACH_1]\nAchieved=1\nUnlockTime=42\n[SteamAchievements]\nCount=1\n",
        )
        .unwrap();
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();
        let (id, save) = resolve(Some(&pfx), Some(&game));
        assert_eq!(id, Some(1636440));
        let save = save.unwrap();
        assert_eq!(unlocked(&save.file).get("ACH_1"), Some(&42));
        // A shared prefix: the game's own steam_appid.txt picks the save.
        let other = pfx.join("drive_c/users/Public/Documents/Steam/CODEX/570");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("achievements.ini"), "").unwrap();
        assert_eq!(resolve(Some(&pfx), Some(&game)).1, None);
        std::fs::write(game.join("steam_appid.txt"), "570\n").unwrap();
        assert_eq!(
            resolve(Some(&pfx), Some(&game)).1.map(|s| s.appid),
            Some(570)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
