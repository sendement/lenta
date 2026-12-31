//! Offscreen renders of the screens (wgpu), on this machine's real games.
//! Not run by default:
//!   LENTA_SHOT_DIR=/tmp/shots cargo test shots -- --ignored --nocapture

use std::path::PathBuf;

use egui_kittest::Harness;

use crate::app::{App, Page};
use crate::config::{AccentMode, Anchor, Orientation, Shape, TiltMode};
use crate::input::Action;

fn harness(size: [f32; 2]) -> Harness<'static, App> {
    harness_at(size, 0.25)
}

/// With so many seconds to a frame.
fn harness_at(size: [f32; 2], dt: f32) -> Harness<'static, App> {
    let cfg = std::env::temp_dir().join(format!("lenta-test-{}", std::process::id()));
    unsafe {
        std::env::set_var("LENTA_CONFIG", cfg.join("config.toml"));
        std::env::set_var("LENTA_NO_GAMEPAD", "1");
        // Never start a game, Steam or a program from a test.
        std::env::set_var("LENTA_DRY_RUN", "1");
        // None of the user's modules (a test puts in the example).
        std::env::set_var("LENTA_MODULES", cfg.join("no-modules"));
    }
    let _ = std::fs::remove_file(cfg.join("config.toml"));
    Harness::builder()
        .with_size(size)
        .with_step_dt(dt)
        .wgpu()
        .build_eframe(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            crate::fonts::install(&cc.egui_ctx);
            App::new(cc.egui_ctx.clone())
        })
}

fn settle(h: &mut Harness<'static, App>, rounds: usize) {
    for _ in 0..rounds {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

fn snap(h: &mut Harness<'static, App>, dir: &Option<PathBuf>, name: &str) {
    settle(h, 30);
    let img = h.render().expect("render");
    if let Some(d) = dir {
        std::fs::create_dir_all(d).unwrap();
        img.save(d.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore]
fn shots() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Held and dragged to the left by the mouse: later cards come in.
    {
        use egui::{Event, PointerButton, pos2};
        let before = h.state().home.sel;
        let n = h.state().games.len();
        let press = |h: &mut Harness<'static, App>, at, pressed| {
            h.input_mut().events.push(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.step();
        };
        let start = pos2(1300.0, 330.0);
        h.input_mut().events.push(Event::PointerMoved(start));
        h.step();
        press(&mut h, start, true);
        for i in 1..=20 {
            h.input_mut().events.push(Event::PointerMoved(
                start - egui::vec2(i as f32 * 30.0, 0.0),
            ));
            h.step();
        }
        assert!(h.state().home.dragging, "ribbon not dragged");
        press(&mut h, start - egui::vec2(600.0, 0.0), false);
        settle(&mut h, 30);
        let after = h.state().home.sel;
        assert!(n < 3 || after > before, "drag moved {before} -> {after}");
        assert!(!h.state().home.dragging);
        h.state_mut().home.sel = before;
    }
    h.state_mut().handle(Action::Right);
    snap(&mut h, &dir, "home");
    {
        let c = &mut h.state_mut().cfg;
        c.shape = Shape::Landscape;
        c.accent_mode = AccentMode::CardGradient;
        c.tilt = 0.0;
        c.anchor = Anchor::Start;
    }
    snap(&mut h, &dir, "home-landscape");
    {
        let c = &mut h.state_mut().cfg;
        c.shape = Shape::Portrait;
        c.orientation = Orientation::Vertical;
        c.anchor = Anchor::Center;
        c.tilt = 24.0;
        c.tilt_mode = TiltMode::Fan;
    }
    snap(&mut h, &dir, "home-vertical");
    h.state_mut().cfg = Default::default();
    h.state_mut().handle(Action::View);
    snap(&mut h, &dir, "sidebar");
    h.state_mut().handle(Action::Back);
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "game");
    h.state_mut().handle(Action::RightTrigger);
    snap(&mut h, &dir, "game-achievements");
    // Into the list: the header folds away; the third one chosen.
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Down);
    settle(&mut h, 40);
    snap(&mut h, &dir, "game-achievements-list");
    for _ in 0..3 {
        h.state_mut().handle(Action::Up);
    }
    h.state_mut().handle(Action::RightTrigger);
    settle(&mut h, 40);
    snap(&mut h, &dir, "game-shots");
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Right);
    settle(&mut h, 40);
    snap(&mut h, &dir, "game-shots-chosen");
    h.state_mut().handle(Action::Back);
    // A Steam game's compatibility tab, its list focused.
    // Graveyard Keeper 2 when it's there (several versions known).
    let steam_game = h
        .state()
        .games
        .iter()
        .find(|g| g.key == "steam:4358690")
        .or_else(|| h.state().games.iter().find(|g| g.compat_id.is_some()))
        .map(|g| g.key.clone());
    if let Some(k) = steam_game {
        h.state_mut().game = None;
        h.state_mut().open_game(k);
        // Focus walks from Play over the tabs to Compatibility.
        for _ in 0..12 {
            if h.state().game.as_ref().unwrap().tab == crate::app::Tab::Compat {
                break;
            }
            h.state_mut().handle(Action::Right);
        }
        h.state_mut().handle(Action::Down);
        snap(&mut h, &dir, "game-compat");
        // Down to the upkeep rows; the question is looked at and cancelled.
        for _ in 0..40 {
            h.state_mut().handle(Action::Down);
        }
        settle(&mut h, 40);
        snap(&mut h, &dir, "game-compat-upkeep");
        h.state_mut().handle(Action::Accept);
        settle(&mut h, 20);
        snap(&mut h, &dir, "game-prefix-ask");
        if h.state().confirm.is_some() {
            h.state_mut().handle(Action::Back);
        }
        assert!(h.state().confirm.is_none());
        h.state_mut().handle(Action::Back);
        // The Versions tab next to it, its list focused (reading only).
        h.state_mut().handle(Action::Right);
        for _ in 0..200 {
            h.step();
            if h.state().versions.data.is_some() && h.state().versions.loading.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        h.state_mut().handle(Action::Down);
        snap(&mut h, &dir, "game-versions");
        // Tick the version above the installed one and ask to install it;
        // the question is only looked at and answered No.
        h.state_mut().handle(Action::Up);
        h.state_mut().handle(Action::Accept);
        snap(&mut h, &dir, "game-versions-ticked");
        h.state_mut().handle(Action::Select);
        snap(&mut h, &dir, "game-versions-ask");
        assert!(h.state().versions.ask.is_some());
        h.state_mut().handle(Action::Back);
        assert!(h.state().versions.ask.is_none() && h.state().versions.op.is_none());
        h.state_mut().handle(Action::Back);
        // The Look tab next to it: browse the covers (nothing taken).
        h.state_mut().handle(Action::Right);
        for _ in 0..300 {
            h.step();
            if h.state().art.tried {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        h.state_mut().handle(Action::Down);
        h.state_mut().handle(Action::Right);
        h.state_mut().handle(Action::Right);
        settle(&mut h, 60);
        snap(&mut h, &dir, "game-art");
        // The theme line under the header (title put in by hand; no sound
        // in tests).
        h.state_mut().handle(Action::Back);
        h.state_mut().cfg.theme_music = true;
        let key = h
            .state()
            .game
            .as_ref()
            .map(|v| v.key.clone())
            .unwrap_or_default();
        *h.state().music.now.lock().unwrap() = Some((
            key,
            "Graveyard Keeper 2 Original Soundtrack - Workshop Place".into(),
        ));
        settle(&mut h, 30);
        snap(&mut h, &dir, "game-music");
        h.state_mut().cfg.theme_music = false;
        h.state_mut().handle(Action::Back);
        h.state_mut().game = None;
    }
    h.state_mut().handle(Action::Back);
    // A game from elsewhere with a Steam emulator's save, if there is one.
    let other = h
        .state()
        .games
        .iter()
        .find(|g| g.emu.is_some())
        .map(|g| g.key.clone());
    if let Some(k) = other {
        h.state_mut().open_game(k);
        snap(&mut h, &dir, "other-game");
        h.state_mut().handle(Action::RightTrigger);
        settle(&mut h, 40);
        snap(&mut h, &dir, "other-achievements");
        h.state_mut().handle(Action::Back);
    }
    for (p, name) in [
        (Page::Library, "library"),
        (Page::System, "system"),
        (Page::Settings, "settings"),
        (Page::About, "about"),
        (Page::Proton, "proton"),
    ] {
        if p == Page::About {
            // The Steam sign-in window (a real code nobody confirms).
            h.state_mut().start_login();
            for _ in 0..100 {
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            snap(&mut h, &dir, "login");
            h.state_mut().login = None;
            // The SteamGridDB question (names given, nothing sent).
            h.state_mut().sgdb.ask = Some((vec!["Sendem".into(), "Sendem_lenta".into()], 0));
            h.state_mut().handle(Action::Right);
            snap(&mut h, &dir, "sgdb-ask");
            h.state_mut().handle(Action::Back);
            assert!(h.state().sgdb.ask.is_none() && h.state().sgdb.job.is_none());
            // Settings at the SteamGridDB row.
            h.state_mut().go(Page::Settings);
            h.state_mut().settings_tab(crate::ui::settings::GAMES as i32);
            for _ in 0..9 {
                h.state_mut().handle(Action::Down);
            }
            snap(&mut h, &dir, "settings-sgdb");
            // The Sounds page: installed packs, then the store.
            h.state_mut().go(Page::Sounds);
            for _ in 0..300 {
                h.step();
                if h.state().sounds.loaded && h.state().sounds.loading.is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            settle(&mut h, 30);
            snap(&mut h, &dir, "sounds-installed");
            h.state_mut().handle(Action::RightTrigger);
            h.state_mut().handle(Action::Right);
            settle(&mut h, 80);
            snap(&mut h, &dir, "sound-store");
            h.state_mut().handle(Action::LeftTrigger);
        }
        h.state_mut().go(p);
        snap(&mut h, &dir, name);
        if p == Page::Proton {
            for _ in 0..300 {
                h.step();
                if h.state().proton.loading.is_none() && !h.state().proton.lists.is_empty() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            for _ in 0..4 {
                h.state_mut().handle(Action::Down);
            }
            snap(&mut h, &dir, "proton");
            // The wheel scrolls the page and it stays there (the choice
            // doesn't pull it back).
            {
                use egui::{Event, MouseWheelUnit, pos2, vec2};
                let before = h.state().proton.scroll;
                h.input_mut()
                    .events
                    .push(Event::PointerMoved(pos2(700.0, 500.0)));
                h.step();
                for _ in 0..6 {
                    h.input_mut().events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -120.0),
                        modifiers: Default::default(),
                        phase: egui::TouchPhase::Move,
                    });
                    h.step();
                }
                settle(&mut h, 30);
                let after = h.state().proton.scroll;
                assert!(after > before + 100.0, "wheel: {before} -> {after}");
            }
            // A download under way (made up: nothing is fetched).
            let first = h
                .state()
                .proton
                .lists
                .get(&crate::protonup::Flavour::Ge)
                .and_then(|l| l.as_ref().ok())
                .and_then(|l| l.first())
                .map(|r| r.tag.clone());
            if let Some(tag) = first {
                let (_tx, rx) = crossbeam_channel::bounded(1);
                std::mem::forget(_tx);
                h.state_mut().proton.job = Some(crate::ui::proton::Job {
                    tag,
                    progress: std::sync::Arc::new(std::sync::Mutex::new(
                        crate::protonup::Progress {
                            done: 120 << 20,
                            total: 560 << 20,
                            unpacking: false,
                        },
                    )),
                    cancel: Default::default(),
                    done: rx,
                });
                for _ in 0..8 {
                    h.state_mut().handle(Action::Down);
                }
                snap(&mut h, &dir, "proton-download");
                h.state_mut().proton.job = None;
            }
        }
        if p == Page::Library {
            // Each source's own tab colours.
            for i in 1..=3 {
                h.state_mut().handle(Action::RightTrigger);
                snap(&mut h, &dir, &format!("library-{i}"));
            }
            // Back on Steam: the shelves, then Collections and one opened.
            h.state_mut().lib.filter = 0;
            h.state_mut().libv.side = true;
            for _ in 0..3 {
                h.state_mut().handle(Action::Down);
            }
            settle(&mut h, 60);
            snap(&mut h, &dir, "library-collections");
            h.state_mut().handle(Action::Right);
            h.state_mut().handle(Action::Accept);
            settle(&mut h, 60);
            snap(&mut h, &dir, "library-collection-open");
            h.state_mut().handle(Action::Back);
            h.state_mut().handle(Action::Back);
            own_collections(&mut h, &dir);
        }
    }
}

/// The launcher's own collections: made in the editor (the name typed on
/// the on-screen keyboard), a card dragged into one, the context menu, a
/// dynamic one. Nothing is written to disk in a dry run.
fn own_collections(h: &mut Harness<'static, App>, dir: &Option<PathBuf>) {
    use crate::colls::Played;
    use egui::{Event, PointerButton};
    // The last tab: own collections, the "New" card chosen.
    h.state_mut().lib.filter = 99;
    h.state_mut().libv.shelf = 0;
    h.state_mut().libv.side = false;
    h.state_mut().lib.sel = 0;
    snap(h, dir, "colls-empty");
    h.state_mut().handle(Action::Accept);
    assert!(h.state().cedit.is_some(), "editor not open");
    // A on the name: the keyboard; a word typed on it, one by a real
    // keyboard.
    h.state_mut().handle(Action::Accept);
    assert!(h.state().osk.is_some(), "keyboard not open");
    for a in [
        Action::Right,
        Action::Right,
        Action::Accept,
        Action::Down,
        Action::Accept,
    ] {
        h.state_mut().handle(a);
    }
    h.input_mut().events.push(Event::Text("оп".into()));
    snap(h, dir, "osk");
    h.state_mut().handle(Action::Menu);
    assert!(h.state().osk.is_none());
    let name = h.state().cedit.as_ref().unwrap().name.clone();
    assert!(name.ends_with("оп"), "typed {name:?}");
    h.state_mut().cedit.as_mut().unwrap().name = "Кооп".into();
    // Plain → dynamic and back: the rule rows come and go.
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Right);
    snap(h, dir, "colls-editor-dynamic");
    h.state_mut().handle(Action::Left);
    h.state_mut().handle(Action::Menu);
    assert_eq!(h.state().colls.list.len(), 1);
    // A dynamic one: played this year.
    h.state_mut().edit_coll(None, None);
    {
        let e = h.state_mut().cedit.as_mut().unwrap();
        e.name = "Недавние".into();
        e.dynamic = true;
        e.rule.played = Played::Year;
    }
    h.state_mut().handle(Action::Menu);
    assert_eq!(h.state().colls.list.len(), 2);

    // Steam, all games: the first card dragged onto "Кооп".
    h.state_mut().lib.filter = 0;
    h.state_mut().libv.shelf = 0;
    h.state_mut().lib.sel = 0;
    h.state_mut().lib.scroll = 0.0;
    settle(h, 20);
    let tile = h.state().libv.tile0.expect("no tile");
    let key = h.state().lib_first_key();
    let press = |h: &mut Harness<'static, App>, at, pressed| {
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    };
    let start = tile.center();
    h.input_mut().events.push(Event::PointerMoved(start));
    h.step();
    press(h, start, true);
    for i in 1..=6 {
        h.input_mut().events.push(Event::PointerMoved(
            start + egui::vec2(-i as f32 * 10.0, i as f32 * 4.0),
        ));
        h.step();
    }
    assert_eq!(
        h.state().libv.drag.as_deref(),
        Some(key.as_str()),
        "not dragging"
    );
    let target = h.state().libv.drop_rows[0].0.center();
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        h.input_mut()
            .events
            .push(Event::PointerMoved(start + (target - start) * t));
        h.step();
    }
    let img = h.render().expect("render");
    if let Some(d) = dir {
        img.save(d.join("library-drag.png")).unwrap();
    }
    press(h, target, false);
    settle(h, 5);
    assert!(h.state().libv.drag.is_none());
    assert!(
        h.state().colls.list[0].games.contains(&key),
        "not dropped in: {:?}",
        h.state().colls.list[0].games
    );
    // The context menu on the same card.
    h.input_mut()
        .events
        .push(Event::PointerMoved(egui::pos2(1500.0, 860.0)));
    h.state_mut().handle(Action::Actions);
    snap(h, dir, "library-menu");
    h.state_mut().handle(Action::Back);
    assert!(h.state().menu.is_none());
    // Own collections, then "Кооп" opened.
    h.state_mut().lib.filter = 99;
    h.state_mut().lib.sel = 1;
    snap(h, dir, "colls");
    h.state_mut().handle(Action::Accept);
    snap(h, dir, "colls-open");
    h.state_mut().handle(Action::Back);
    h.state_mut().lib.filter = 0;
}

/// A game page scrolled a little with the wheel: the header folds once
/// and stays, the content moves one way only (it used to jump back and
/// forth when the page was only a bit taller than the window).
#[test]
#[ignore]
fn game_page_wheel_steady() {
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let n = h.state().games.len().min(8);
    let mut checked = 0;
    for gi in 0..n {
        let key = h.state().games[gi].key.clone();
        h.state_mut().open_game(key.clone());
        settle(&mut h, 25);
        h.input_mut()
            .events
            .push(egui::Event::PointerMoved(egui::pos2(800.0, 700.0)));
        let mut trace = Vec::new();
        for f in 0..90 {
            if f < 6 {
                h.input_mut().events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -25.0),
                    modifiers: Default::default(),
                    phase: egui::TouchPhase::Move,
                });
            }
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(16));
            let v = h.state().game.as_ref().unwrap();
            trace.push((v.shown, v.folded, v.max_scroll));
        }
        let ups = trace.windows(2).filter(|w| w[1].0 < w[0].0 - 0.5).count();
        let unfolds = trace.windows(2).filter(|w| w[0].1 && !w[1].1).count();
        let (shown, folded, max) = *trace.last().unwrap();
        eprintln!(
            "{key}: shown {shown:.0} of {max:.0}, folded {folded}, back-moves {ups}, unfolds {unfolds}"
        );
        assert_eq!(ups, 0, "{key}: content moved back while scrolling down");
        assert_eq!(unfolds, 0, "{key}: header opened again by itself");
        checked += 1;
        h.state_mut().game = None;
        settle(&mut h, 3);
    }
    assert!(checked > 0);
}

/// The mouse gets the sounds the pad gets: the ribbon dragged and
/// wheeled ticks, a click presses, a slider dragged ticks.
#[test]
#[ignore]
fn sounds_follow_mouse() {
    use crate::sfx::Sound;
    use egui::{Event, PointerButton, pos2, vec2};
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    settle(&mut h, 10);
    let heard = |h: &mut Harness<'static, App>| -> Vec<Sound> {
        std::mem::take(&mut *h.state().sfx.heard.borrow_mut())
    };
    heard(&mut h);
    let press = |h: &mut Harness<'static, App>, at, pressed| {
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    };
    // The ribbon dragged.
    let start = pos2(1300.0, 330.0);
    h.input_mut().events.push(Event::PointerMoved(start));
    h.step();
    press(&mut h, start, true);
    for i in 1..=20 {
        h.input_mut()
            .events
            .push(Event::PointerMoved(start - vec2(i as f32 * 30.0, 0.0)));
        h.step();
    }
    press(&mut h, start - vec2(600.0, 0.0), false);
    settle(&mut h, 10);
    let got = heard(&mut h);
    eprintln!("drag: {got:?}");
    assert!(got.contains(&Sound::Navigate), "ribbon drag silent");
    // The wheel on the ribbon.
    for _ in 0..4 {
        h.input_mut().events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 60.0),
            modifiers: Default::default(),
            phase: egui::TouchPhase::Move,
        });
        h.step();
    }
    settle(&mut h, 10);
    let got = heard(&mut h);
    eprintln!("wheel: {got:?}");
    assert!(got.contains(&Sound::Navigate), "ribbon wheel silent");
    // A click on the library's second tab.
    h.state_mut().go(Page::Library);
    settle(&mut h, 5);
    heard(&mut h);
    let chip = pos2(285.0, 84.0);
    h.input_mut().events.push(Event::PointerMoved(chip));
    h.step();
    press(&mut h, chip, true);
    press(&mut h, chip, false);
    settle(&mut h, 3);
    let got = heard(&mut h);
    eprintln!("click: {got:?} filter {}", h.state().lib.filter);
    assert!(got.contains(&Sound::Activate), "click silent");
}

/// Modules: the example's section, its window, its tab on a game's page.
#[test]
#[ignore]
fn modules() {
    use crate::app::{Page, Tab};
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Nothing yet: the empty Modules section.
    h.state_mut().go(Page::Modules);
    snap(&mut h, &dir, "modules-empty");
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(only(&ex, "demo"), false)]);
    assert_eq!(h.state().mods.list.len(), 1);
    assert!(h.state().pages().contains(&Page::Module(0)));
    snap(&mut h, &dir, "modules");
    // Its section: the module's main page, as it draws it.
    h.state_mut().handle(Action::Accept);
    assert_eq!(h.state().page, Page::Module(0));
    let wait = |h: &mut Harness<'static, App>, w: fn(&App) -> bool| {
        for _ in 0..200 {
            h.step();
            if w(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    wait(&mut h, |a| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.page.is_some() && !v.busy())
    });
    // The switch, the slider one step, the choice one on.
    h.state_mut().handle(Action::Accept);
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Right);
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Right);
    wait(&mut h, |a| a.mods.page.as_ref().is_some_and(|v| !v.busy()));
    snap(&mut h, &dir, "module-page");
    let items = h
        .state()
        .mods
        .page
        .as_ref()
        .unwrap()
        .page
        .clone()
        .unwrap()
        .items;
    use crate::modules::Kind;
    assert_eq!(
        items[1].kind,
        Kind::Toggle(false),
        "the module kept the switch"
    );
    assert!(matches!(items[2].kind, Kind::Slider { value, .. } if value == 4.0));
    // A page further in, and back.
    for _ in 0..2 {
        h.state_mut().handle(Action::Down);
    }
    h.state_mut().handle(Action::Accept);
    wait(&mut h, |a| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.stack.len() == 2 && v.page.is_some())
    });
    snap(&mut h, &dir, "module-subpage");
    h.state_mut().handle(Action::Back);
    assert_eq!(h.state().mods.page.as_ref().unwrap().stack.len(), 1);
    // Kept to Modules: off the side panel, opens as a window.
    h.state_mut().go(Page::Modules);
    h.state_mut().handle(Action::Actions);
    assert!(!h.state().pages().contains(&Page::Module(0)));
    h.state_mut().handle(Action::Accept);
    assert!(h.state().mods.over.is_some());
    wait(&mut h, |a| {
        a.mods.over.as_ref().is_some_and(|v| v.page.is_some())
    });
    snap(&mut h, &dir, "module-window");
    h.state_mut().handle(Action::Back);
    assert!(h.state().mods.over.is_none());
    // Its tab on a game's page.
    let key = h.state().games.first().map(|g| g.key.clone());
    if let Some(key) = key {
        h.state_mut().open_game(key);
        let tab = h.state().game.as_ref().map(|v| {
            let g = h.state().game_by_key(&v.key).unwrap().clone();
            h.state().tabs_of(&g)
        });
        let tabs = tab.unwrap();
        let i = tabs
            .iter()
            .position(|t| matches!(t, Tab::Module(_)))
            .expect("module tab");
        {
            let v = h.state_mut().game.as_mut().unwrap();
            v.tab = tabs[i];
            v.focus = i + 1;
        }
        h.state_mut().handle(Action::Down);
        wait(&mut h, |a| {
            a.mods.game.as_ref().is_some_and(|v| v.page.is_some())
        });
        h.state_mut().handle(Action::Accept);
        wait(&mut h, |a| a.mods.game.as_ref().is_some_and(|v| !v.busy()));
        snap(&mut h, &dir, "module-game-tab");
        let items = h
            .state()
            .mods
            .game
            .as_ref()
            .unwrap()
            .page
            .clone()
            .unwrap()
            .items;
        assert_eq!(items[0].kind, Kind::Toggle(true));
        assert!(!items[1].disabled, "on for the game: the slider wakes");
    }
    // The module gone (its package removed): the section with it.
    h.state_mut().game = None;
    h.state_mut().go(Page::Modules);
    h.state_mut().handle(Action::Actions);
    h.state_mut().go(Page::Module(0));
    let empty = cfg_dir().join("no-modules");
    h.state_mut().mods.dirs = vec![(empty, false)];
    h.state_mut().mods_rescan_now();
    assert_eq!(h.state().page, Page::Home);
    assert!(
        !h.state()
            .pages()
            .iter()
            .any(|p| matches!(p, Page::Module(_)))
    );
}

/// A modules folder with just this one of the examples.
fn only(ex: &std::path::Path, id: &str) -> PathBuf {
    let d = cfg_dir().join(format!("modules-{id}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::os::unix::fs::symlink(ex.join(id), d.join(id)).unwrap();
    d
}

fn cfg_dir() -> PathBuf {
    std::env::temp_dir().join(format!("lenta-test-{}", std::process::id()))
}

/// The System module: its own side panel (Wi-Fi, Bluetooth, About), pages
/// asked again while shown. A dry run: it reads, changes nothing.
/// The side panel down to the bottom, with a few sections and with many:
/// those scroll, About and power stay.
#[test]
#[ignore]
fn side_panel() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1280.0, 800.0]);
    settle(&mut h, 5);
    snap(&mut h, &dir, "side-few");
    assert_eq!(h.state().side_scroll, 0.0);
    let d = cfg_dir().join("modules-side");
    for i in 0..9 {
        let m = d.join(format!("m{i}"));
        std::fs::create_dir_all(&m).unwrap();
        let about = format!(r#"{{"id":"m{i}","name":"Module {i}","exec":["echo","{{}}"],"show":"section"}}"#);
        std::fs::write(m.join("module.json"), about).unwrap();
    }
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(d, false)]);
    assert_eq!(h.state().mods.list.len(), 9);
    h.state_mut().go(Page::Home);
    h.state_mut().handle(Action::View);
    let pages = h.state().pages();
    let settings = pages.iter().position(|p| *p == Page::Settings).unwrap();
    for _ in 0..settings {
        h.state_mut().handle(Action::Down);
    }
    snap(&mut h, &dir, "side-open");
    assert_eq!(h.state().page, Page::Settings);
    let end = h.state().side_scroll;
    assert!(end > 50.0, "{end}");
    // Down to About and power: the list stays where it is.
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Down);
    settle(&mut h, 10);
    assert_eq!((h.state().side_sel, h.state().side_scroll), (pages.len(), end));
    h.state_mut().handle(Action::Back);
    snap(&mut h, &dir, "side-end");
    h.event(egui::Event::PointerMoved(egui::pos2(38.0, 300.0)));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 90.0),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    settle(&mut h, 20);
    assert!(h.state().side_scroll < end - 50.0, "{} of {end}", h.state().side_scroll);
    snap(&mut h, &dir, "side-wheel");
}

/// A module with more sections than fit: the panel scrolls after the choice,
/// and by the wheel.
#[test]
#[ignore]
fn many_sections() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1280.0, 720.0]);
    settle(&mut h, 5);
    let m = std::env::temp_dir().join(format!("lenta-many-{}", std::process::id())).join("many");
    std::fs::create_dir_all(&m).unwrap();
    std::fs::write(m.join("module.json"), r#"{"id":"many","name":"Many","exec":["python3","many.py"],"show":"section"}"#).unwrap();
    std::fs::write(m.join("many.py"), r#"import json,sys
q=json.loads(sys.stdin.readline())
print(json.dumps({"title":q["page"],"items":[{"type":"info","label":"page","value":q["page"]}],
  "nav":[{"page":f"s{i}","label":f"Section {i}","icon":"settings"} for i in range(23)]}))
"#).unwrap();
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(m.parent().unwrap().to_path_buf(), false)]);
    assert_eq!(h.state().mods.list.len(), 1, "the module is read");
    h.state_mut().go(Page::Module(0));
    let shown = |h: &mut Harness<'static, App>, page: &str| {
        for _ in 0..300 {
            h.step();
            let v = h.state().mods.page.as_ref();
            if v.is_some_and(|v| v.page.is_some() && !v.busy() && !v.nav_follow && v.stack[0] == page) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{page} isn't shown");
    };
    let scroll = |h: &Harness<'static, App>| h.state().mods.page.as_ref().unwrap().nav_scroll;
    shown(&mut h, "main");
    assert_eq!(scroll(&h), 0.0);
    for _ in 0..15 {
        h.state_mut().handle(Action::Down);
    }
    shown(&mut h, "s15");
    let mid = scroll(&h);
    assert!(mid > 100.0, "{mid}");
    snap(&mut h, &dir, "many-mid");
    for _ in 0..10 {
        h.state_mut().handle(Action::Down);
    }
    shown(&mut h, "s22");
    let end = scroll(&h);
    assert!(end > mid);
    snap(&mut h, &dir, "many-end");
    // The wheel moves the list alone: the choice stays.
    h.event(egui::Event::PointerMoved(egui::pos2(260.0, 400.0)));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 300.0),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    settle(&mut h, 20);
    let v = h.state().mods.page.as_ref().unwrap();
    assert!(v.nav_scroll < end - 100.0, "{} of {end}", v.nav_scroll);
    assert_eq!(v.stack[0], "s22");
    snap(&mut h, &dir, "many-wheel");
    for _ in 0..30 {
        h.state_mut().handle(Action::Up);
    }
    shown(&mut h, "s0");
    assert_eq!(scroll(&h), 0.0);
    let _ = std::fs::remove_dir_all(m.parent().unwrap());
}

#[test]
#[ignore]
fn system_module() {
    use crate::app::Page;
    use crate::modules::Kind;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    settle(&mut h, 5);
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(only(&ex, "system"), false)]);
    let i = h
        .state()
        .mods
        .list
        .iter()
        .position(|m| m.id == "system")
        .unwrap();
    h.state_mut().go(Page::Module(i as u16));
    let wait = |h: &mut Harness<'static, App>, w: &dyn Fn(&App) -> bool| {
        for _ in 0..300 {
            h.step();
            if w(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    let ready = |a: &App| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.page.is_some() && !v.busy())
    };
    wait(&mut h, &ready);
    {
        let v = h.state().mods.page.as_ref().unwrap();
        assert_eq!(v.nav.len(), 3, "its panel");
        assert!(v.side, "the choice starts in the panel");
        assert_eq!(v.stack, vec!["main".to_string()]);
    }
    snap(&mut h, &dir, "system-wifi");
    // ↓ in the panel: the next section at once.
    h.state_mut().handle(Action::Down);
    wait(&mut h, &|a: &App| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.stack == ["bluetooth"] && v.page.is_some())
    });
    snap(&mut h, &dir, "system-bluetooth");
    h.state_mut().handle(Action::Down);
    wait(&mut h, &|a: &App| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.stack == ["about"] && v.page.is_some())
    });
    snap(&mut h, &dir, "system-about");
    // Back to Wi-Fi, into the page: the switch (a dry run: it stays on).
    h.state_mut().handle(Action::Up);
    h.state_mut().handle(Action::Up);
    wait(&mut h, &|a: &App| {
        a.mods
            .page
            .as_ref()
            .is_some_and(|v| v.stack == ["wifi"] && v.page.is_some() && !v.busy())
    });
    h.state_mut().handle(Action::Right);
    assert!(!h.state().mods.page.as_ref().unwrap().side);
    let first = |a: &App| {
        a.mods.page.as_ref().unwrap().page.as_ref().unwrap().items[0]
            .kind
            .clone()
    };
    let was = first(h.state());
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| {
        a.mods.page.as_ref().is_some_and(|v| !v.busy())
    });
    assert_eq!(first(h.state()), was, "a dry run changed nothing");
    assert!(
        h.state()
            .toast
            .as_ref()
            .is_some_and(|t| t.0.contains("nmcli")),
        "told what it would do: {:?}",
        h.state().toast
    );
    // A network: its page, then back.
    let net = h
        .state()
        .mods
        .page
        .as_ref()
        .unwrap()
        .page
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|it| matches!(&it.kind, Kind::Link { page, .. } if page.starts_with("net:")));
    if let Some(n) = net {
        h.state_mut().mods.page.as_mut().unwrap().sel = n;
        h.state_mut().handle(Action::Accept);
        wait(&mut h, &|a: &App| {
            a.mods
                .page
                .as_ref()
                .is_some_and(|v| v.stack.len() == 2 && v.page.is_some())
        });
        snap(&mut h, &dir, "system-network");
        h.state_mut().handle(Action::Back);
        assert_eq!(h.state().mods.page.as_ref().unwrap().stack.len(), 1);
        wait(&mut h, &ready);
    }
    // A danger button asks first.
    let items = h
        .state()
        .mods
        .page
        .as_ref()
        .unwrap()
        .page
        .clone()
        .unwrap()
        .items;
    let danger = items
        .iter()
        .position(|it| matches!(it.kind, Kind::Button { danger: true, .. }))
        .unwrap();
    h.state_mut().mods.page.as_mut().unwrap().sel = danger;
    h.state_mut().handle(Action::Accept);
    assert!(h.state().confirm.is_some());
    snap(&mut h, &dir, "system-ask");
    h.state_mut().handle(Action::Back);
    assert!(h.state().confirm.is_none());
    // Back from the page: to its panel; again: home.
    h.state_mut().handle(Action::Back);
    assert!(h.state().mods.page.as_ref().unwrap().side);
    h.state_mut().handle(Action::Back);
    assert_eq!(h.state().page, Page::Home);
}

/// Frame generation: its window, and its tab on a game's page with an
/// engine there (an empty file: nothing is started here).
#[test]
#[ignore]
fn framegen_module() {
    use crate::app::Tab;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1280.0, 720.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(only(&ex, "framegen"), false)]);
    let engine = crate::modules::data_dir("framegen").join("engines/haq");
    std::fs::create_dir_all(&engine).unwrap();
    std::fs::write(engine.join("libhaqengine.so"), "").unwrap();
    std::fs::write(engine.join(".version"), "0.2.2").unwrap();
    let wait = |h: &mut Harness<'static, App>, w: &dyn Fn(&App) -> bool| {
        for _ in 0..300 {
            h.step();
            if w(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    h.state_mut().go(Page::Modules);
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| {
        a.mods.over.as_ref().is_some_and(|v| v.page.is_some() && !v.busy())
    });
    snap(&mut h, &dir, "framegen-hub");
    h.state_mut().handle(Action::Back);
    let Some(key) = h.state().games.iter().find(|g| g.steam_appid.is_some()).map(|g| g.key.clone()) else {
        return;
    };
    h.state_mut().go(Page::Home);
    h.state_mut().open_game(key.clone());
    let g = h.state().game_by_key(&key).unwrap().clone();
    let tabs = h.state().tabs_of(&g);
    let i = tabs.iter().position(|t| matches!(t, Tab::Module(_))).expect("its tab");
    {
        let v = h.state_mut().game.as_mut().unwrap();
        v.tab = tabs[i];
        v.focus = i + 1;
    }
    h.state_mut().handle(Action::Down);
    let ready = |a: &App| a.mods.game.as_ref().is_some_and(|v| v.page.is_some() && !v.busy());
    wait(&mut h, &ready);
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| ready(a) && a.launch.wants(&g.key));
    let part = h.state().launch.get(&key).unwrap().parts["framegen"].clone();
    assert_eq!(part.env["HAQENGINE"], "1");
    settle(&mut h, 5);
    snap(&mut h, &dir, "framegen-game");
    h.state_mut().mods.game.as_mut().unwrap().sel = 0;
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| ready(a) && !a.launch.wants(&g.key));
}

/// Upscalers: its window, and its tab on a game's page.
#[test]
#[ignore]
fn upscalers_module() {
    use crate::app::Tab;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1280.0, 720.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(only(&ex, "upscalers"), false)]);
    let wait = |h: &mut Harness<'static, App>, w: &dyn Fn(&App) -> bool| {
        for _ in 0..300 {
            h.step();
            if w(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    h.state_mut().go(Page::Modules);
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| {
        a.mods.over.as_ref().is_some_and(|v| v.page.is_some() && !v.busy())
    });
    snap(&mut h, &dir, "upscalers-hub");
    // Nothing to press there yet: ↓ still brings the end of the page, ↑ its start.
    let at = |h: &Harness<'static, App>| h.state().mods.over.as_ref().unwrap().scroll;
    for _ in 0..6 {
        h.state_mut().handle(Action::Down);
    }
    settle(&mut h, 5);
    snap(&mut h, &dir, "upscalers-hub-end");
    let end = at(&h);
    assert!(end > 0.0 && end < 600.0, "scrolled to {end}");
    for _ in 0..6 {
        h.state_mut().handle(Action::Up);
    }
    settle(&mut h, 5);
    assert_eq!(at(&h), 0.0);
    h.state_mut().handle(Action::Back);
    let Some(key) = h.state().games.iter().find(|g| g.steam_appid.is_some()).map(|g| g.key.clone()) else {
        return;
    };
    h.state_mut().go(Page::Home);
    h.state_mut().open_game(key.clone());
    let g = h.state().game_by_key(&key).unwrap().clone();
    let tabs = h.state().tabs_of(&g);
    let i = tabs.iter().position(|t| matches!(t, Tab::Module(_))).expect("its tab");
    {
        let v = h.state_mut().game.as_mut().unwrap();
        v.tab = tabs[i];
        v.focus = i + 1;
    }
    h.state_mut().handle(Action::Down);
    let ready = |a: &App| a.mods.game.as_ref().is_some_and(|v| v.page.is_some() && !v.busy());
    wait(&mut h, &ready);
    settle(&mut h, 5);
    snap(&mut h, &dir, "upscalers-game");
    assert!(!h.state().launch.wants(&g.key), "nothing is put in by looking");
}

/// MangoHud: its hub in Modules (a window), its tab on a game's page;
/// turned on for a game, the launcher keeps the game's start part.
#[test]
#[ignore]
fn mangohud_module() {
    use crate::app::{Page, Tab};
    use crate::modules::Kind;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(only(&ex, "mangohud"), false)]);
    // Kept to Modules: no section of its own.
    assert!(
        !h.state()
            .pages()
            .iter()
            .any(|p| matches!(p, Page::Module(_)))
    );
    h.state_mut().go(Page::Modules);
    h.state_mut().handle(Action::Accept);
    let wait = |h: &mut Harness<'static, App>, w: &dyn Fn(&App) -> bool| {
        for _ in 0..300 {
            h.step();
            if w(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    wait(&mut h, &|a: &App| {
        a.mods
            .over
            .as_ref()
            .is_some_and(|v| v.page.is_some() && !v.busy())
    });
    snap(&mut h, &dir, "mangohud-hub");
    h.state_mut().handle(Action::Back);
    assert!(h.state().mods.over.is_none());
    // A Steam game's page: the MangoHud tab.
    let Some(key) = h
        .state()
        .games
        .iter()
        .find(|g| g.steam_appid.is_some())
        .map(|g| g.key.clone())
    else {
        return;
    };
    h.state_mut().go(Page::Home);
    h.state_mut().open_game(key.clone());
    let g = h.state().game_by_key(&key).unwrap().clone();
    let tabs = h.state().tabs_of(&g);
    let i = tabs
        .iter()
        .position(|t| matches!(t, Tab::Module(_)))
        .expect("MangoHud tab");
    {
        let v = h.state_mut().game.as_mut().unwrap();
        v.tab = tabs[i];
        v.focus = i + 1;
    }
    h.state_mut().handle(Action::Down);
    wait(&mut h, &|a: &App| {
        a.mods
            .game
            .as_ref()
            .is_some_and(|v| v.page.is_some() && !v.busy())
    });
    // On for this game: the launcher holds its part.
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| {
        a.mods
            .game
            .as_ref()
            .is_some_and(|v| !v.busy() && v.page.as_ref().is_some_and(|p| p.items.len() > 1))
    });
    assert!(
        h.state().launch.wants(&key),
        "the game's start has MangoHud"
    );
    // Its own settings.
    h.state_mut().handle(Action::Down);
    let at = h
        .state()
        .mods
        .game
        .as_ref()
        .unwrap()
        .page
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|it| it.id == "own");
    if let Some(at) = at {
        h.state_mut().mods.game.as_mut().unwrap().sel = at;
        h.state_mut().handle(Action::Right);
        wait(&mut h, &|a: &App| {
            a.mods.game.as_ref().is_some_and(|v| {
                !v.busy()
                    && v.page
                        .as_ref()
                        .is_some_and(|p| p.items.iter().any(|i| i.id == "g.style"))
            })
        });
    }
    snap(&mut h, &dir, "mangohud-game");
    // Off again: nothing kept for the game.
    h.state_mut().mods.game.as_mut().unwrap().sel = 0;
    h.state_mut().handle(Action::Accept);
    wait(&mut h, &|a: &App| {
        a.mods.game.as_ref().is_some_and(|v| !v.busy())
    });
    assert!(!h.state().launch.wants(&key));
    let first = h
        .state()
        .mods
        .game
        .as_ref()
        .unwrap()
        .page
        .as_ref()
        .unwrap()
        .items[0]
        .kind
        .clone();
    assert_eq!(first, Kind::Toggle(false));
}

/// The Launch tab: the options as Steam (or Lutris) has them, changed
/// here. A dry run: nothing is written anywhere.
#[test]
#[ignore]
fn launch_options() {
    use crate::app::Tab;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let keys: Vec<String> = h
        .state()
        .games
        .iter()
        .filter(|g| g.key.starts_with("steam:") || g.key.starts_with("lutris:"))
        .map(|g| g.key.clone())
        .collect();
    let steam = keys.iter().find(|k| k.starts_with("steam:")).cloned();
    let lutris = keys.iter().find(|k| k.starts_with("lutris:")).cloned();
    for (key, name) in [(steam, "launch-steam"), (lutris, "launch-lutris")] {
        let Some(key) = key else { continue };
        h.state_mut().open_game(key.clone());
        let g = h.state().game_by_key(&key).unwrap().clone();
        let tabs = h.state().tabs_of(&g);
        let i = tabs
            .iter()
            .position(|t| *t == Tab::Launch)
            .expect("Launch tab");
        {
            let v = h.state_mut().game.as_mut().unwrap();
            v.tab = Tab::Launch;
            v.focus = i + 1;
        }
        h.state_mut().handle(Action::Down);
        settle(&mut h, 3);
        let before = h.state().launch.get(&key).and_then(|s| s.line.clone());
        assert!(before.is_some(), "looked at the launcher's options");
        // Typed on the keyboard: " -novid" at the end.
        h.state_mut().handle(Action::Accept);
        assert!(h.state().osk.is_some());
        h.input_mut()
            .events
            .push(egui::Event::Text(" -novid".into()));
        settle(&mut h, 2);
        h.state_mut().handle(Action::Menu);
        assert!(h.state().osk.is_none());
        let after = h
            .state()
            .launch
            .get(&key)
            .and_then(|s| s.line.clone())
            .unwrap();
        assert!(after.ends_with("-novid"), "{after:?}");
        snap(&mut h, &dir, name);
        h.state_mut().game = None;
    }
}

/// A game running: Play is Close (asks first); Steam updating it: the
/// button fills as it goes. The state is put in by hand (nothing runs).
#[test]
#[ignore]
fn game_running() {
    use crate::running::{Status, Work};
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let Some(key) = h
        .state()
        .games
        .iter()
        .find(|g| g.key.starts_with("steam:"))
        .map(|g| g.key.clone())
    else {
        return;
    };
    // Off the watcher's line: only what's put in here.
    let st: crate::running::Shared = Default::default();
    h.state_mut().running = st.clone();
    h.state_mut().open_game(key.clone());
    st.lock().unwrap().running.insert(key.clone());
    snap(&mut h, &dir, "game-running");
    assert!(
        h.state()
            .hint_items()
            .iter()
            .any(|(_, t)| *t == "Закрыть" || *t == "Close")
    );
    h.state_mut().handle(Action::Accept);
    assert!(h.state().confirm.is_some(), "asks before closing");
    h.state_mut().handle(Action::Back);
    // Ended: the next frame looks again.
    *st.lock().unwrap() = Status::default();
    st.lock().unwrap().work.insert(
        key.clone(),
        Work::Updating {
            done: 45,
            total: 100,
        },
    );
    snap(&mut h, &dir, "game-updating");
    assert!(h.state().was_running.is_empty());
}

/// Power from the side panel (asked, never run), a sideways touchpad
/// swipe turning the Library's tab, and SteamDB versions pasted in
/// (nothing saved under the dry run).
#[test]
#[ignore]
fn power_swipe_steamdb() {
    use crate::app::{Page, Tab};
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Power: the last thing in the side panel.
    h.state_mut().handle(Action::View);
    let n = h.state().pages().len();
    for _ in 0..n + 2 {
        h.state_mut().handle(Action::Down);
    }
    assert_eq!(h.state().side_sel, n);
    snap(&mut h, &dir, "power-side");
    h.state_mut().handle(Action::Accept);
    assert!(h.state().menu.is_some());
    snap(&mut h, &dir, "power-menu");
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Accept);
    assert!(h.state().confirm.is_some(), "asks before restarting");
    snap(&mut h, &dir, "power-ask");
    h.state_mut().handle(Action::Back);
    assert!(h.state().confirm.is_none() && h.state().menu.is_none());

    // A swipe to the left on the Library: the next launcher, once.
    h.state_mut().go(Page::Library);
    settle(&mut h, 5);
    let before = h.state().lib.filter;
    let tabs = h.state().lib_tabs().len();
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(egui::pos2(800.0, 500.0)));
    for _ in 0..12 {
        h.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-30.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        });
        h.step();
    }
    assert_eq!(
        h.state().lib.filter,
        (before + 1) % tabs,
        "one tab per swipe"
    );
    // Still, then another swipe the other way: back.
    std::thread::sleep(std::time::Duration::from_millis(350));
    settle(&mut h, 3);
    for _ in 0..12 {
        h.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(30.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        });
        h.step();
    }
    assert_eq!(h.state().lib.filter, before);
    snap(&mut h, &dir, "swipe-library");

    // SteamDB: Graveyard Keeper 2 (allowed for tests), its Versions tab.
    let key = "steam:4358690".to_string();
    if !h.state().games.iter().any(|g| g.key == key && g.installed) {
        return;
    }
    h.state_mut().go(Page::Home);
    h.state_mut().open_game(key);
    if let Some(v) = h.state_mut().game.as_mut() {
        v.tab = Tab::Versions;
        v.focus = crate::ui::game_page::INSIDE;
    }
    for _ in 0..300 {
        h.step();
        if h.state().versions.data.is_some() && h.state().versions.loading.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    h.state_mut().open_steamdb_import();
    assert!(h.state().versions.import.is_some());
    snap(&mut h, &dir, "steamdb-empty");
    let depot = h.state().versions.import.as_ref().unwrap().depots[0]
        .0
        .clone();
    h.input_mut().events.push(egui::Event::Paste(format!(
        "Seen Date\tRelative\tManifest ID\n\
         1 March 2025 – 10:00:00 UTC\t8 months ago\t9876543210987654321\n\
         download_depot 4358690 {depot} 1234567890123456789\n\
         \nDate\tBuild ID\tPatch notes\n\
         13 September 2025 – 14:00:00 UTC\t15001000\tHotfix 1.0.5\n"
    )));
    settle(&mut h, 3);
    let im = h.state().versions.import.as_ref().unwrap();
    assert_eq!(im.entries.len(), 2);
    assert_eq!(im.builds.len(), 1);
    snap(&mut h, &dir, "steamdb-pasted");
    assert!(
        h.state()
            .hint_items()
            .iter()
            .any(|(_, t)| *t == "Вставить" || *t == "Paste")
    );
    h.state_mut().handle(Action::Back);
    assert!(h.state().versions.import.is_none());
}

/// Steam libraries, moving and uninstalling: only looked at (every
/// question answered Cancel; jobs do nothing under the dry run).
#[test]
#[ignore]
fn manage_games() {
    use crate::app::Page;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Settings → Steam libraries.
    h.state_mut().go(Page::Settings);
    h.state_mut().open_libraries();
    settle(&mut h, 5);
    assert!(h.state().manage.pick.is_some());
    snap(&mut h, &dir, "manage-libraries");
    h.state_mut().handle(Action::Back);
    assert!(h.state().manage.pick.is_none());

    let key = "steam:4358690".to_string();
    if !h.state().games.iter().any(|g| g.key == key && g.installed) {
        return;
    }
    h.state_mut().go(Page::Home);
    h.state_mut()
        .open_menu(crate::ui::menu::MenuFor::Game(key.clone()), None);
    settle(&mut h, 3);
    snap(&mut h, &dir, "manage-menu");
    h.state_mut().menu = None;
    h.state_mut().manage_move(&key);
    settle(&mut h, 3);
    // Somewhere to go only with another drive plugged in.
    if h.state().manage.pick.is_some() {
        snap(&mut h, &dir, "manage-move");
        h.state_mut().handle(Action::Accept);
        if h.state().confirm.is_some() {
            snap(&mut h, &dir, "manage-move-ask");
            h.state_mut().handle(Action::Back);
        }
    } else {
        snap(&mut h, &dir, "manage-move-nowhere");
    }
    h.state_mut().manage.pick = None;
    h.state_mut().manage_uninstall(&key);
    assert!(h.state().confirm.is_some(), "asks before uninstalling");
    snap(&mut h, &dir, "manage-uninstall-ask");
    h.state_mut().handle(Action::Back);
    assert!(h.state().confirm.is_none() && h.state().manage.job.is_none());

    // The job's card, as one would look half way.
    let (_tx, rx) = crossbeam_channel::bounded(1);
    let progress = std::sync::Arc::new(std::sync::Mutex::new(crate::steamlib::Progress {
        done: 45 << 30,
        total: 100 << 30,
        stage: "mg_copying",
    }));
    h.state_mut().manage.job = Some(crate::ui::manage::Job {
        key: Some(key.clone()),
        label: "Перенос «Graveyard Keeper 2»".into(),
        progress,
        cancel: Default::default(),
        done: rx,
        then: None,
    });
    snap(&mut h, &dir, "manage-job");
    h.state_mut().manage.job = None;
}

/// Own programs: the Own tab's tiles, the prefixes, the file browser and
/// what-is-it question; nothing saved (closed with B).
#[test]
#[ignore]
fn own_programs() {
    use crate::app::Page;
    use crate::ui::library::LibTab;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    h.state_mut().go(Page::Library);
    settle(&mut h, 5);
    let tabs = h.state().lib_tabs();
    let own = tabs
        .iter()
        .position(|t| *t == LibTab::Launcher(crate::game::Source::Own))
        .expect("the Own tab, even empty");
    h.state_mut().lib.filter = own;
    h.state_mut().libv.side = false;
    h.state_mut().lib.sel = 0;
    settle(&mut h, 5);
    snap(&mut h, &dir, "own-tab");
    // The second tile: Prefixes.
    h.state_mut().handle(Action::Right);
    h.state_mut().handle(Action::Accept);
    assert!(h.state().modals.choose.is_some(), "the prefixes");
    snap(&mut h, &dir, "own-prefixes");
    h.state_mut().handle(Action::Back);
    assert!(h.state().modals.choose.is_none());
    // The first: Add a program → the file browser on Downloads' places.
    h.state_mut().handle(Action::Left);
    h.state_mut().handle(Action::Accept);
    assert!(h.state().modals.files.is_some(), "the file browser");
    snap(&mut h, &dir, "own-files-places");
    h.state_mut().handle(Action::Down);
    h.state_mut().handle(Action::Accept);
    settle(&mut h, 2);
    snap(&mut h, &dir, "own-files-folder");
    h.state_mut().handle(Action::Menu);
    assert!(h.state().modals.files.is_none());
    // A file chosen: what is it (an installer by its name: that first).
    h.state_mut()
        .program_file(PathBuf::from("/tmp/setup_fox_1.2.exe"), None);
    snap(&mut h, &dir, "own-what-is-it");
    h.state_mut().handle(Action::Back);
    assert!(h.state().modals.choose.is_none());
}

/// The Mods module on a game's page, gathered with MangoHud into one
/// Modules tab (LB/RB between them). Needs `cargo build -p lenta-mods`.
#[test]
#[ignore]
fn mods_module() {
    use crate::app::{Page, Tab};
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let Some(bin) = ["target/release/lenta-mods", "target/debug/lenta-mods"]
        .iter()
        .map(|b| root.join(b))
        .find(|b| b.is_file())
    else {
        eprintln!("lenta-mods isn't built");
        return;
    };
    // Both modules in one folder: MangoHud's example and Mods (with its
    // program beside its module.json).
    let d = cfg_dir().join("modules-mods");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("mods")).unwrap();
    std::os::unix::fs::symlink(root.join("examples/modules/mangohud"), d.join("mangohud")).unwrap();
    std::fs::copy(
        root.join("modules/mods/module.json"),
        d.join("mods/module.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&bin, d.join("mods/lenta-mods")).unwrap();
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(d.clone(), false)]);
    let Some(key) = h
        .state()
        .games
        .iter()
        .find(|g| g.key == "steam:2244210")
        .or_else(|| h.state().games.iter().find(|g| g.steam_appid.is_some()))
        .map(|g| g.key.clone())
    else {
        return;
    };
    h.state_mut().go(Page::Home);
    h.state_mut().open_game(key.clone());
    let g = h.state().game_by_key(&key).unwrap().clone();
    let group = h.state().mod_group(&g).expect("two modules gathered");
    assert_eq!(group.len(), 2);
    let tabs = h.state().tabs_of(&g);
    assert_eq!(
        tabs.iter().filter(|t| matches!(t, Tab::Module(_))).count(),
        1,
        "one Modules tab"
    );
    // The Mods module first.
    let mods_i = group
        .iter()
        .copied()
        .find(|i| h.state().mods.list[*i as usize].id == "mods")
        .unwrap();
    h.state_mut().mod_group_show(mods_i);
    let i = h
        .state()
        .tabs_of(&g)
        .iter()
        .position(|t| matches!(t, Tab::Module(_)))
        .unwrap();
    h.state_mut().game.as_mut().unwrap().focus = i + 1;
    h.state_mut().handle(Action::Down);
    let wait = |h: &mut Harness<'static, App>| {
        for _ in 0..300 {
            h.step();
            if h.state()
                .mods
                .game
                .as_ref()
                .is_some_and(|v| v.page.is_some() && !v.busy())
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the module didn't answer");
    };
    wait(&mut h);
    settle(&mut h, 4);
    snap(&mut h, &dir, "mods-tab");
    // RB: MangoHud in the same tab.
    h.state_mut().handle(Action::NextTab);
    wait(&mut h);
    settle(&mut h, 4);
    assert_ne!(h.state().game.as_ref().unwrap().tab, Tab::Module(mods_i));
    snap(&mut h, &dir, "mods-group-next");
    let _ = std::fs::remove_dir_all(&d);
}

/// Medals and cups: on the ribbon, in the Library, on the Achievements tab
/// of a game that has a grade.
#[test]
#[ignore]
fn trophies() {
    use crate::app::Page;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Counted on a thread: wait for the grades.
    for _ in 0..300 {
        h.step();
        let n = h
            .state()
            .store
            .trophies()
            .values()
            .filter(|t| t.tier().is_some())
            .count();
        if n >= 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let graded: Vec<(String, crate::trophy::Tally)> = h
        .state()
        .store
        .trophies()
        .iter()
        .filter(|(_, t)| t.tier().is_some())
        .map(|(k, t)| (k.clone(), *t))
        .collect();
    println!("graded: {graded:?}");
    // The ribbon on a graded game.
    if let Some((k, _)) = graded.first()
        && let Some(i) = h.state().games.iter().position(|g| &g.key == k)
    {
        h.state_mut().home.sel = i;
        h.state_mut().home.pos = i as f32;
    }
    snap(&mut h, &dir, "trophies-home");
    h.state_mut().go(Page::Library);
    settle(&mut h, 5);
    snap(&mut h, &dir, "trophies-library");
    let best = graded
        .iter()
        .max_by(|a, b| a.1.share().total_cmp(&b.1.share()))
        .map(|(k, _)| k.clone());
    if let Some(k) = best {
        h.state_mut().open_game(k);
        settle(&mut h, 5);
        h.state_mut().handle(Action::RightTrigger);
        snap(&mut h, &dir, "trophies-game");
    }
}

/// The achievement banner as drawn on its own surface.
#[test]
#[ignore]
fn banner() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let icon = crate::net::cache_dir().join("achievements/icons");
    let icon = std::fs::read_dir(&icon)
        .ok()
        .and_then(|mut r| r.next())
        .and_then(|e| e.ok())
        .map(|e| e.path());
    let mut cases = vec![
        ("banner".to_string(), 23u32, None, 4.0f32),
        ("banner-tier".to_string(), 33, Some("tr_silver"), 4.0),
    ];
    // Moments of the arrival.
    for (i, t) in [0.3, 0.7, 0.95, 1.2, 1.35, 1.7].into_iter().enumerate() {
        cases.push((format!("banner-t{i}"), 33, Some("tr_silver"), t));
    }
    for (name, got, new_tier, t) in cases {
        let card = crate::banner::Card {
            game: "Phantom Blade Zero".into(),
            name: "Путь сердца".into(),
            desc: "Скройтесь от преследователей на Главной дороге".into(),
            icon: None,
            got,
            total: 66,
            new_tier: new_tier.map(str::to_string),
            percent: Some(if new_tier.is_some() { 3.0 } else { 0.6 }),
        };
        let img = icon.as_ref().and_then(|p| image::open(p).ok()).map(|i| {
            let i = i.to_rgba8();
            egui::ColorImage::from_rgba_unmultiplied(
                [i.width() as usize, i.height() as usize],
                i.as_raw(),
            )
        });
        let mut tex: Option<egui::TextureHandle> = None;
        let mut h = egui_kittest::Harness::builder()
            // The harness keeps 8 points round the ui: the banner's own size inside.
            .with_size([556.0, 152.0])
            .wgpu()
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                ui.painter()
                    .rect_filled(ui.max_rect(), 0.0, egui::Color32::from_rgb(60, 80, 70));
                if tex.is_none()
                    && let Some(i) = img.clone()
                {
                    tex = Some(ui.ctx().load_texture("i", i, Default::default()));
                }
                crate::banner::draw(
                    ui,
                    &card,
                    tex.as_ref().map(|t| t.id()),
                    (
                        egui::Color32::from_rgb(80, 160, 255),
                        egui::Color32::from_rgb(170, 110, 255),
                    ),
                    1.0,
                    false,
                    (crate::config::RarityStyle::Glow, t),
                );
            });
        for _ in 0..5 {
            h.step();
        }
        let shot = h.render().expect("render");
        if let Some(d) = &dir {
            std::fs::create_dir_all(d).unwrap();
            shot.save(d.join(format!("{name}.png"))).unwrap();
        }
    }
}

/// The hall of awards and the after-game window, on this machine's games.
#[test]
#[ignore]
fn hall() {
    use crate::app::Page;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    for (suffix, size) in [("", [1600.0, 900.0]), ("-small", [1280.0, 720.0])] {
        let mut h = harness(size);
        for _ in 0..200 {
            h.step();
            if !h.state().scanning {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        h.state_mut().go(Page::Trophies);
        settle(&mut h, 150);
        snap(&mut h, &dir, &format!("hall{suffix}"));
        h.state_mut().handle(Action::Right);
        h.state_mut().handle(Action::Down);
        snap(&mut h, &dir, &format!("hall-rare{suffix}"));
        // The window after a game, from a game that has something.
        let found = h
            .state()
            .games
            .iter()
            .filter(|g| h.state().store.tally(&g.key).is_some_and(|t| t.got >= 4))
            .find_map(|g| Some((g.key.clone(), g.title.clone(), h.state().store.loader(g)?)));
        if let Some((key, title, load)) = found
            && let Some(list) = load(true)
        {
            let got: Vec<_> =
                crate::journal::earned_since(&list, Some(&Default::default()), u64::MAX)
                    .into_iter()
                    .take(4)
                    .collect();
            let after = crate::trophy::Tally::of(&list);
            h.state_mut().recaps.open =
                Some(crate::ui::recap::Recap::of(crate::journal::Session {
                    key,
                    title,
                    secs: 84 * 60,
                    before: crate::trophy::Tally {
                        got: after.got.saturating_sub(got.len() as u32),
                        total: after.total,
                    },
                    after,
                    got,
                    ..Default::default()
                }));
            snap(&mut h, &dir, &format!("recap{suffix}"));
            h.state_mut().handle(Action::Accept);
            snap(&mut h, &dir, &format!("recap-opened{suffix}"));
            assert_eq!(
                h.state().game.as_ref().map(|v| v.tab),
                Some(crate::app::Tab::Achievements)
            );
        }
    }
}

/// Events: a made-up journal on this machine's games (nothing is written:
/// dry run), the figures, and real news from Steam.
#[test]
#[ignore]
fn events() {
    use crate::app::Page;
    use crate::journal::{Got, Session};
    use crate::trophy::Tally;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    for (suffix, size) in [("", [1600.0, 900.0]), ("-small", [1280.0, 720.0])] {
        let mut h = harness(size);
        for _ in 0..200 {
            h.step();
            if !h.state().scanning {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let games: Vec<_> = h
            .state()
            .games
            .iter()
            .filter(|g| g.info_appid().is_some())
            .take(5)
            .cloned()
            .collect();
        let icons: Vec<_> = games
            .iter()
            .find_map(|g| h.state().store.loader(g)?(false))
            .unwrap_or_default()
            .into_iter()
            .take(9)
            .collect();
        let now = crate::progs::now();
        let mut all = Vec::new();
        for i in 0..14u64 {
            let g = &games[(i as usize * 3) % games.len()];
            let got: Vec<Got> = icons
                .iter()
                .take([9, 0, 2, 0, 1][i as usize % 5])
                .enumerate()
                .map(|(n, a)| Got {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    desc: a.desc.clone(),
                    icon: a.icon.clone(),
                    percent: Some([0.5, 3.0, 12.0, 60.0][n % 4]),
                })
                .collect();
            let n = got.len() as u32;
            all.push(Session {
                end: 0,
                key: g.key.clone(),
                title: g.title.clone(),
                appid: g.info_appid(),
                start: now - i * 86400 * 2 / 3 - 3600 * 3,
                secs: 900 + (i * 2777) % 9000,
                got,
                before: Tally { got: 9, total: 40 },
                after: Tally {
                    got: 9 + n,
                    total: 40,
                },
                profile: String::new(),
            });
        }
        all.reverse();
        // A few short launches in a row: shown as one.
        let mut short = all.last().unwrap().clone();
        let base = short.got.clone();
        for (n, (ago, secs)) in [(9000, 600), (7200, 1500), (4800, 420)]
            .into_iter()
            .enumerate()
        {
            short.start = now - ago + 7200;
            short.end = short.start + secs;
            short.secs = secs;
            short.got = base.iter().skip(n * 2).take(n).cloned().collect();
            all.push(short.clone());
        }
        *h.state().journal.lock().unwrap() = all;
        h.state_mut().go(Page::Events);
        snap(&mut h, &dir, &format!("events-diary{suffix}"));
        h.state_mut().handle(Action::RightTrigger);
        h.state_mut().handle(Action::Select);
        snap(&mut h, &dir, &format!("events-week{suffix}"));
        h.state_mut().handle(Action::Select);
        snap(&mut h, &dir, &format!("events-month{suffix}"));
        h.state_mut().handle(Action::RightTrigger);
        for _ in 0..200 {
            settle(&mut h, 2);
        }
        snap(&mut h, &dir, &format!("events-news{suffix}"));
        h.state_mut().handle(Action::Select);
        settle(&mut h, 3);
        h.state_mut().handle(Action::Accept);
        snap(&mut h, &dir, &format!("events-reading{suffix}"));
        h.state_mut().handle(Action::Down);
        h.state_mut().handle(Action::Back);
        assert!(h.state().events.reading.is_none());
        // A game's own feed: its sessions and news together.
        let key = games[0].key.clone();
        let mut mine = h.state().journal.lock().unwrap().clone();
        // Fresh sessions of it, between its news.
        for (i, s) in mine.iter_mut().rev().filter(|s| s.key == key).enumerate() {
            if i > 3 {
                s.start = now - i as u64 * 86400 * 9 - 3600;
                s.end = 0;
            }
        }
        // As many as there were: shown at once, not told anew.
        *h.state().story.lock().unwrap() = mine;
        h.state_mut().open_game(key);
        let at = h
            .state()
            .tabs_of(&games[0])
            .iter()
            .position(|t| *t == crate::app::Tab::Events)
            .unwrap();
        for _ in 0..at {
            h.state_mut().handle(Action::RightTrigger);
        }
        settle(&mut h, 20);
        snap(&mut h, &dir, &format!("game-events-tab{suffix}"));
        let v = h.state_mut().game.as_mut().unwrap();
        v.focus = at + 1;
        h.state_mut().handle(Action::Down);
        snap(&mut h, &dir, &format!("game-events{suffix}"));
        h.state_mut().handle(Action::Down);
        h.state_mut().handle(Action::Down);
        snap(&mut h, &dir, &format!("game-events-down{suffix}"));
        h.state_mut().handle(Action::Select);
        h.state_mut().handle(Action::Select);
        h.state_mut().handle(Action::Accept);
        assert!(h.state().events.reading.is_some());
        h.state_mut().handle(Action::Back);
    }
}

/// A Steam game's tabs (it has the most) in a small window.
#[test]
#[ignore]
fn many_tabs() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1280.0, 720.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let most = h
        .state()
        .games
        .iter()
        .filter(|g| g.source == crate::game::Source::Steam)
        .max_by_key(|g| h.state().tabs_of(g).len())
        .map(|g| g.key.clone());
    if let Some(k) = most {
        h.state_mut().open_game(k);
        snap(&mut h, &dir, "many-tabs");
        // Back from the first to the last: the row follows.
        h.state_mut().handle(Action::LeftTrigger);
        snap(&mut h, &dir, "many-tabs-last");
    }
}

/// The mouse on the ribbon: a click takes a card and a drag turns it, also
/// after a right click had the game's menu.
#[test]
#[ignore]
fn mouse_after_the_menu() {
    use egui::{Event, PointerButton, Pos2, pos2};
    type H = Harness<'static, App>;
    let mut h = harness_at([1280.0, 720.0], 1.0 / 60.0);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    settle(&mut h, 60);
    assert!(h.state().games.len() > 4, "games to turn");
    fn button(h: &mut H, at: Pos2, button: PointerButton, pressed: bool) {
        h.input_mut().events.extend([
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() },
        ]);
        h.step();
    }
    let click = |h: &mut H, at: Pos2, b: PointerButton| {
        button(h, at, b, true);
        button(h, at, b, false);
        settle(h, 60);
    };
    let beside = pos2(960.0, 260.0);
    let works = |h: &mut H, when: &str| {
        let was = h.state().home.sel;
        click(h, beside, PointerButton::Primary);
        assert!(h.state().game.is_none());
        assert_ne!(h.state().home.sel, was, "a click {when}");
        let was = h.state().home.sel;
        button(h, beside, PointerButton::Primary, true);
        for i in 1..=20 {
            h.input_mut().events.push(Event::PointerMoved(beside - egui::vec2(20.0 * i as f32, 0.0)));
            h.step();
        }
        button(h, beside - egui::vec2(400.0, 0.0), PointerButton::Primary, false);
        settle(h, 60);
        assert_ne!(h.state().home.sel, was, "a drag {when}");
    };
    works(&mut h, "before any menu");
    click(&mut h, beside, PointerButton::Secondary);
    assert!(h.state().menu.is_some(), "the menu");
    h.state_mut().handle(Action::Back);
    settle(&mut h, 60);
    assert!(h.state().menu.is_none());
    works(&mut h, "after the menu");
}

/// B leads out of every tab of a game's page, however many there are:
/// from inside to the tab, from the tab off the page.
#[test]
#[ignore]
fn out_of_every_tab() {
    use crate::app::Tab;
    use crate::ui::game_page::INSIDE;
    let mut h = harness([1280.0, 720.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // The demo module under four names.
    let ex = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/modules/demo");
    let dir = std::env::temp_dir().join(format!("lenta-tabs-{}", std::process::id()));
    let about = std::fs::read_to_string(ex.join("module.json")).unwrap();
    for n in 1..=4 {
        let to = dir.join(format!("demo{n}"));
        std::fs::create_dir_all(&to).unwrap();
        for f in std::fs::read_dir(&ex).unwrap().flatten().filter(|f| f.path().is_file()) {
            std::fs::copy(f.path(), to.join(f.file_name())).unwrap();
        }
        let mut m: serde_json::Value = serde_json::from_str(&about).unwrap();
        m["id"] = serde_json::json!(format!("demo{n}"));
        std::fs::write(to.join("module.json"), m.to_string()).unwrap();
    }
    h.state_mut().mods = crate::ui::modules::Mods::load_from(vec![(dir.clone(), false)]);
    assert_eq!(h.state().mods.list.len(), 4);
    let key = h
        .state()
        .games
        .iter()
        .max_by_key(|g| h.state().tabs_of(g).len())
        .map(|g| g.key.clone())
        .expect("a game");
    for grouped in [true, false] {
        h.state_mut().cfg.group_mod_tabs = grouped;
        let g = h.state().game_by_key(&key).unwrap().clone();
        let tabs = h.state().tabs_of(&g);
        println!("grouped {grouped}: {} tabs", tabs.len());
        assert!(grouped || tabs.len() > 9, "enough of them to matter");
        for (i, t) in tabs.iter().enumerate() {
            h.state_mut().open_game(key.clone());
            let v = h.state_mut().game.as_mut().unwrap();
            v.tab = *t;
            v.focus = i + 1;
            settle(&mut h, 3);
            assert_ne!(h.state().game.as_ref().unwrap().focus, INSIDE, "tab {i}");
            h.state_mut().handle(Action::Down);
            settle(&mut h, 3);
            let inside = h.state().game.as_ref().unwrap().focus == INSIDE;
            assert!(inside || !matches!(t, Tab::Module(_) | Tab::Launch), "tab {i}");
            if inside {
                h.state_mut().handle(Action::Back);
                assert_eq!(h.state().game.as_ref().unwrap().focus, i + 1, "tab {i}");
            }
            h.state_mut().handle(Action::Back);
            assert!(h.state().game.is_none(), "tab {i} ({t:?}) holds");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore]
fn festive() {
    use crate::config::Festive as F;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    for (size, tag) in [([1600.0, 900.0], ""), ([1280.0, 720.0], "-720")] {
        let mut h = harness(size);
        for _ in 0..200 {
            h.step();
            if !h.state().scanning {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        for (f, name) in [
            (F::NewYear, "newyear"),
            (F::Halloween, "halloween"),
            (F::Valentine, "valentine"),
            (F::WomensDay, "womensday"),
            (F::Easter, "easter"),
            (F::Cosmonautics, "space"),
        ] {
            h.state_mut().cfg.festive = f;
            snap(&mut h, &dir, &format!("festive-{name}{tag}"));
        }
        if tag.is_empty() {
            // A vertical ribbon: the scene over it, the text beside.
            h.state_mut().cfg.orientation = Orientation::Vertical;
            for (f, name) in [(F::NewYear, "newyear"), (F::Halloween, "halloween")] {
                h.state_mut().cfg.festive = f;
                snap(&mut h, &dir, &format!("festive-{name}-vertical"));
            }
            h.state_mut().cfg.orientation = Orientation::Horizontal;
            // Buttons dressed up: a game's page.
            let key = h.state().games.first().map(|g| g.key.clone());
            if let Some(k) = key {
                h.state_mut().open_game(k);
                for (f, name) in [
                    (F::NewYear, "newyear"),
                    (F::Halloween, "halloween"),
                    (F::Valentine, "valentine"),
                    (F::WomensDay, "womensday"),
                    (F::Easter, "easter"),
                    (F::Cosmonautics, "space"),
                ] {
                    h.state_mut().cfg.festive = f;
                    snap(&mut h, &dir, &format!("festive-{name}-game"));
                }
            }
        }
    }
}

/// The interface scale, the long text, and the field without the launcher's
/// own keyboard.
#[test]
#[ignore]
fn scale_and_keyboard() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1920.0, 1080.0]);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Nothing known of the screen here: the system's scale.
    assert_eq!(h.state().zoom, 1.0);
    for pct in [75, 150, 300] {
        h.state_mut().cfg.ui_scale = pct;
        h.state_mut().page = crate::app::Page::Home;
        snap(&mut h, &dir, &format!("scale-{pct}-home"));
        h.state_mut().page = crate::app::Page::Settings;
        h.state_mut().settings_tab(crate::ui::settings::LOOK as i32);
        h.state_mut().set.sel = 18;
        h.state_mut().set.follow = true;
        snap(&mut h, &dir, &format!("scale-{pct}-settings"));
    }
    assert!((h.state().zoom - 1920.0 / 1120.0).abs() < 0.05);
    h.state_mut().cfg.ui_scale = 150;
    settle(&mut h, 3);
    let long = "PROTON_ENABLE_WAYLAND=1 ".repeat(20);
    let got = Rc::new(RefCell::new(String::new()));
    for on in [true, false] {
        h.state_mut().cfg.osk = on;
        let g = got.clone();
        h.state_mut()
            .type_text("Параметры".into(), String::new(), move |_, s| {
                *g.borrow_mut() = s
            });
        h.input_mut().events.push(egui::Event::Text(long.clone()));
        settle(&mut h, 2);
        if !on {
            // The pad's letters belong to the other keyboard; its commits
            // and deletions land here.
            for a in [Action::Accept, Action::Select, Action::Actions] {
                h.state_mut().handle(a);
            }
            assert!(h.state().osk.is_some());
            use egui::{Event::Ime, ImeEvent as I};
            for e in [
                Ime(I::Commit("%commandx".into())),
                Ime(I::DeleteSurrounding { before_chars: 1, after_chars: 0 }),
                Ime(I::Preedit { text: "%".into(), active_range_chars: None }),
            ] {
                h.input_mut().events.push(e);
            }
            settle(&mut h, 2);
        }
        snap(&mut h, &dir, if on { "osk-long" } else { "osk-bare" });
        h.state_mut().handle(Action::Menu);
        assert!(h.state().osk.is_none());
        let want = if on { long.trim().to_string() } else { format!("{long}%command%") };
        assert_eq!(*got.borrow(), want);
    }
}

/// A finger: every list scrolls (and glides), nothing is switched or
/// dragged on the way; held still it lifts a card or opens its menu.
#[test]
#[ignore]
fn finger() {
    use crate::app::Tab;
    use egui::{Event, Pos2, TouchPhase, pos2, vec2};
    type H = Harness<'static, App>;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1280.0, 720.0], 1.0 / 60.0);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // As winit gives it: the touch, and the mouse it is taken for.
    fn touch(h: &mut H, phase: TouchPhase, at: Pos2) {
        let mut ev = vec![Event::Touch {
            device_id: egui::TouchDeviceId(7),
            id: egui::TouchId(1),
            phase,
            pos: at,
            force: None,
        }];
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        match phase {
            TouchPhase::Start => ev.extend([Event::PointerMoved(at), button(true)]),
            TouchPhase::Move => ev.push(Event::PointerMoved(at)),
            _ => ev.extend([button(false), Event::PointerGone]),
        }
        h.input_mut().events.extend(ev);
        h.step();
    }
    fn swipe(h: &mut H, from: Pos2, to: Pos2) {
        touch(h, TouchPhase::Start, from);
        for i in 1..=10 {
            touch(h, TouchPhase::Move, from + (to - from) * (i as f32 / 10.0));
        }
        touch(h, TouchPhase::End, to);
    }
    fn hold(h: &mut H, at: Pos2) {
        touch(h, TouchPhase::Start, at);
        for _ in 0..33 {
            h.step();
        }
    }
    let up = |h: &mut H, at: Pos2| swipe(h, at, at - vec2(0.0, 200.0));
    let steps = |h: &mut H, n: usize| {
        for _ in 0..n {
            h.step();
        }
    };

    // The library: scrolled, gliding on; nothing dragged or opened.
    h.state_mut().go(Page::Library);
    h.state_mut().lib.filter = 0;
    steps(&mut h, 20);
    let at = pos2(700.0, 560.0);
    up(&mut h, at);
    let s0 = h.state().lib.scroll;
    assert!(h.state().libv.drag.is_none() && h.state().game.is_none());
    steps(&mut h, 30);
    let s1 = h.state().lib.scroll;
    eprintln!("library: {s0} then {s1}");
    assert!(s0 > 100.0 || s1 > 0.0, "library still: {s0}");
    // A pad's move ends the glide.
    h.state_mut().lib.scroll = 0.0;
    h.state_mut().lib.sel = 0;
    h.state_mut().handle(Action::Home);
    steps(&mut h, 30);

    // Held: lifted; let go there: its menu. Held and moved: dropped.
    let tile = h.state().libv.tile0.expect("no tile").center();
    let key = h.state().lib_first_key();
    hold(&mut h, tile);
    assert_eq!(h.state().libv.drag.as_deref(), Some(key.as_str()), "not lifted");
    touch(&mut h, TouchPhase::End, tile);
    steps(&mut h, 3);
    assert!(h.state().libv.drag.is_none());
    assert!(h.state().game.is_none(), "the hold also tapped");
    assert!(h.state().menu.is_some(), "no menu after a hold");
    h.state_mut().menu = None;
    h.step();
    hold(&mut h, tile);
    let target = h.state().libv.drop_rows[0].0.center();
    for i in 1..=8 {
        touch(&mut h, TouchPhase::Move, tile + (target - tile) * (i as f32 / 8.0));
    }
    assert_eq!(h.state().lib.scroll, 0.0, "scrolled while dragging");
    touch(&mut h, TouchPhase::End, target);
    steps(&mut h, 3);
    assert!(h.state().menu.is_none());
    // Onto "New collection": it asks for the name.
    assert!(h.state().osk.is_some(), "not dropped");
    h.state_mut().osk = None;

    // Settings: scrolled over switches without flipping any; a slider only
    // sideways.
    h.state_mut().go(Page::Settings);
    h.state_mut().settings_tab(crate::ui::settings::LOOK as i32);
    steps(&mut h, 20);
    let before = h.state().cfg.clone();
    for x in [300.0, 500.0, 600.0] {
        up(&mut h, pos2(x, 560.0));
        steps(&mut h, 60);
    }
    assert!(h.state().set.scroll > 300.0, "settings still");
    assert!(h.state().cfg == before, "a swipe changed a setting");
    // A button stops the glide.
    h.state_mut().handle(Action::Home);
    h.state_mut().set.scroll = 0.0;
    steps(&mut h, 5);
    // The Size slider's row, under two headings.
    let y = 112.0 + 50.0 + 5.0 * 54.0 + 50.0 + 2.0 * 54.0 + 24.0;
    swipe(&mut h, pos2(520.0, y), pos2(600.0, y));
    steps(&mut h, 3);
    assert!(h.state().cfg.card_size != before.card_size, "slider still");
    assert_eq!(h.state().set.scroll, 0.0);
    h.state_mut().cfg = before;

    // The other pages.
    h.state_mut().go(Page::System);
    steps(&mut h, 20);
    up(&mut h, at);
    assert!(h.state().sys.scroll > 50.0, "system still");
    h.state_mut().go(Page::Proton);
    for _ in 0..100 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let was = h.state().proton.scroll;
    up(&mut h, at);
    eprintln!("proton: {was} -> {}", h.state().proton.scroll);

    // Home: a card held gives its menu, which a finger scrolls when long.
    h.state_mut().go(Page::Home);
    steps(&mut h, 60);
    hold(&mut h, pos2(670.0, 230.0));
    assert!(h.state().menu.is_some(), "no menu on Home");
    touch(&mut h, TouchPhase::End, pos2(670.0, 230.0));
    steps(&mut h, 3);
    assert!(h.state().menu.is_some() && h.state().game.is_none());
    h.state_mut().menu = None;

    // A window with a list: the finger's, and the page under it still.
    let many: Vec<_> = (0..40)
        .map(|i| crate::ui::choose::Row::new(format!("Row {i}"), ""))
        .collect();
    h.state_mut().choose("List", "", many, |_, _| {});
    steps(&mut h, 5);
    up(&mut h, at);
    steps(&mut h, 40);
    let c = h.state().modals.choose.as_ref().expect("closed by a swipe").scroll;
    assert!(c > 150.0, "window still: {c}");
    snap(&mut h, &dir, "finger-window");
    h.state_mut().modals.choose = None;

    // A game's page: scrolled; Y and the button give the menu, without
    // "Open".
    let key = h.state().games[0].key.clone();
    h.state_mut().open_game(key);
    settle(&mut h, 25);
    snap(&mut h, &dir, "game-menu-button");
    h.state_mut().handle(Action::Actions);
    assert!(h.state().menu.is_some());
    snap(&mut h, &dir, "game-menu");
    h.state_mut().handle(Action::Back);
    assert!(h.state().menu.is_none() && h.state().game.is_some());
    let g = h.state().games[0].clone();
    for t in h.state().tabs_of(&g) {
        {
            let v = h.state_mut().game.as_mut().unwrap();
            v.tab = t;
            v.focus = 1;
            v.scroll = 0.0;
            v.folded = false;
        }
        settle(&mut h, 20);
        let max = h.state().game.as_ref().unwrap().max_scroll;
        up(&mut h, pos2(700.0, 620.0));
        steps(&mut h, 5);
        let v = h.state().game.as_ref().expect("page closed");
        let tab = if matches!(t, Tab::Module(_)) { "module" } else { "own" };
        eprintln!("{tab} tab {}: {:.0} of {max:.0}", t.no(), v.scroll);
        assert!(max < 1.0 || v.scroll > 0.0 || v.max_scroll < 1.0, "tab still");
        if h.state().menu.is_some() || h.state().modal_open() {
            panic!("a swipe opened something on tab {}", t.no());
        }
    }

    // The side panel's choice: the snow lies over its outline.
    h.state_mut().game = None;
    h.state_mut().go(Page::Home);
    h.state_mut().cfg.festive = crate::config::Festive::NewYear;
    h.state_mut().handle(Action::View);
    snap(&mut h, &dir, "side-snow");
}

/// The base filled from the network, then Lenta started with an empty
/// cache and no network: cards, a game's page and Settings as they were.
///   LENTA_SHOT_DIR=/tmp/shots cargo test offline_base -- --ignored --nocapture
#[test]
#[ignore]
fn offline_base() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("lenta-offline-{}", std::process::id()));
    let data = tmp.join("data");
    std::fs::create_dir_all(&data).unwrap();
    for f in ["programs.json", "art.json"] {
        let _ = std::fs::copy(crate::progs::data_dir().join(f), data.join(f));
    }
    unsafe {
        std::env::set_var("LENTA_DATA", &data);
        std::env::set_var("LENTA_CACHE", tmp.join("cache"));
    }
    crate::i18n::set(crate::i18n::Lang::Ru);
    let cfg = crate::config::Config::default();
    let mut games = crate::sources::scan(&cfg);
    crate::sources::web::enrich(&mut games);
    crate::sources::web::apply_picks(&mut games);
    crate::sources::sort(&mut games, crate::config::Sort::Recent);
    games.truncate(5);
    let t = std::time::Instant::now();
    std::thread::scope(|s| {
        for g in &games {
            s.spawn(|| {
                let went = crate::base::fill_one(&crate::base::todo_of(g), "russian");
                println!("{}: {} things, {} failed", g.title, went.len(), went.iter().filter(|w| !**w).count());
            });
        }
    });
    crate::base::remember(games.iter());
    println!("filled in {:.1?}", t.elapsed());
    // No network and nothing in the cache from here on.
    unsafe {
        std::env::set_var("LENTA_OFFLINE", "1");
        std::env::set_var("LENTA_CACHE", tmp.join("empty"));
    }
    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    for g in &games {
        let g = h.state().game_by_key(&g.key).unwrap().clone();
        let have = |a: &Option<crate::game::Art>| a.as_ref().is_some_and(|a| crate::base::picture(a).is_some());
        let a = &g.art;
        println!(
            "{}: cover {} wide {} back {} logo {}",
            g.title,
            have(&a.portrait) || have(&a.portrait_alt),
            have(&a.landscape) || have(&a.landscape_alt),
            have(&a.hero),
            have(&a.logo)
        );
        // Nothing of what there was is lost.
        let was = &games.iter().find(|x| x.key == g.key).unwrap();
        assert_eq!(g.info_appid(), was.info_appid());
        for (x, y) in [
            (&a.portrait, &was.art.portrait),
            (&a.landscape, &was.art.landscape),
            (&a.hero, &was.art.hero),
        ] {
            assert_eq!(x, y);
            assert!(have(x) || x.is_none(), "{}: {x:?}", g.title);
        }
    }
    snap(&mut h, &dir, "offline-home");
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "offline-game");
    h.state_mut().handle(Action::RightTrigger);
    snap(&mut h, &dir, "offline-achievements");
    std::fs::remove_dir_all(tmp).unwrap();
}

/// The hub: this device and another one meet in a folder (all in a
/// temporary place), and what Lenta shows of it.
///   LENTA_SHOT_DIR=/tmp/shots cargo test hub_meets -- --ignored --nocapture
#[test]
#[ignore]
fn hub_meets() {
    use crate::app::Page;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("lenta-hub-shots-{}", std::process::id()));
    let (data, disk) = (tmp.join("data"), tmp.join("disk"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&disk).unwrap();
    let _ = std::fs::copy(crate::progs::data_dir().join("programs.json"), data.join("programs.json"));
    unsafe {
        std::env::remove_var("LENTA_DRY_RUN");
        std::env::set_var("LENTA_DATA", &data);
    }
    let root = crate::hub::prepare(&disk).unwrap();
    let me = crate::hub::new_profile(&root, "Ник").unwrap();
    crate::hub::new_profile(&root, "Гость").unwrap();
    // What another device left there.
    let games = crate::sources::scan(&crate::config::Config::default());
    let g = games.iter().find(|g| g.source == crate::game::Source::Own).expect("an own game");
    let now = crate::progs::now();
    let s = crate::journal::Session {
        key: "own:elsewhere".into(),
        title: g.title.clone(),
        appid: g.info_appid(),
        start: now - 86400,
        end: now - 86400 + 7200,
        secs: 7200,
        ..Default::default()
    };
    let other = root.join("profiles").join(&me.id).join("ab12");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("device.json"), br#"{"name":"rog-ally"}"#).unwrap();
    std::fs::write(other.join("journal.json"), serde_json::to_vec(&vec![s]).unwrap()).unwrap();
    crate::hub::join(&root, &me).unwrap();
    crate::hub::exchange(&[], crate::hub::earned_here(&games));
    assert_eq!(crate::hub::went(), Some(Ok(())));
    assert_eq!(crate::hub::devices(), ["rog-ally"]);
    unsafe { std::env::set_var("LENTA_DRY_RUN", "1") };

    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..300 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    settle(&mut h, 5);
    // Two hours on the other device are this game's here.
    assert_eq!(h.state().game_by_key(&g.key).unwrap().playtime_min, Some(120));
    h.state_mut().go(Page::Settings);
    // The last tab is one back from the first.
    h.state_mut().handle(Action::LeftTrigger);
    for _ in 0..2 {
        h.state_mut().handle(Action::Down);
    }
    snap(&mut h, &dir, "hub-settings");
    h.state_mut().hub_menu();
    snap(&mut h, &dir, "hub-menu");
    h.state_mut().modals.choose = None;
    h.state_mut().hub_profiles(root.clone());
    snap(&mut h, &dir, "hub-profiles");
    // The saves' windows, on made-up versions.
    let w = crate::saves::What::of(h.state().game_by_key(&g.key).unwrap()).unwrap();
    let v = |id: &str, name: &str, ago: u64| crate::saves::Version {
        id: id.into(),
        device: name.into(),
        device_name: name.into(),
        time: now - ago,
        files: vec![crate::saves::File { size: 540_000, time: now - ago, ..Default::default() }; 3],
        ..Default::default()
    };
    let all = vec![v("2", &crate::hub::local().device, 900), v("1", "rog-ally", 7200)];
    let place = "game/b1/Saved/SaveGames/7".to_string();
    h.state_mut().modals.choose = None;
    let saved = |v: &crate::saves::Version, hub, hash: &str, mark: &str| crate::saves::Saved {
        v: crate::saves::Version { hash: hash.into(), mark: mark.into(), ..v.clone() },
        hub,
    };
    let book = crate::saves::Book {
        list: vec![
            saved(&all[0], false, "now", ""),
            saved(&v("3", "here", 1800), false, "x", crate::saves::UNDO),
            saved(&v("4", "here", 5400), false, "y", crate::saves::KEPT),
            saved(&all[1], true, "z", ""),
        ],
        now: "now".into(),
        places: vec![place],
        hub: Some(Ok(())),
        ..Default::default()
    };
    h.state_mut().saves_open(&g.key, w.clone(), book.clone());
    snap(&mut h, &dir, "saves-menu");
    h.state_mut().modals.choose = None;
    h.state_mut().saves_list(g.key.clone(), w.clone(), book.clone());
    snap(&mut h, &dir, "saves-list");
    h.state_mut().modals.choose = None;
    h.state_mut().saves_one(g.key.clone(), w.clone(), book.list[1].clone());
    snap(&mut h, &dir, "saves-one");
    h.state_mut().modals.choose = None;
    h.state_mut().saves_apart(w.clone(), "2".into(), all.into_iter().rev().collect(), None);
    snap(&mut h, &dir, "saves-apart");
    h.state_mut().modals.choose = None;
    let c = |r: &str| crate::saves::Candidate { rule: r.into(), files: 4, bytes: 627_699 };
    let found = vec![c("home/AppData/Local/Townfall/Saved/SaveGames"), c("game/Profiles")];
    h.state_mut().saves_where(w, found);
    snap(&mut h, &dir, "saves-where");
    h.state_mut().modals.choose = None;
    h.state_mut().open_menu(crate::ui::menu::MenuFor::Game(g.key.clone()), None);
    snap(&mut h, &dir, "saves-in-menu");
    h.state_mut().menu = None;
    h.state_mut().program_settings(&g.key);
    snap(&mut h, &dir, "kit-program");
    h.state_mut().modals.choose = None;
    let c = |title: &str, whole| crate::shelf::Copy {
        title: title.into(),
        whole,
        bytes: 152 << 30,
        device_name: "rog-ally".into(),
        time: now,
        ..Default::default()
    };
    let game = h.state().game_by_key(&g.key).unwrap().clone();
    h.state_mut().shelf_give_menu(game, vec![c(&g.title, true)]);
    snap(&mut h, &dir, "shelf-give");
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "shelf-ask");
    h.state_mut().confirm = None;
    h.state_mut().modals.choose = None;
    h.state_mut().shelf_open(vec![c("Black Myth Wukong", true), c("Dark Souls", false)]);
    snap(&mut h, &dir, "shelf-list");
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "shelf-actions");
    h.state_mut().modals.choose = None;
    // Adding a game another device has set up.
    let r = crate::kit::Recipe {
        title: "Phantom Blade Zero".into(),
        device: "ab12".into(),
        device_name: "rog-ally".into(),
        runner: "GE-Proton11-16-x86_64".into(),
        verbs: ["d3dcompiler_47", "d3dx9", "vcrun2022", "xact"].map(String::from).to_vec(),
        ..Default::default()
    };
    let f = root.join("profiles").join(&me.id).join("recipes/phantom-blade-zero/ab12.json");
    crate::hub::write(&f, &r).unwrap();
    h.state_mut().with_recipe("Phantom Blade: Zero".into(), "/x/PBZ.exe".into(), false, |_, _| {});
    for _ in 0..100 {
        settle(&mut h, 1);
        if h.state().modals.choose.is_some() {
            break;
        }
    }
    snap(&mut h, &dir, "kit-how");
    assert_eq!(h.state().modals.choose.as_ref().unwrap().rows.len(), 2);
    h.state_mut().modals.choose = None;
    h.state_mut().menu = None;
    h.state_mut().modals.choose = None;
    // The folder browser gives the folder it is in.
    let got = std::rc::Rc::new(std::cell::RefCell::new(None));
    let out = got.clone();
    h.state_mut().pick_folder("Где держать хаб", move |_, p| *out.borrow_mut() = Some(p));
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "hub-folder");
    h.state_mut().handle(Action::Accept);
    assert_eq!(*got.borrow(), dirs::home_dir());
    std::fs::remove_dir_all(tmp).unwrap();
}

/// The library's Hub tab over a made-up hub (all in a temporary place):
/// its cards, shelves and windows, then the drive gone and back.
///   LENTA_SHOT_DIR=/tmp/shots cargo test hub_tab -- --ignored --nocapture
#[test]
#[ignore]
fn hub_tab() {
    use crate::app::Page;
    use crate::ui::library::LibTab;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("lenta-hub-tab-{}", std::process::id()));
    let (data, disk) = (tmp.join("data"), tmp.join("disk"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&disk).unwrap();
    let _ = std::fs::copy(crate::progs::data_dir().join("programs.json"), data.join("programs.json"));
    unsafe {
        std::env::remove_var("LENTA_DRY_RUN");
        std::env::set_var("LENTA_DATA", &data);
    }
    let root = crate::hub::prepare(&disk).unwrap();
    let me = crate::hub::new_profile(&root, "Ник").unwrap();
    crate::hub::join(&root, &me).unwrap();
    let games = crate::sources::scan(&crate::config::Config::default());
    let own = games
        .iter()
        .find(|g| g.source == crate::game::Source::Own && g.installed)
        .expect("an own game")
        .title
        .clone();
    unsafe { std::env::set_var("LENTA_DRY_RUN", "1") };
    let put = |title: &str, device: &str, whole: bool, id: Option<u32>, gb: u64| {
        let name = crate::hub::game_id(None, title);
        let d = root.join("games").join(format!("{name}__{device}"));
        std::fs::create_dir_all(d.join("Game")).unwrap();
        let c = crate::shelf::Copy {
            title: title.into(),
            folder: "Game".into(),
            exe: "game.exe".into(),
            whole,
            device: device.into(),
            device_name: device.into(),
            time: crate::progs::now(),
            bytes: gb << 30,
            recipe: crate::kit::Recipe { steam_id: id, ..Default::default() },
            ..Default::default()
        };
        crate::hub::write(&d.join("game.json"), &c).unwrap();
    };
    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..300 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let look = |h: &mut Harness<'static, App>, n: Option<usize>| {
        h.state_mut().hub_look();
        for _ in 0..100 {
            settle(h, 1);
            let now = h.state().hubtab.list.as_ref().map(|r| r.as_ref().ok().map(Vec::len));
            if now == Some(n) {
                return;
            }
        }
        panic!("the hub was not read");
    };
    h.state_mut().go(Page::Library);
    let tabs = h.state().lib_tabs();
    assert_eq!(tabs[tabs.len() - 1], LibTab::Mine);
    h.state_mut().lib.filter = tabs.iter().position(|t| *t == LibTab::Hub).expect("the Hub tab");
    h.state_mut().libv.side = false;
    look(&mut h, Some(0));
    snap(&mut h, &dir, "hubtab-empty");
    put(&own, "laptop", true, None, 7);
    put("Hollow Knight", "rog-ally", true, Some(367520), 9);
    put("Hades", "laptop", true, Some(1145360), 15);
    put("Hades", "rog-ally", true, Some(1145360), 15);
    put("Celeste", "laptop", false, Some(504230), 1);
    look(&mut h, Some(4));
    std::thread::sleep(std::time::Duration::from_secs(4));
    snap(&mut h, &dir, "hubtab");
    let find = |h: &Harness<'static, App>, id: &str| {
        let Some(Ok(l)) = &h.state().hubtab.list else { panic!() };
        l.iter().position(|e| e.id == id).unwrap() + 1
    };
    // Two copies: which of them; then the window of one.
    h.state_mut().lib.sel = find(&h, "hades");
    h.state_mut().handle(Action::Accept);
    assert_eq!(h.state().modals.choose.as_ref().unwrap().rows.len(), 2);
    snap(&mut h, &dir, "hubtab-copies");
    h.state_mut().handle(Action::Accept);
    assert_eq!(h.state().modals.choose.as_ref().unwrap().rows.len(), 3);
    h.state_mut().handle(Action::Back);
    // One that is here: its page is the first, and opens.
    h.state_mut().lib.sel = find(&h, &crate::hub::game_id(None, &own));
    h.state_mut().handle(Action::Actions);
    assert_eq!(h.state().modals.choose.as_ref().unwrap().rows.len(), 4);
    snap(&mut h, &dir, "hubtab-here");
    h.state_mut().handle(Action::Accept);
    assert!(h.state().game.is_some(), "its page");
    h.state_mut().game = None;
    // Not whole: nothing to take.
    h.state_mut().lib.sel = find(&h, "celeste");
    h.state_mut().handle(Action::Select);
    assert!(!h.state().modals.choose.as_ref().unwrap().rows[0].on);
    h.state_mut().handle(Action::Back);
    // The first tile: which to put there.
    h.state_mut().lib.sel = 0;
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "hubtab-put");
    assert!(h.state().modals.choose.is_some());
    h.state_mut().handle(Action::Back);
    // The shelves: all, not here, here.
    h.state_mut().libv.side = true;
    h.state_mut().handle(Action::Down);
    snap(&mut h, &dir, "hubtab-away");
    h.state_mut().handle(Action::Down);
    settle(&mut h, 3);
    assert_eq!(h.state().libv.shelf, 2);
    // The drive gone, and back by itself.
    let off = tmp.join("off");
    std::fs::rename(&root, &off).unwrap();
    look(&mut h, None);
    snap(&mut h, &dir, "hubtab-unplugged");
    std::fs::rename(&off, &root).unwrap();
    for _ in 0..100 {
        settle(&mut h, 1);
        if matches!(h.state().hubtab.list, Some(Ok(_))) {
            break;
        }
    }
    assert!(matches!(h.state().hubtab.list, Some(Ok(_))), "not back by itself");
    std::fs::remove_dir_all(tmp).unwrap();
}

/// A made-up own game moved for real between two file systems and back
/// (all in temporary folders), stopped half way, and in use.
///   cargo test relocates_for_real -- --ignored --nocapture
#[test]
#[ignore]
fn relocates_for_real() {
    use crate::progs::{Prefix, Program, Store};
    use crate::relocate;
    use std::sync::atomic::{AtomicBool, Ordering};
    let tmp = std::env::temp_dir().join(format!("lenta-move-{}", std::process::id()));
    // Not a tmpfs, so that it is another file system than /tmp's.
    let far = dirs::cache_dir().unwrap().join(format!("lenta-move-{}", std::process::id()));
    unsafe {
        std::env::remove_var("LENTA_DRY_RUN");
        std::env::set_var("LENTA_DATA", tmp.join("data"));
    }
    let (game, pfx) = (tmp.join("My Game"), tmp.join("pfx one"));
    std::fs::create_dir_all(game.join("bin")).unwrap();
    std::fs::create_dir_all(pfx.join("drive_c/users")).unwrap();
    std::fs::create_dir_all(pfx.join("dosdevices")).unwrap();
    std::fs::create_dir_all(&far).unwrap();
    std::os::unix::fs::symlink("../drive_c", pfx.join("dosdevices/c:")).unwrap();
    let body: Vec<u8> = (0..40u32 << 20).map(|i| (i * 31 >> 7) as u8).collect();
    std::fs::write(game.join("bin/g.exe"), &body).unwrap();
    std::fs::write(pfx.join("drive_c/users/save"), "save").unwrap();
    Store {
        prefixes: vec![Prefix { name: "one".into(), path: pfx.clone(), runner: "wine".into() }],
        programs: vec![Program {
            id: 1,
            title: "G".into(),
            exe: game.join("bin/g.exe"),
            args: format!("-dir \"{}/bin\"", game.display()),
            prefix: pfx.clone(),
            ..Default::default()
        }],
    }
    .save()
    .unwrap();
    let g = crate::progs::games().remove(0);
    let from = relocate::sources(&g, Some(&game));
    assert_eq!(from, [(game.clone(), false), (pfx.clone(), true)]);
    let plan = relocate::plan(&from, &far).unwrap();
    let whole = |g: &std::path::Path, p: &std::path::Path| {
        assert_eq!(std::fs::read(g.join("bin/g.exe")).unwrap(), body);
        assert_eq!(std::fs::read(p.join("dosdevices/c:/users/save")).unwrap(), b"save");
        let s = Store::load();
        assert_eq!(s.programs[0].exe, g.join("bin/g.exe"));
        assert_eq!(s.programs[0].args, format!("-dir \"{}/bin\"", g.display()));
        assert_eq!((&*s.programs[0].prefix, &*s.prefixes[0].path), (p, p));
    };
    let stop = AtomicBool::new(false);
    // Stopped half way: nothing left there, all as it was.
    let r = relocate::run(&plan, &[], &|p| if p.done > 0 { stop.store(true, Ordering::Relaxed) }, &stop);
    println!("stopped: {r:?}");
    assert!(r.is_err() && !far.join("My Game").exists());
    whole(&game, &pfx);
    stop.store(false, Ordering::Relaxed);
    // Something of Wine's runs in the prefix.
    let mut busy = std::process::Command::new("sleep").arg("20").env("WINEPREFIX", &pfx).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(relocate::run(&plan, &[], &|_| {}, &stop).is_err());
    busy.kill().unwrap();
    busy.wait().unwrap();
    // Played during the copying.
    let save = pfx.join("drive_c/users/save");
    let r = relocate::run(
        &plan,
        &[],
        &|p| if p.done > 0 { std::fs::write(&save, "save").unwrap() },
        &stop,
    );
    println!("played: {r:?}");
    assert!(r.is_err() && !far.join("My Game").exists());
    whole(&game, &pfx);
    // There, on one file system by renaming, and back.
    assert_eq!(relocate::run(&plan, &[], &|_| {}, &stop), Ok(None));
    assert!(!game.exists() && !pfx.exists());
    let there = (far.join("My Game"), far.join("Prefixes/pfx one"));
    whole(&there.0, &there.1);
    let g = crate::progs::games().remove(0);
    for (folder, base) in [(there.0.clone(), far.join("near")), (far.join("near/My Game"), tmp.clone())] {
        let g = crate::progs::Store::load().programs.first().map(|_| crate::progs::games().remove(0)).unwrap_or(g.clone());
        let plan = relocate::plan(&relocate::sources(&g, Some(&folder)), &base).unwrap();
        assert_eq!(relocate::run(&plan, &[], &|_| {}, &stop), Ok(None));
        whole(&base.join("My Game"), &base.join("Prefixes/pfx one"));
    }
    std::fs::remove_dir_all(tmp).unwrap();
    std::fs::remove_dir_all(far).unwrap();
}

/// The windows of moving an own and a Lutris game (dry run).
#[test]
#[ignore]
fn relocate_windows() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..300 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    use crate::game::Source;
    let games: Vec<_> = h
        .state()
        .games
        .iter()
        .filter(|g| g.installed && matches!(g.source, Source::Own | Source::Lutris))
        .cloned()
        .collect();
    for g in games {
        let n = g.key.replace(':', "-");
        h.state_mut().manage_move(&g.key);
        snap(&mut h, &dir, &format!("move-{n}-where"));
        let c = h.state().modals.choose.as_ref();
        println!("{}: {:?}", g.title, c.map(|c| (c.title.clone(), c.rows.clone())));
        h.state_mut().handle(Action::Accept);
        snap(&mut h, &dir, &format!("move-{n}-ask"));
        println!("   asked {} toast", h.state().confirm.is_some());
        h.state_mut().confirm = None;
        h.state_mut().modals.choose = None;
        assert!(h.state().manage.job.is_none());
    }
}

/// Two devices and two profiles, in temporary folders: saves given, taken,
/// asked about, each profile's its own.
///   cargo test saves_travel -- --ignored --nocapture
#[test]
#[ignore]
fn saves_travel() {
    use crate::hub::{self, Local};
    use crate::saves::{self, Before, What};
    use std::path::Path;
    let tmp = std::env::temp_dir().join(format!("lenta-travel-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join("disk")).unwrap();
    unsafe { std::env::remove_var("LENTA_DRY_RUN") };
    let root = hub::prepare(&tmp.join("disk")).unwrap();
    let (p, q) = (hub::new_profile(&root, "P").unwrap(), hub::new_profile(&root, "Q").unwrap());
    let dev = |n: &str| tmp.join(n);
    let what = |n: &str| What {
        id: "app7".into(),
        title: "G".into(),
        appid: Some(7),
        prefix: dev(n).join("pfx"),
        bases: vec![dev(n).join("G")],
    };
    let be = |n: &str, who: &hub::Profile| {
        unsafe { std::env::set_var("LENTA_DATA", dev(n).join("data")) };
        hub::set_local(Local {
            folder: root.clone(),
            device: n.into(),
            profile: who.id.clone(),
            profile_name: who.name.clone(),
            first: p.id.clone(),
            ..Default::default()
        })
        .unwrap();
    };
    for n in ["aa", "bb"] {
        std::fs::create_dir_all(dev(n).join("data/base")).unwrap();
        std::fs::create_dir_all(dev(n).join("G")).unwrap();
        std::fs::create_dir_all(dev(n).join("pfx/drive_c/users/steamuser")).unwrap();
        std::fs::write(dev(n).join("data/base/saves.json"), br#"{"ids":{"7":["game/Saves"]},"names":{}}"#).unwrap();
    }
    let save = |n: &str, s: &str| {
        std::fs::create_dir_all(dev(n).join("G/Saves")).unwrap();
        std::fs::write(dev(n).join("G/Saves/1.sav"), s).unwrap();
    };
    let has = |n: &str| std::fs::read_to_string(dev(n).join("G/Saves/1.sav")).unwrap_or_default();
    let go = |r: Result<Before, String>| match r {
        Ok(Before::Go(d)) => d.is_some(),
        r => panic!("{r:?}"),
    };
    // Played here, gone on with there, and back.
    be("aa", &p);
    assert!(!go(saves::before(&what("aa"))));
    save("aa", "one");
    assert_eq!(saves::after(&what("aa")), Ok(false));
    be("bb", &p);
    assert!(go(saves::before(&what("bb"))));
    assert_eq!(has("bb"), "one");
    save("bb", "two");
    saves::after(&what("bb")).unwrap();
    be("aa", &p);
    assert!(go(saves::before(&what("aa"))));
    assert_eq!(has("aa"), "two");
    // Nothing new: nothing done, nothing given again.
    assert!(!go(saves::before(&what("aa"))));
    assert_eq!(saves::history(&what("aa")).unwrap().len(), 2);

    // The hub away: played on both, asked once it is back.
    let away = tmp.join("away");
    std::fs::rename(&root, &away).unwrap();
    assert!(matches!(saves::before(&what("aa")), Ok(Before::Away(None))));
    save("aa", "aa's");
    assert!(saves::after(&what("aa")).is_err());
    std::fs::rename(&away, &root).unwrap();
    be("bb", &p);
    save("bb", "bb's");
    saves::after(&what("bb")).unwrap();
    be("aa", &p);
    // Given by itself when the hub is seen again.
    saves::sweep(&[what("aa")]);
    let Ok(Before::Choose { mine, all }) = saves::before(&what("aa")) else { panic!() };
    assert_eq!((all.len(), has("aa").as_str()), (2, "aa's"));
    let theirs = all.iter().find(|v| v.id != mine).unwrap();
    saves::choose(&what("aa"), &theirs.id).unwrap();
    assert_eq!(has("aa"), "bb's");
    assert!(!go(saves::before(&what("aa"))));
    // Settled for the other device too.
    be("bb", &p);
    go(saves::before(&what("bb")));
    assert_eq!(has("bb"), "bb's");
    // The one not chosen is still there to go back to.
    let old = saves::history(&what("bb")).unwrap().into_iter().find(|v| v.id == mine).unwrap();
    saves::choose(&what("bb"), &old.id).unwrap();
    assert_eq!(has("bb"), "aa's");
    be("aa", &p);
    assert!(go(saves::before(&what("aa"))));
    assert_eq!(has("aa"), "aa's");

    // Another plays here: from nothing, and the first finds theirs again.
    let ach = dev("aa").join("pfx/drive_c/users/steamuser/AppData/Roaming/GSE Saves/7/achievements.json");
    std::fs::create_dir_all(ach.parent().unwrap()).unwrap();
    std::fs::write(&ach, "{}").unwrap();
    be("aa", &q);
    go(saves::before(&what("aa")));
    assert!(has("aa").is_empty() && !ach.exists());
    save("aa", "q's");
    saves::after(&what("aa")).unwrap();
    be("aa", &p);
    go(saves::before(&what("aa")));
    assert_eq!(has("aa"), "aa's");
    assert!(ach.exists());
    // With the hub away it is said whose they are.
    be("aa", &q);
    std::fs::rename(&root, &away).unwrap();
    assert!(matches!(saves::before(&what("aa")), Ok(Before::Away(Some(_)))));
    std::fs::rename(&away, &root).unwrap();
    go(saves::before(&what("aa")));
    assert_eq!(has("aa"), "q's");
    assert!(Path::new(&root).exists());
    // An old copy of the game brought back, with saves of then in it: not
    // taken for the latest.
    save("aa", "ancient");
    saves::forget(&what("aa").prefix);
    let Ok(Before::Choose { mine, all }) = saves::before(&what("aa")) else { panic!() };
    let latest = all.iter().find(|v| v.id != mine).unwrap();
    saves::choose(&what("aa"), &latest.id).unwrap();
    assert_eq!(has("aa"), "q's");
    // One the hub knows is followed by the latest at once.
    be("aa", &p);
    go(saves::before(&what("aa")));
    assert_eq!(has("aa"), "aa's");
    save("aa", "newest");
    saves::after(&what("aa")).unwrap();
    save("aa", "aa's");
    saves::forget(&what("aa").prefix);
    assert!(go(saves::before(&what("aa"))));
    assert_eq!(has("aa"), "newest");
    std::fs::remove_dir_all(tmp).unwrap();
}

/// The copies of this device, without a hub and with one, gone back to.
///   cargo test saves_copies -- --ignored --nocapture
#[test]
#[ignore]
fn saves_copies() {
    use crate::hub::{self, Local};
    use crate::saves::{self, Before, Copied, KEPT, What};
    let tmp = std::env::temp_dir().join(format!("lenta-copies-{}", std::process::id()));
    unsafe {
        std::env::remove_var("LENTA_DRY_RUN");
        std::env::set_var("LENTA_DATA", tmp.join("data"));
    }
    let w = What {
        id: "app7".into(),
        title: "G".into(),
        appid: Some(7),
        prefix: tmp.join("pfx"),
        bases: vec![tmp.join("G")],
    };
    let ach = tmp.join("pfx/drive_c/users/steamuser/AppData/Roaming/GSE Saves/7/achievements.json");
    std::fs::create_dir_all(ach.parent().unwrap()).unwrap();
    std::fs::create_dir_all(tmp.join("G/Saves")).unwrap();
    std::fs::create_dir_all(tmp.join("data/base")).unwrap();
    std::fs::write(tmp.join("data/base/saves.json"), br#"{"ids":{"7":["game/Saves"]},"names":{}}"#).unwrap();
    let mut ago = 5000;
    let mut write = |f: &std::path::Path, s: &str| {
        ago -= 100;
        std::fs::write(f, s).unwrap();
        let f = std::fs::File::options().append(true).open(f).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(ago)).unwrap();
    };
    let sav = tmp.join("G/Saves/1.sav");
    let has = || std::fs::read_to_string(&sav).unwrap();
    assert_eq!(saves::copy(&w, "", 20), Ok(Copied::Nothing));
    write(&sav, "one");
    write(&ach, "{}");
    assert_eq!(saves::copy(&w, "", 20), Ok(Copied::New));
    write(&sav, "two");
    write(&ach, "earned");
    // Not copied before going back: it is then.
    let b = saves::book(&w);
    assert_eq!((b.list.len(), b.hub.is_none()), (1, true));
    saves::restore(&w, &b.list[0], 20).unwrap();
    assert_eq!((has().as_str(), std::fs::read_to_string(&ach).unwrap().as_str()), ("one", "earned"));
    let b = saves::book(&w);
    assert_eq!(b.list.len(), 2);
    let two = b.list.iter().find(|s| s.v.mark == saves::UNDO).unwrap();
    saves::restore(&w, two, 20).unwrap();
    assert_eq!(has(), "two");

    // With a hub: what was gone back to is the latest for it as well,
    // though it had it long ago; also when it was away then.
    let root = hub::prepare(&tmp).unwrap();
    let p = hub::new_profile(&root, "P").unwrap();
    hub::set_local(Local { folder: root.clone(), device: "aa".into(), profile: p.id.clone(), first: p.id.clone(), ..Default::default() })
        .unwrap();
    let stays = |what: &str| {
        assert!(matches!(saves::before(&w), Ok(Before::Go(None))));
        assert_eq!(has(), what);
    };
    stays("two");
    for (n, away) in [("three", false), ("four", true)] {
        let was = has();
        write(&sav, n);
        saves::after(&w).unwrap();
        let old = |b: &saves::Book, t: &str| b.list.iter().find(|s| s.v.files.iter().any(|f| f.path.ends_with("1.sav") && f.size == t.len() as u64)).cloned();
        let b = saves::book(&w);
        // By hand: also what the hub has already.
        assert_eq!(saves::copy(&w, KEPT, 20), Ok(Copied::New));
        let to = old(&b, &was).unwrap();
        let gone = tmp.join("gone");
        if away {
            std::fs::rename(&root, &gone).unwrap();
        }
        let r = saves::restore(&w, &to, 20);
        if away {
            std::fs::rename(&gone, &root).unwrap();
        }
        r.unwrap();
        let now = has();
        assert_ne!(now, n);
        stays(&now);
    }
    // Deleted, kept for good or not.
    let b = saves::book(&w);
    let s = b.list.iter().find(|s| !s.hub).unwrap();
    saves::keep_copy(&w, s, true).unwrap();
    saves::drop_copy(&w, s).unwrap();
    assert!(saves::book(&w).list.iter().all(|x| x.hub || x.v.id != s.v.id));
    std::fs::remove_dir_all(tmp).unwrap();
}

/// Ludusavi's real list, and where this machine's games' saves are by it
/// (nothing of theirs is touched).
#[test]
#[ignore]
fn saves_found() {
    let tmp = std::env::temp_dir().join(format!("lenta-found-{}", std::process::id()));
    let mut games = crate::sources::scan(&crate::config::Config::default());
    crate::sources::web::enrich(&mut games);
    unsafe { std::env::set_var("LENTA_DATA", &tmp) };
    let t = std::time::Instant::now();
    for g in &games {
        if let Some(w) = crate::saves::What::of(g) {
            println!("{} ({:?}) {}: {:?}", g.title, g.source, w.id, crate::saves::places(&w));
            println!("   changed lately: {:?}", crate::saves::changed(&w, crate::progs::now() - 60 * 86400));
        }
    }
    println!("{:.1?}, list {} bytes", t.elapsed(), std::fs::metadata(tmp.join("base/saves.json")).unwrap().len());
    std::fs::remove_dir_all(tmp).unwrap();
}

/// The kit for real, in two parts, in ~/.cache/lenta-kit-test: `give`
/// packs this machine's GE-Proton, umu's runtime and winetricks' downloads
/// into a hub; `cook`, run without a network and with empty folders,
/// makes a prefix of them:
///   KIT=give cargo test kit_for_real -- --ignored --nocapture
///   D=~/.cache/lenta-kit-test; mkdir -p $D/two/home/.local/share/Steam/steamapps
///   KIT=cook KIT_DIR=$D HOME=$D/two/home unshare -cn <the test binary> \
///     kit_for_real --ignored --nocapture
#[test]
#[ignore]
fn kit_for_real() {
    use crate::progs::{Prefix, Program, Store};
    use crate::{hub, kit};
    let Some(part) = std::env::var_os("KIT") else { return };
    // `cook` is given another HOME, and this folder by its name.
    let tmp = std::env::var_os("KIT_DIR")
        .map_or_else(|| dirs::home_dir().unwrap().join(".cache/lenta-kit-test"), PathBuf::from);
    let set = |k: &str, v: PathBuf| unsafe { std::env::set_var(k, v) };
    let local = |root: &std::path::Path, device: &str, p: &hub::Profile| hub::Local {
        folder: root.into(),
        device: device.into(),
        profile: p.id.clone(),
        profile_name: p.name.clone(),
        first: p.id.clone(),
        ..Default::default()
    };
    let t = std::time::Instant::now();
    unsafe { std::env::remove_var("LENTA_DRY_RUN") };
    if part == "give" {
        std::fs::create_dir_all(tmp.join("one/pfx/drive_c")).unwrap();
        set("LENTA_DATA", tmp.join("one"));
        std::fs::write(tmp.join("one/pfx/winetricks.log"), "d3dcompiler_47\nvcrun2022\n").unwrap();
        let ge = crate::protonup::tools_dir().unwrap().join("GE-Proton11-16-x86_64");
        let prog = Program { id: 1, title: "Kit".into(), exe: "/x/k.exe".into(), prefix: tmp.join("one/pfx"), args: "-w".into(), ..Default::default() };
        Store {
            prefixes: vec![Prefix { name: "k".into(), path: tmp.join("one/pfx"), runner: ge.display().to_string() }],
            programs: vec![prog.clone()],
        }
        .save()
        .unwrap();
        let root = hub::prepare(&tmp).unwrap();
        let p = hub::new_profile(&root, "P").unwrap();
        hub::set_local(local(&root, "aa", &p)).unwrap();
        kit::give(&[(prog.clone(), None)], true, &|| false).unwrap();
        println!("given in {:.1?}", t.elapsed());
        for k in kit::packs(&root) {
            println!("{:?} {} {}: {} MB of {} MB", k.kind, k.name, k.version, k.size >> 20, k.bytes >> 20);
        }
        println!("parts: {} MB", crate::steamlib::tree_size(&root.join("kit/files")) >> 20);
        let t = std::time::Instant::now();
        kit::give(&[(prog, None)], true, &|| false).unwrap();
        println!("again in {:.1?}", t.elapsed());
        return;
    }
    // Another device: nothing of its own but the hub.
    let two = tmp.join("two");
    set("LENTA_DATA", two.join("lenta"));
    set("XDG_DATA_HOME", two.join("data"));
    set("XDG_CACHE_HOME", two.join("cache"));
    let root = tmp.join("Lenta Hub");
    let p = hub::profiles(&root).remove(0);
    hub::set_local(local(&root, "bb", &p)).unwrap();
    let r = kit::recipes(&root, None, "kit").remove(0);
    println!("{r:?}");
    let no = std::sync::atomic::AtomicBool::new(false);
    let stage = std::sync::Mutex::new("");
    let (p, left) = kit::cook(
        &r,
        "Kit",
        &two.join("pfx"),
        &|x| {
            let mut s = stage.lock().unwrap();
            if *s != x.stage {
                println!("{:.1?} {}", t.elapsed(), x.stage);
                *s = x.stage;
            }
        },
        &no,
    )
    .unwrap();
    println!("cooked in {:.1?}: {p:?}, left {left:?}", t.elapsed());
    println!("in it: {:?}", crate::progs::installed_verbs(&p.path));
    assert!(left.is_none());
    // The prefix whole, with a program in it, to the hub and back.
    std::fs::write(p.path.join("drive_c/in.exe"), "in").unwrap();
    Store {
        prefixes: vec![p.clone()],
        programs: vec![Program { id: 1, title: "In".into(), exe: p.path.join("drive_c/in.exe"), prefix: p.path.clone(), ..Default::default() }],
    }
    .save()
    .unwrap();
    let t = std::time::Instant::now();
    let k = kit::give_prefix(&p, &|_| {}, &no).unwrap();
    println!("prefix given in {:.1?}: {} MB of {} MB", t.elapsed(), k.size >> 20, k.bytes >> 20);
    assert_eq!(kit::prefixes(), [k.clone()]);
    let to = two.join("Prefixes/Kit 2");
    let (q, programs) = kit::take_prefix(&k, &to, &|_| {}, &no).unwrap();
    assert_eq!((&q.path, &q.runner), (&to, &p.runner));
    assert_eq!(programs[0].exe, to.join("drive_c/in.exe"));
    assert_eq!(std::fs::read(&programs[0].exe).unwrap(), b"in");
    assert_eq!(crate::progs::installed_verbs(&to), crate::progs::installed_verbs(&p.path));
    // Wine takes it as its own.
    crate::progs::make_prefix(&q).unwrap();
    println!("and taken in {:.1?}", t.elapsed());
}

/// Whole games to a hub and from it, on two made-up devices (temporary
/// folders; the second one's prefix is made by the system's Wine).
///   cargo test shelf_for_real -- --ignored --nocapture
#[test]
#[ignore]
fn shelf_for_real() {
    use crate::progs::{Prefix, Program, Store};
    use crate::{hub, shelf};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    let tmp = std::env::temp_dir().join(format!("lenta-shelf-real-{}", std::process::id()));
    // Another file system than /tmp's.
    let disk = dirs::home_dir().unwrap().join(format!(".cache/lenta-shelf-{}", std::process::id()));
    std::fs::create_dir_all(&disk).unwrap();
    unsafe { std::env::remove_var("LENTA_DRY_RUN") };
    let root = hub::prepare(&disk).unwrap();
    let who = hub::new_profile(&root, "P").unwrap();
    let be = |n: &str| {
        unsafe { std::env::set_var("LENTA_DATA", tmp.join(n).join("data")) };
        hub::set_local(hub::Local {
            folder: root.clone(),
            device: n.into(),
            profile: who.id.clone(),
            first: who.id.clone(),
            ..Default::default()
        })
        .unwrap();
    };
    let no = AtomicBool::new(false);
    let quiet = |_: crate::steamlib::Progress| {};
    be("aa");
    let (game, pfx) = (tmp.join("aa/My Game"), tmp.join("aa/pfx"));
    std::fs::create_dir_all(game.join("bin")).unwrap();
    std::fs::create_dir_all(pfx.join("drive_c")).unwrap();
    std::fs::create_dir_all(pfx.join("dosdevices")).unwrap();
    let body = vec![5u8; 30 << 20];
    std::fs::write(game.join("bin/g.exe"), &body).unwrap();
    std::fs::write(game.join("data"), "data").unwrap();
    std::fs::write(pfx.join("drive_c/in.exe"), "in").unwrap();
    let prog = |id, title: &str, exe: std::path::PathBuf| Program { id, title: title.into(), exe, prefix: pfx.clone(), args: "-w".into(), ..Default::default() };
    let p = prog(1, "My Game", game.join("bin/g.exe"));
    Store { prefixes: vec![Prefix { name: "one".into(), path: pfx.clone(), runner: "wine".into() }], programs: vec![p.clone()] }.save().unwrap();

    // Stopped: nothing stays there.
    assert!(shelf::give(&p, Some(&game), true, &|x| if x.done > 0 { no.store(true, Ordering::Relaxed) }, &no).is_err());
    no.store(false, Ordering::Relaxed);
    assert!(shelf::list().unwrap().is_empty() && game.join("data").exists());
    // Copied, copied again (nothing to do), moved.
    shelf::give(&p, Some(&game), false, &quiet, &no).unwrap();
    assert!(game.join("data").exists());
    let c = shelf::list().unwrap().remove(0);
    assert!(c.whole && c.exe == Path::new("bin/g.exe"));
    let again = std::sync::Mutex::new(0);
    shelf::give(&p, Some(&game), true, &|x| *again.lock().unwrap() = x.total, &no).unwrap();
    assert_eq!(*again.lock().unwrap(), 0);
    assert!(!game.exists() && Store::load().programs.len() == 1);

    // On another device: a copy, set up by its recipe.
    be("bb");
    let base = tmp.join("bb/Games");
    let left = shelf::take(&shelf::of("my game")[0], &base, &tmp.join("bb/Prefixes/My Game"), false, &quiet, &no).unwrap();
    assert_eq!(left, None);
    let s = Store::load();
    assert_eq!(std::fs::read(&s.programs[0].exe).unwrap(), body);
    assert!(s.programs[0].exe.starts_with(&base) && s.programs[0].args == "-w");
    assert!(s.programs[0].prefix.join("drive_c/windows").is_dir());
    assert_eq!(s.prefixes.len(), 1);

    // Back on the first one, moved: its own entry and prefix, the hub empty.
    be("aa");
    let back = tmp.join("aa/Back");
    shelf::take(&shelf::list().unwrap()[0], &back, &tmp.join("aa/unused"), true, &quiet, &no).unwrap();
    let s = Store::load();
    assert_eq!((s.programs.len(), s.programs[0].id), (1, 1));
    assert_eq!(s.programs[0].exe, back.join("My Game/bin/g.exe"));
    assert_eq!(s.programs[0].prefix, pfx);
    assert!(shelf::list().unwrap().is_empty() && !tmp.join("aa/unused").exists());

    // A game inside its prefix: another there keeps it from being moved.
    let q = prog(2, "Inside", pfx.join("drive_c/in.exe"));
    crate::progs::edit(|s| s.programs.push(q.clone())).unwrap();
    assert!(shelf::give(&q, None, true, &quiet, &no).is_err() && pfx.exists());
    crate::progs::edit(|s| s.programs.retain(|p| p.id == 2)).unwrap();
    shelf::give(&q, None, true, &quiet, &no).unwrap();
    assert!(!pfx.exists());
    let c = shelf::of("Inside").remove(0);
    shelf::take(&c, &back, &tmp.join("aa/unused"), true, &quiet, &no).unwrap();
    let s = Store::load();
    assert_eq!((s.programs.len(), s.programs[0].id, s.prefixes.len()), (1, 2, 1));
    assert_eq!(std::fs::read(&s.programs[0].exe).unwrap(), b"in");
    assert_eq!(s.programs[0].prefix, back.join("Prefixes/pfx"));
    assert!(shelf::list().unwrap().is_empty());
    std::fs::remove_dir_all(tmp).unwrap();
    std::fs::remove_dir_all(disk).unwrap();
    unsafe { std::env::remove_var("LENTA_DATA") };
}

/// Without a hub "To the hub…" is there all the same and leads to
/// choosing its folder.
#[test]
#[ignore]
fn shelf_without_hub() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let tmp = std::env::temp_dir().join(format!("lenta-nohub-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::copy(crate::progs::data_dir().join("programs.json"), tmp.join("programs.json")).unwrap();
    unsafe { std::env::set_var("LENTA_DATA", &tmp) };
    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..300 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let g = h.state().games.iter().find(|g| g.source == crate::game::Source::Own && g.installed).unwrap().clone();
    // Run by itself: a hub of another test in this process is remembered.
    assert!(!crate::hub::active());
    h.state_mut().open_menu(crate::ui::menu::MenuFor::Game(g.key.clone()), None);
    snap(&mut h, &dir, "nohub-menu");
    h.state_mut().menu = None;
    h.state_mut().shelf_menu(&g.key);
    snap(&mut h, &dir, "nohub-pick");
    std::fs::remove_dir_all(tmp).unwrap();
}

/// Made-up Lutris and Hydra games made Lenta's own, in temporary folders;
/// then the windows for this machine's (dry run).
///   cargo test ports_for_real -- --ignored --nocapture
#[test]
#[ignore]
fn ports_for_real() {
    use crate::game::Source;
    use crate::progs::Store;
    use crate::{port, progs, uninstall};
    let tmp = std::env::temp_dir().join(format!("lenta-port-{}", std::process::id()));
    let (lu, hy) = (tmp.join("lutris"), tmp.join("hydra"));
    let game = tmp.join("G");
    for d in [game.clone(), tmp.join("pfx/drive_c"), lu.join("games"), hy.join("wine-prefixes/7/drive_c")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(game.join("a.exe"), "a").unwrap();
    std::fs::write(game.join("b.exe"), "b").unwrap();
    unsafe {
        std::env::set_var("LENTA_DATA", tmp.join("data"));
        std::env::set_var("LENTA_LUTRIS_ROOT", &lu);
    }
    let yml = format!("game:\n  exe: {0}/a.exe\n  prefix: {1}/pfx\n  args: -x\nwine:\n  version: system\n", game.display(), tmp.display());
    std::fs::write(lu.join("games/g-1.yml"), yml).unwrap();
    let db = rusqlite::Connection::open(lu.join("pga.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, slug TEXT, runner TEXT, directory TEXT, playtime REAL, lastplayed INTEGER, service TEXT, configpath TEXT, installed INTEGER, installed_at INTEGER);
         INSERT INTO games VALUES (1, 'My G', 'g', 'wine', '', 2.5, 1700000000, NULL, 'g-1', 1, 5);",
    )
    .unwrap();
    let g = crate::sources::lutris::games().remove(0);
    assert!(port::can(&g));
    let s = port::look(&g).unwrap();
    progs::edit(|st| _ = port::put(st, &g, &s, 150)).unwrap();
    port::forget(&g).unwrap();
    assert!(crate::sources::lutris::games().is_empty());
    let own = progs::games().remove(0);
    assert_eq!((own.title.as_str(), own.source, own.installed, own.last_played), ("My G", Source::Own, true, Some(1700000000)));
    let st = Store::load();
    assert_eq!((st.programs[0].args.as_str(), st.programs[0].played_before, st.prefixes[0].runner.as_str()), ("-x", 150, "wine"));
    // Again (it hadn't been forgotten there): not a second one.
    progs::edit(|st| _ = port::put(st, &g, &s, 150)).unwrap();
    assert_eq!(Store::load().programs, st.programs);
    // Hydra's record: forgotten, the rest of its base as it was.
    let rec = serde_json::json!({"title": "H", "executablePath": game.join("b.exe"), "playTimeInMilliseconds": 600000, "isDeleted": false});
    crate::sources::hydra::tests::fake(&hy, &[("!games!steam:7", rec.clone()), ("!games!steam:8", rec.clone())]);
    let all = uninstall::hydra_records(&hy).unwrap();
    let h = crate::sources::hydra::from_db(&hy, &all).into_iter().find(|g| g.key == "hydra:steam:7").unwrap();
    assert!(port::can(&h));
    let s = port::hydra(&rec, &hy, "steam:7").unwrap();
    progs::edit(|st| _ = port::put(st, &h, &s, 10)).unwrap();
    uninstall::hydra_forget(&hy, "steam:7", false).unwrap();
    let left = crate::sources::hydra::from_db(&hy, &uninstall::hydra_records(&hy).unwrap());
    assert_eq!(left.iter().map(|g| g.installed).filter(|i| *i).count(), 1);
    let p = Store::load().programs[1].clone();
    assert_eq!((p.steam_id, p.prefix), (Some(7), hy.join("wine-prefixes/7")));
    assert!(game.join("a.exe").is_file() && game.join("b.exe").is_file());
    // The diary goes on under the new key, on the disk too.
    let ses = |key: &str| crate::journal::Session { key: key.into(), start: 1, secs: 600, ..Default::default() };
    let j: crate::journal::Shared = std::sync::Arc::new(std::sync::Mutex::new(vec![ses("lutris:1"), ses("lutris:11")]));
    unsafe { std::env::remove_var("LENTA_DRY_RUN") };
    crate::journal::rename(&j, "lutris:1", "own:5");
    let disk = crate::journal::load();
    assert_eq!(disk.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["own:5", "lutris:11"]);
    unsafe {
        std::env::remove_var("LENTA_DATA");
        std::env::remove_var("LENTA_LUTRIS_ROOT");
    }
    std::fs::remove_dir_all(tmp).unwrap();

    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness([1600.0, 900.0]);
    h.state_mut().cfg.lang = crate::i18n::Lang::Ru;
    crate::i18n::set(crate::i18n::Lang::Ru);
    for _ in 0..300 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let games: Vec<_> = h.state().games.iter().filter(|g| port::can(g)).cloned().collect();
    for g in games {
        println!("{} ({}): {:?}", g.title, g.source.name(), port::look(&g));
        h.state_mut().port_menu(&g.key, (g.source == Source::Hydra).then_some(crate::ui::port::Next::Move));
        for _ in 0..100 {
            settle(&mut h, 1);
            if h.state().confirm.is_some() || h.state().modals.choose.is_some() {
                break;
            }
        }
        snap(&mut h, &dir, &format!("port-{}", g.source.name()));
        assert!(h.state().confirm.is_some());
        h.state_mut().confirm = None;
    }
}

/// The art behind drifts: the same screens half a minute apart.
#[test]
#[ignore]
fn drifting() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1600.0, 900.0], 0.033);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    h.state_mut().cfg.bg_dim = 0.2;
    h.state_mut().handle(Action::Right);
    snap(&mut h, &dir, "drift-0");
    for i in 1..3 {
        h.state_mut().calm.time += 24.0;
        snap(&mut h, &dir, &format!("drift-{i}"));
    }
    h.state_mut().handle(Action::Accept);
    snap(&mut h, &dir, "drift-game");
    h.state_mut().handle(Action::Back);
    // Its slider.
    h.state_mut().page = Page::Settings;
    h.state_mut().settings_tab(2);
    h.state_mut().handle(Action::Down);
    h.state_mut().cfg.bg_move = 0.6;
    snap(&mut h, &dir, "drift-slider");
}

/// Depth, the card's flight there and back, and the launch screen (nothing
/// is started under the dry run).
#[test]
#[ignore]
fn stage() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1600.0, 900.0], 0.033);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Off the watcher's line: nothing runs.
    let st: crate::running::Shared = Default::default();
    h.state_mut().running = st.clone();
    let shot = |h: &mut Harness<'static, App>, name: &str| {
        let img = h.render().expect("render");
        if let Some(d) = &dir {
            std::fs::create_dir_all(d).unwrap();
            img.save(d.join(format!("{name}.png"))).unwrap();
        }
    };
    let key = h
        .state()
        .games
        .iter()
        .position(|g| g.installed && g.art.hero.is_some() && g.art.logo.is_some())
        .expect("a game with art");
    for (shape, name) in [(Shape::Portrait, "tall"), (Shape::Landscape, "wide")] {
        h.state_mut().cfg.shape = shape;
        h.state_mut().cfg.festive = crate::config::Festive::Off;
        h.state_mut().home.sel = key;
        settle(&mut h, 30);
        assert!(!h.state().stage_moving(), "at rest");
        h.state_mut().handle(Action::Accept);
        for i in 0..3 {
            settle(&mut h, 1);
            assert!(h.state().cover_away());
            shot(&mut h, &format!("{name}-there-{i}"));
        }
        settle(&mut h, 20);
        assert!(!h.state().stage_moving());
        h.state_mut().handle(Action::Back);
        for i in 0..3 {
            settle(&mut h, 1);
            assert!(h.state().card_away());
            shot(&mut h, &format!("{name}-back-{i}"));
        }
        settle(&mut h, 20);
        assert!(!h.state().stage_moving());
    }
    h.state_mut().handle(Action::Right);
    settle(&mut h, 2);
    shot(&mut h, "turning");
    h.state_mut().handle(Action::Left);
    settle(&mut h, 20);
    // Started: the screen takes what is pressed, B puts it away.
    h.state_mut().handle(Action::Select);
    assert!(h.state().splash_up());
    settle(&mut h, 3);
    shot(&mut h, "launch-0");
    settle(&mut h, 30);
    shot(&mut h, "launch-1");
    h.state_mut().handle(Action::Accept);
    assert!(h.state().splash_up() && h.state().game.is_none());
    h.state_mut().handle(Action::Back);
    assert!(!h.state().splash_up());
    settle(&mut h, 20);
    assert!(h.state().launching.is_some(), "it goes on starting");
    // Something else in front is a game's window, but for Steam's games: that
    // may be Steam itself, till the game has run for a while.
    let k = h.state().games[key].key.clone();
    let away = |h: &mut Harness<'static, App>, n: usize| (0..n).for_each(|_| h.state_mut().stage_tick(false));
    let steams = h.state().games.iter().find(|g| g.key.starts_with("steam:")).map(|g| g.key.clone());
    let steams = steams.expect("a Steam game");
    for (k, running, stays) in [(&steams, false, true), (&steams, true, true)] {
        h.state_mut().launched(k.clone(), String::new());
        settle(&mut h, 30);
        if running {
            h.state().running.lock().unwrap().running.insert(k.clone());
        }
        away(&mut h, 40);
        assert_eq!(h.state().splash_up(), stays, "{k} {running}");
    }
    away(&mut h, 1200);
    assert!(!h.state().splash_up(), "the game is there");
    h.state().running.lock().unwrap().running.clear();
    if !k.starts_with("steam") {
        h.state_mut().launched(k, String::new());
        settle(&mut h, 30);
        away(&mut h, 40);
        assert!(!h.state().splash_up());
    }
    // It ran and is over: the screen goes by itself.
    h.state_mut().launching = None;
    let k = h.state().games[key].key.clone();
    h.state_mut().launched(k, String::new());
    settle(&mut h, 3);
    h.state_mut().launching = None;
    settle(&mut h, 20);
    assert!(!h.state().stage_moving());
}

/// The ribbon goes round: from the first back to the last by one step, by
/// the pad, the wheel and a drag; the cards never jump.
#[test]
#[ignore]
fn goes_round() {
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1600.0, 900.0], 0.033);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    h.state_mut().cfg.festive = crate::config::Festive::Off;
    h.state_mut().games.truncate(9);
    let n = h.state().games.len();
    if n < 5 {
        return;
    }
    settle(&mut h, 20);
    let off = |h: &Harness<'static, App>| h.state().home.pos - h.state().home.sel as f32;
    h.state_mut().handle(Action::Left);
    assert_eq!(h.state().home.sel, n - 1);
    assert!((off(&h) - 1.0).abs() < 0.01, "one step, not all the way");
    settle(&mut h, 2);
    snap(&mut h, &dir, "round-last");
    assert!(!h.state().stage_moving());
    h.state_mut().handle(Action::Right);
    assert_eq!(h.state().home.sel, 0);
    assert!((off(&h) + 1.0).abs() < 0.01);
    snap(&mut h, &dir, "round-first");
    h.state_mut().handle(Action::LeftTrigger);
    assert_eq!(h.state().home.sel, n - 5);
    snap(&mut h, &dir, "round-five");
    // Few: they end where they end.
    h.state_mut().games.truncate(4);
    h.state_mut().home.sel = 0;
    settle(&mut h, 20);
    h.state_mut().handle(Action::Left);
    assert_eq!(h.state().home.sel, 0);
}

/// The living card, what hangs in the air, and the screensaver.
#[test]
#[ignore]
fn living() {
    use crate::config::{Festive, Mood};
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1600.0, 900.0], 0.033);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let shot = |h: &mut Harness<'static, App>, name: &str| {
        let img = h.render().expect("render");
        if let Some(d) = &dir {
            std::fs::create_dir_all(d).unwrap();
            img.save(d.join(format!("{name}.png"))).unwrap();
        }
    };
    h.state_mut().cfg.festive = Festive::Off;
    h.state_mut().cfg.bg_dim = 0.4;
    h.state_mut().cfg.mood = Mood::Off;
    settle(&mut h, 30);
    // The light on its way over the card.
    for _ in 0..1500 {
        h.step();
        if h.state().shining() && h.state().card_life().sheen[0].0 > 0.4 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.state().shining());
    shot(&mut h, "shine");
    h.state_mut().stage.stick = egui::vec2(1.0, -0.6);
    settle(&mut h, 25);
    assert!(!h.state().stage_moving(), "held, it stands still");
    shot(&mut h, "lean");
    h.state_mut().stage.stick = egui::Vec2::ZERO;
    for (m, name) in [
        (Mood::Embers, "embers"),
        (Mood::Dust, "dust"),
        (Mood::Fog, "fog"),
        (Mood::Fireflies, "flies"),
    ] {
        h.state_mut().cfg.mood = m;
        h.state_mut().calm.time += 31.0;
        settle(&mut h, 40);
        assert!(h.state().mood_up());
        shot(&mut h, name);
    }
    h.state_mut().cfg.mood = Mood::Fog;
    h.state_mut().handle(Action::Accept);
    settle(&mut h, 40);
    shot(&mut h, "fog-page");
    h.state_mut().handle(Action::Back);
    settle(&mut h, 10);
    h.state_mut().cfg.mood = Mood::Off;
    settle(&mut h, 40);
    assert!(!h.state().mood_up());
    // Left alone: not before its time; what is pressed only ends it.
    h.state_mut().cfg.saver = 5;
    let long_ago = std::time::Duration::from_secs(299);
    h.state_mut().saver_tick(true, long_ago);
    assert!(!h.state().saver_up());
    h.state_mut().saver_start();
    assert!(h.state().saver_up());
    settle(&mut h, 60);
    assert!(h.state().saver_covers());
    shot(&mut h, "saver-0");
    for i in 1..3 {
        for _ in 0..500 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(33));
            if h.state().saver_n() > i {
                break;
            }
        }
        settle(&mut h, 60);
        shot(&mut h, &format!("saver-{i}"));
    }
    h.state_mut().handle(Action::Accept);
    assert!(h.state().game.is_none() && !h.state().saver_up());
    settle(&mut h, 15);
    assert!(h.state().saver.is_none());
}

/// What someone new meets: the introduction, Home without games, the
/// settings' tabs, a game's menu and its "More…".
#[test]
#[ignore]
fn newcomer() {
    use crate::config::Festive;
    use crate::ui::menu::MenuFor;
    let dir = std::env::var_os("LENTA_SHOT_DIR").map(PathBuf::from);
    let mut h = harness_at([1280.0, 800.0], 0.1);
    for _ in 0..200 {
        h.step();
        if !h.state().scanning {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert!(h.state().welcome.is_none(), "never by itself in a test");
    h.state_mut().cfg.festive = Festive::NewYear;
    h.state_mut().welcome_open();
    for i in 0..4 {
        snap(&mut h, &dir, &format!("w{i}"));
        assert_eq!(h.state().welcome.as_ref().unwrap().step, i);
        if i == 2 {
            // A look chosen there is the ribbon's at once.
            let was = h.state().cfg.shape;
            h.state_mut().handle(Action::Right);
            h.state_mut().handle(Action::Right);
            assert!(h.state().cfg.shape != was);
            snap(&mut h, &dir, "w2-wide");
            h.state_mut().handle(Action::Left);
            h.state_mut().handle(Action::Left);
            assert!(h.state().cfg.shape == was);
        }
        if i == 0 {
            // The mouse's "Next".
            let at = egui::pos2(1110.0, 700.0);
            h.input_mut().events.push(egui::Event::PointerMoved(at));
            h.step();
            for pressed in [true, false] {
                h.input_mut().events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
                h.step();
            }
            continue;
        }
        h.state_mut().handle(Action::Accept);
    }
    assert!(h.state().welcome.is_none() && h.state().page == Page::Home && h.state().game.is_none());
    h.state_mut().go(Page::Settings);
    for i in 0..7 {
        assert_eq!(h.state().set.tab, i);
        snap(&mut h, &dir, &format!("s{i}"));
        h.state_mut().handle(Action::RightTrigger);
    }
    assert_eq!(h.state().set.tab, 0, "round to the first");
    for (p, n) in [(Page::Library, "library"), (Page::Events, "events"), (Page::About, "about")] {
        h.state_mut().go(p);
        snap(&mut h, &dir, n);
    }
    h.state_mut().go(Page::Home);
    if let Some(k) = h.state().games.iter().map(|g| g.key.clone()).find(|k| k.starts_with("own:")) {
        h.state_mut().open_menu(MenuFor::Game(k.clone()), None);
        snap(&mut h, &dir, "menu");
        for _ in 0..20 {
            if h.state().menu.as_ref().is_some_and(|m| m.what == MenuFor::More(k.clone())) {
                break;
            }
            // Down to "More…": only it leads there, so look for it.
            if h.state_mut().menu_at_more() {
                h.state_mut().handle(Action::Accept);
            } else {
                h.state_mut().handle(Action::Down);
            }
        }
        snap(&mut h, &dir, "menu-more");
        assert!(h.state().menu.as_ref().unwrap().what == MenuFor::More(k.clone()));
        h.state_mut().handle(Action::Back);
        assert!(h.state().menu.as_ref().unwrap().what == MenuFor::Game(k));
        h.state_mut().handle(Action::Back);
        assert!(h.state().menu.is_none());
    }
    // No games at all: a way on, not a dead end.
    h.state_mut().games.clear();
    h.state_mut().home.sel = 0;
    snap(&mut h, &dir, "empty");
    for a in [Action::Select, Action::Actions] {
        h.state_mut().handle(a);
    }
    assert!(h.state().menu.is_none());
    h.state_mut().handle(Action::Accept);
    assert!(h.state().modals.files.is_some(), "Add opens the files");
    h.state_mut().modals.files = None;
    h.state_mut().handle(Action::Right);
    h.state_mut().handle(Action::Right);
    h.state_mut().handle(Action::Accept);
    assert!(h.state().page == Page::Settings && h.state().set.tab == crate::ui::settings::GAMES);
}

/// A game added while the lists were being read shows all the same (the
/// first look had passed its place before it was there).
#[test]
#[ignore]
fn added_during_a_scan() {
    let tmp = std::env::temp_dir().join(format!("lenta-added-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join("data")).unwrap();
    let exe = tmp.join("Added Game.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    unsafe { std::env::set_var("LENTA_DATA", tmp.join("data")) };
    let mut h = harness([1600.0, 900.0]);
    let wait = |h: &mut Harness<'static, App>| {
        for _ in 0..400 {
            h.step();
            if !h.state().scanning {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        panic!("still looking");
    };
    wait(&mut h);
    let there = |h: &Harness<'static, App>| h.state().games.iter().any(|g| g.title == "Added Game");
    h.state_mut().rescan();
    // It has read the programs by now; nothing of it is taken yet.
    std::thread::sleep(std::time::Duration::from_secs(3));
    let mut s = crate::progs::Store::default();
    s.add_program(crate::progs::Program { title: "Added Game".into(), exe, prefix: tmp.join("pfx"), ..Default::default() });
    std::fs::write(tmp.join("data/programs.json"), serde_json::to_vec(&s).unwrap()).unwrap();
    assert!(h.state().scanning && !there(&h));
    h.state_mut().rescan();
    wait(&mut h);
    assert!(there(&h), "not in the list");
    std::fs::remove_dir_all(tmp).unwrap();
}
