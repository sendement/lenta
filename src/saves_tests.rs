use super::*;
use std::fs;

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp(n: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("lenta-saves-{n}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    Tmp(d)
}

fn game(root: &Path) -> What {
    fs::create_dir_all(root.join("pfx/drive_c/users/steamuser")).unwrap();
    fs::create_dir_all(root.join("G")).unwrap();
    What { id: "app7".into(), title: "G".into(), appid: Some(7), prefix: root.join("pfx"), bases: vec![root.join("G")] }
}

fn write(p: PathBuf, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

#[test]
fn ludusavis_paths() {
    let y = br#"
"Black Myth: Wukong":
  files:
    "<base>/b1/Saved/SaveGames/<storeUserId>/*.sav":
      tags: [save]
      when:
        - os: windows
    "<winLocalAppData>/b1/Saved/Config":
      tags: [config]
    "<winDocuments>": {tags: [save]}
    "<base>/../x": {tags: [save]}
    "<xdgData>/b1":
      tags: [save]
      when:
        - os: linux
  id:
    steamExtra: [5]
  steam:
    id: 2358720
Empty: {}
"#;
    let i = shorten(y).unwrap();
    let want = ["game/b1/Saved/SaveGames/*/*.sav".to_string()];
    assert_eq!(i.ids[&2358720], want);
    assert_eq!(i.ids[&5], want);
    assert_eq!(i.names[&hub::game_id(None, "Black Myth Wukong")], want);
    assert_eq!(i.names.len(), 1);
}

#[test]
fn whatever_the_case() {
    let t = tmp("case");
    let w = game(&t.0);
    write(t.0.join("G/B1/saved/1/A.SAV"), "a");
    write(t.0.join("G/B1/saved/1/a.txt"), "a");
    let f = collect(&w, &["game/b1/Saved/*/*.sav".into()]);
    assert_eq!(f.keys().collect::<Vec<_>>(), ["game/B1/saved/1/A.SAV"]);
    assert_eq!(place(&w, &w.bases[0], "game/b1/SAVED/1/b.sav"), Some(t.0.join("G/B1/saved/1/b.sav")));
    for bad in ["game/../x", "game/", "nowhere/x", "game//etc/x", "game/a/../../x", "game/..\\x"] {
        let p = place(&w, &w.bases[0], bad);
        assert!(p.is_none_or(|p| p.starts_with(&w.bases[0])), "{bad}");
    }
}

#[test]
fn taken_whole_and_what_was_kept() {
    let t = tmp("take");
    let (a, b) = (game(&t.0.join("a")), game(&t.0.join("b")));
    let r = ["game/Saves".to_string()];
    let dir = t.0.join("hub");
    write(a.bases[0].join("Saves/one"), "1");
    write(a.bases[0].join("Saves/sub/two"), "2");
    let v = give(&dir, &a, &State::default(), &collect(&a, &r), vec![], "aaa").unwrap();
    write(b.bases[0].join("saves/old"), "old");
    write(b.bases[0].join("saves/one"), "other");
    take(&dir, &b, &r, Some(&v)).unwrap();
    // The folder's own case, the file that isn't in the version gone.
    let now = collect(&b, &r);
    assert_eq!(now.keys().collect::<Vec<_>>(), ["game/saves/one", "game/saves/sub/two"]);
    assert_eq!(fs::read_to_string(&now["game/saves/one"]).unwrap(), "1");
    let kept = before_dir(&b);
    assert_eq!(fs::read_to_string(kept.join("game/saves/old")).unwrap(), "old");
    fs::remove_dir_all(kept).unwrap();
    // A zip that isn't whole changes nothing.
    fs::write(dir.join(format!("{}.zip", v.id)), "half").unwrap();
    assert!(versions(&dir).is_empty());
    assert!(take(&dir, &b, &r, Some(&v)).is_err());
    assert_eq!(collect(&b, &r).len(), 2);
}

#[test]
fn what_came_after_what() {
    let v = |id: &str, seen: &[&str]| Version {
        id: id.into(),
        seen: seen.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let all = [v("1", &[]), v("2", &["1"]), v("3", &["1"])];
    assert_eq!(tips(&all).iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["2", "3"]);
    let s = after_these(all.iter());
    assert_eq!(s, ["1", "2", "3"]);
}

#[test]
fn found_by_what_changed() {
    let t = tmp("changed");
    let w = game(&t.0);
    let u = w.user();
    let since = crate::progs::now() - 5;
    write(u.join("AppData/Local/T/Saved/SaveGames/a.sav"), "a");
    write(u.join("AppData/Local/T/Saved/SaveGames/slot/b.sav"), "b");
    write(u.join("AppData/Local/T/Saved/Config/x.ini"), "x");
    write(u.join("AppData/Local/T/Saved/Logs/x.log"), "x");
    write(u.join("AppData/Local/T/Saved/other.bin"), "x");
    write(u.join("AppData/Roaming/GSE Saves/7/achievements.json"), "{}");
    write(w.bases[0].join("q.sav"), "q");
    let c = changed(&w, since);
    assert_eq!(c[0], Candidate { rule: "home/AppData/Local/T/Saved/SaveGames".into(), files: 2, bytes: 2 });
    let rest: Vec<_> = c[1..].iter().map(|c| c.rule.as_str()).collect();
    assert_eq!(rest, ["home/AppData/Local/T/Saved", "game/q.sav"]);
    assert_eq!(rule_of(&w, &u.join("AppData/Local/T")).as_deref(), Some("home/AppData/Local/T"));
    assert_eq!(rule_of(&w, &u.join("AppData/Local")), None);
    assert!(changed(&w, crate::progs::now() + 100).is_empty());
}

/// An old one of this device's goes, the last ones and the tips stay.
#[test]
fn not_kept_for_ever() {
    let t = tmp("prune");
    let w = game(&t.0);
    let r = ["game/Saves".to_string()];
    let dir = t.0.join("hub");
    let mut seen = Vec::new();
    for n in 0..8 {
        write(w.bases[0].join("Saves/one"), &n.to_string());
        let v = give(&dir, &w, &State::default(), &collect(&w, &r), seen.clone(), "aaa").unwrap();
        // The very first was gone on from apart: still a tip.
        if n > 0 {
            seen.push(v.id);
        }
    }
    prune(&dir, "aaa");
    let left = versions(&dir);
    assert_eq!(left.len(), KEEP + 1);
    assert_eq!(tips(&left).len(), 2);
}
