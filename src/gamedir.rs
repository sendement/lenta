//! Looking through a game's folder: where the game begins (its exe is often
//! far below), then folder by folder, the nearest first. What only holds the
//! game's data is passed by, so a big game takes no longer than a small one.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

const DEEP: usize = 8;
const FOLDERS: usize = 3000;
const ENTRIES: usize = 60_000;

/// Folders games keep their exe in below their own (Binaries/Win64…).
pub fn is_bin_dir(d: &Path) -> bool {
    const SUB: [&str; 12] = [
        "bin", "bin32", "bin64", "binaries", "win32", "win64", "x86", "x64", "x86_64", "retail",
        "release", "shipping",
    ];
    d.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| SUB.contains(&n.to_lowercase().as_str()))
}

/// The game's own folder, from the one its exe is in: past Binaries/Win64,
/// and one more where that is sure to be the same game's (Unreal keeps
/// `Engine` beside the project; or a Steam id lies there). Never the folder
/// that holds other games too.
pub fn root(dir: &Path) -> PathBuf {
    let mut d = dir;
    while is_bin_dir(d) {
        let Some(p) = d.parent() else { break };
        d = p;
    }
    if d != dir
        && let Some(up) = d.parent()
        && (up.join("Engine/Binaries").is_dir() || up.join("steam_appid.txt").is_file())
    {
        d = up;
    }
    d.to_path_buf()
}

/// Only data, saves or installers in it.
fn dull(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name,
            "content"
                | "paks"
                | "movies"
                | "saved"
                | "savegames"
                | "streamingassets"
                | "shaders"
                | "textures"
                | "meshes"
                | "_commonredist"
                | "_redist"
                | "redist"
        )
}

/// A copy of a crack put by, not the files the game loads.
fn put_by(name: &str) -> bool {
    name.trim_matches(|c: char| !c.is_alphanumeric()) == "crack"
}

/// Is `p` in such a copy, below `root`?
pub fn is_put_by(root: &Path, p: &Path) -> bool {
    p.strip_prefix(root).is_ok_and(|r| {
        r.components()
            .any(|c| put_by(&c.as_os_str().to_string_lossy().to_lowercase()))
    })
}

/// `f` gets each folder and the names of the files in it (lower case, and
/// as they are), the nearest first and copies of a crack last, until it
/// gives something.
pub fn search<T>(root: &Path, mut f: impl FnMut(&Path, &[(String, PathBuf)]) -> Option<T>) -> Option<T> {
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    let mut last = VecDeque::new();
    let (mut folders, mut entries) = (0, 0);
    while let Some((d, depth)) = queue.pop_front().or_else(|| last.pop_front()) {
        folders += 1;
        if folders > FOLDERS || entries > ENTRIES {
            return None;
        }
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        let (mut files, mut dirs) = (Vec::new(), Vec::new());
        for e in rd.flatten() {
            entries += 1;
            let name = e.file_name().to_string_lossy().to_lowercase();
            let p = e.path();
            // Links are followed; the depth ends a ring of them.
            let is_dir = e
                .file_type()
                .is_ok_and(|t| t.is_dir() || (t.is_symlink() && p.is_dir()));
            if is_dir {
                dirs.push((name, p));
            } else {
                files.push((name, p));
            }
        }
        files.sort();
        dirs.sort();
        if let Some(x) = f(&d, &files) {
            return Some(x);
        }
        if depth >= DEEP {
            continue;
        }
        for (name, p) in dirs {
            // An emulator's settings hold the id, and are small.
            if name == "steam_settings" {
                queue.push_front((p, DEEP));
            } else if put_by(&name) {
                last.push_back((p, depth + 1));
            } else if !dull(&name) {
                queue.push_back((p, depth + 1));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: PathBuf) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "").unwrap();
    }

    #[test]
    fn where_a_game_begins() {
        let t = std::env::temp_dir().join(format!("lenta-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        // Unreal: the engine beside the project.
        let bin = t.join("Ape/b1/Binaries/Win64");
        file(bin.join("b1.exe"));
        file(t.join("Ape/Engine/Binaries/x.dll"));
        assert_eq!(root(&bin), t.join("Ape"));
        // An ordinary one, among others: not the folder of them all.
        let bin = t.join("Plain/bin/x64");
        file(bin.join("game.exe"));
        assert_eq!(root(&bin), t.join("Plain"));
        assert_eq!(root(&t.join("Plain")), t.join("Plain"));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn the_nearest_first() {
        let t = std::env::temp_dir().join(format!("lenta-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        for d in ["_crack", "a/b/c/d/e/f", "Content", "z", "."] {
            file(t.join(d).join("x"));
        }
        let mut seen = Vec::new();
        search(&t, |d, files| {
            if !files.is_empty() {
                seen.push(d.strip_prefix(&t).unwrap().display().to_string());
            }
            None::<()>
        });
        assert_eq!(seen, ["", "z", "a/b/c/d/e/f", "_crack"]);
        assert!(is_put_by(&t, &t.join("_crack/x")) && !is_put_by(&t, &t.join("z/x")));
        let _ = std::fs::remove_dir_all(&t);
    }
}
