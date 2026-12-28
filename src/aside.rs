//! Lenta closed while a game is on (by hand, or by a shell that has no use
//! for a launcher on a desktop): achievements are still told, the time still
//! counted and the saves still copied, by a process without a window (`lenta --aside <json>`).
//! It goes with the game, or as soon as a Lenta with a window is back.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// What is watched on: only the games that were running.
#[derive(Serialize, Deserialize, Default)]
pub struct Left {
    pub watch: Vec<crate::running::Watch>,
    pub items: Vec<crate::achwatch::Item>,
    pub games: HashMap<String, crate::journal::Info>,
    #[serde(default)]
    pub saves: HashMap<String, crate::saves::What>,
}

/// A game just started may take this long to be seen running.
const COMES: Duration = Duration::from_secs(90);
/// Not running for this long it is over; the journal has it by then.
const GONE: Duration = Duration::from_secs(12);
/// The journal closes nothing sooner after it began.
const SETTLED: Duration = Duration::from_secs(20);

fn open(name: &str) -> Option<File> {
    let d: PathBuf = crate::progs::data_dir();
    std::fs::create_dir_all(&d).ok()?;
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(d.join(name))
        .ok()
}

/// Let go when the file is closed, or its process is gone, however that was.
fn lock(f: &File, how: libc::c_int) -> bool {
    unsafe { libc::flock(f.as_raw_fd(), how | libc::LOCK_NB) == 0 }
}

/// Try for a while.
fn wait(f: &File, how: libc::c_int, long: Duration) -> bool {
    let t = Instant::now();
    loop {
        if lock(f, how) {
            return true;
        }
        if t.elapsed() >= long {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

const WINDOW: &str = "window.lock";
const ASIDE: &str = "aside.lock";

/// A Lenta with a window is here for as long as this is kept (several may
/// be).
pub fn here() -> Option<File> {
    let f = open(WINDOW)?;
    // The one aside looks at it for an instant now and then.
    wait(&f, libc::LOCK_SH, Duration::from_millis(500)).then_some(f)
}

/// The window goes: someone else is to watch.
pub fn leave(left: &Left) {
    if left.watch.is_empty() || std::env::var_os("LENTA_DRY_RUN").is_some() {
        return;
    }
    let Ok(json) = serde_json::to_string(left) else {
        return;
    };
    let mut c = if crate::sandbox::flatpak() {
        // The sandbox goes with the window: one of its own, from outside.
        let mut c = Command::new("flatpak-spawn");
        let id = std::env::var("FLATPAK_ID").unwrap_or_default();
        c.args(["--host", "flatpak", "run", "--command=lenta", &id]);
        c
    } else {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        Command::new(exe)
    };
    use std::os::unix::process::CommandExt;
    let r = c
        .arg("--aside")
        .arg(json)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn();
    match r {
        // It has to be asked for before the sandbox is gone.
        Ok(_) if crate::sandbox::flatpak() => std::thread::sleep(Duration::from_millis(500)),
        Ok(_) => {}
        Err(e) => eprintln!("lenta: watching on without the window: {e}"),
    }
}

pub fn run(left: Left) {
    let (Some(window), Some(one)) = (open(WINDOW), open(ASIDE)) else {
        return;
    };
    // The window that started this is on its way out; so may be another of
    // these. Still there: they see to it.
    let long = Duration::from_secs(10);
    if !wait(&window, libc::LOCK_EX, long) || !wait(&one, libc::LOCK_EX, long) {
        return;
    }
    lock(&window, libc::LOCK_UN);
    let start = Instant::now();
    let running = crate::running::spawn(Arc::new(Mutex::new(left.watch)), || {});
    crate::achwatch::spawn(Arc::new(Mutex::new(left.items)), running.clone(), |_| {});
    crate::journal::spawn(
        Arc::new(Mutex::new(left.games)),
        running.clone(),
        Arc::new(Mutex::new(crate::journal::load())),
        {
            let saves = left.saves.clone();
            move |s| to_hub(saves.get(&s.key))
        },
    );
    if !left.saves.is_empty() {
        let (saves, on) = (left.saves, running.clone());
        let cfg = crate::config::Config::load();
        crate::saves::copies(
            move || (cfg.saves_every, cfg.saves_keep as usize),
            move |k| saves.get(k).cloned(),
            move || on.lock().map(|s| s.running.clone()).unwrap_or_default(),
        );
    }
    let mut seen: Option<Instant> = None;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        // A window is back.
        if !lock(&window, libc::LOCK_EX) {
            std::mem::forget(crate::saves::rest());
            return;
        }
        lock(&window, libc::LOCK_UN);
        if running.lock().is_ok_and(|s| !s.running.is_empty()) {
            seen = Some(Instant::now());
        }
        let over = match seen {
            Some(t) => t.elapsed() > GONE && start.elapsed() > SETTLED,
            None => start.elapsed() > COMES,
        };
        if over {
            // What was earned may be asked of the network.
            std::thread::sleep(Duration::from_secs(5));
            std::mem::forget(crate::saves::rest());
            return;
        }
    }
}

/// A session is over: its saves to the hub, as the window does it (where
/// they are, if that isn't known, is asked by the window another time).
fn to_hub(w: Option<&crate::saves::What>) {
    let Some(w) = w.filter(|_| crate::hub::active()) else {
        return;
    };
    // What was closed may still be writing.
    std::thread::sleep(Duration::from_secs(2));
    if let Err(e) = crate::saves::after(w) {
        eprintln!("lenta: saves of {}: {e}", w.title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_and_the_one_aside() {
        let d = std::env::temp_dir().join(format!("lenta-aside-{}", std::process::id()));
        let f = || File::options().create(true).truncate(false).write(true).open(&d).unwrap();
        let (a, b, aside) = (f(), f(), f());
        assert!(lock(&aside, libc::LOCK_EX) && lock(&aside, libc::LOCK_UN));
        // Two windows do not mind each other; the one aside sees them.
        assert!(lock(&a, libc::LOCK_SH) && lock(&b, libc::LOCK_SH));
        assert!(!lock(&aside, libc::LOCK_EX));
        drop(a);
        assert!(!lock(&aside, libc::LOCK_EX));
        drop(b);
        assert!(lock(&aside, libc::LOCK_EX));
        let _ = std::fs::remove_file(d);
    }

    #[test]
    fn told_whole() {
        let left = Left {
            watch: vec![crate::running::Watch {
                key: "own:1".into(),
                appid: None,
                dir: Some("/games/a b".into()),
            }],
            items: vec![crate::achwatch::Item {
                key: "own:1".into(),
                title: "Игра".into(),
                appid: 5,
                files: vec!["/s/achievements.json".into()],
            }],
            games: Default::default(),
            saves: Default::default(),
        };
        let back: Left = serde_json::from_str(&serde_json::to_string(&left).unwrap()).unwrap();
        assert_eq!(back.items, left.items);
        assert_eq!(back.watch[0].dir, left.watch[0].dir);
    }
}
