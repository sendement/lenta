//! lenta-mods: a mod manager as a lenta module.
//!
//! A game's tab: mods put in by it (on, off, away; conflicts), mods found
//! in the game (UE4SS mods, paks: on and off), adding one from an archive
//! (Downloads, any file). Its own page says how mods are kept.
//!
//! `lenta-mods` answers lenta's questions (one JSON line in, one out);
//! `lenta-mods work <job>` does a job's work on its own.

mod layout;
mod store;
mod work;

use std::io::BufRead;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use layout::Layout;
use store::{Game, data, dry};
use work::Job;

struct Q {
    op: String,
    page: String,
    id: String,
    value: Value,
    game: Value,
    ru: bool,
}

fn t(ru: bool, en: &str, r: &str) -> String {
    if ru { r.to_string() } else { en.to_string() }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("work") => {
            if let Some(id) = args.get(2) {
                work::run(id);
            }
            return;
        }
        _ => {}
    }
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let ru = match s("lang").as_str() {
        "" => std::env::var("LENTA_LANG").is_ok_and(|l| l == "ru"),
        l => l == "ru",
    };
    let q = Q {
        op: s("op"),
        page: s("page"),
        id: s("id"),
        value: v.get("value").cloned().unwrap_or(Value::Null),
        game: v.get("game").cloned().unwrap_or(Value::Null),
        ru,
    };
    let out = answer(&q);
    println!("{out}");
}

/// Nexus Mods was here until 0.11.0: its key and the "Mod Manager Download"
/// handler go. Archives it downloaded stay in `downloads()`.
fn forget_nexus() {
    if dry() {
        return;
    }
    let _ = std::fs::remove_file(data().join("nexus.json"));
    if let Some(p) = dirs::data_dir().map(|d| d.join("applications/lenta-nxm.desktop"))
        && std::fs::read_to_string(&p).is_ok_and(|s| s.contains("lenta-mods"))
    {
        let _ = std::fs::remove_file(&p);
    }
}

/// Where older versions put what they downloaded.
fn downloads() -> PathBuf {
    data().join("downloads")
}

fn answer(q: &Q) -> Value {
    forget_nexus();
    if q.game.is_object() {
        return game_answer(q);
    }
    main_answer(q.ru)
}

// ------------------------------------------------------------ own page

fn main_answer(ru: bool) -> Value {
    json!({"title": t(ru, "Mods", "Моды"), "items": [{"type": "text", "text": t(ru,
        "Mods are put in from a game's Mods tab. They're kept in the module's folder and linked into the game, so turning them off brings the game's own files back.",
        "Моды ставятся на вкладке «Моды» игры. Они хранятся в папке модуля и подключаются к игре ссылками, так что выключение возвращает игре её собственные файлы.")}]})
}

// ------------------------------------------------------------ game tab

struct Ctx {
    key: String,
    root: PathBuf,
}

fn game_answer(q: &Q) -> Value {
    let ru = q.ru;
    let gs = |k: &str| {
        q.game
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let c = Ctx {
        key: gs("key"),
        root: PathBuf::from(gs("install_dir")),
    };
    if c.root.as_os_str().is_empty() || !c.root.is_dir() {
        return json!({"title": t(ru, "Mods", "Моды"), "items": [
            {"type": "text", "text": t(ru, "The game's folder isn't known.", "Папка игры неизвестна.")}]});
    }
    let l = Layout::detect(&c.root);
    let mut g = Game::load(&c.key, &c.root);
    if let Some(r) = act(q, &c, &l, &mut g) {
        return r;
    }
    let page = q.page.as_str();
    if page == "add" {
        return add_page(&g, ru);
    }
    if let Some(id) = page.strip_prefix("mod:") {
        return mod_page(&g, id, ru);
    }
    main_page(&c, &l, &g, ru)
}

/// Doing what was asked; an answer when it's not just the page again.
fn act(q: &Q, c: &Ctx, l: &Layout, g: &mut Game) -> Option<Value> {
    let ru = q.ru;
    let id = q.id.as_str();
    let toast = |r: Result<(), String>, ok: String| {
        Some(json!({"toast": match r { Ok(()) => ok, Err(e) => e }}))
    };
    match q.op.as_str() {
        "set" => {
            let on = q.value.as_bool().unwrap_or(false);
            if let Some(m) = id.strip_prefix("m:") {
                return toast(
                    g.set_enabled(m, on),
                    if on {
                        t(ru, "On", "Включён")
                    } else {
                        t(ru, "Off", "Выключен")
                    },
                );
            }
            if let Some(f) = id.strip_prefix("f:") {
                return toast(
                    g.set_found(l, f, on),
                    if on {
                        t(ru, "On", "Включён")
                    } else {
                        t(ru, "Off", "Выключен")
                    },
                );
            }
            if id == "pick" {
                let p = PathBuf::from(q.value.as_str().unwrap_or_default());
                return Some(install(c, &p, ru));
            }
            None
        }
        "press" => {
            if let Some(path) = id.strip_prefix("file:") {
                return Some(install(c, Path::new(path), ru));
            }
            if let Some(rest) = id.strip_prefix("opt:") {
                let (jid, i) = rest.rsplit_once(':')?;
                let mut j = Job::load(jid)?;
                j.chosen = i.parse().ok();
                j.status = "running".into();
                j.save();
                let _ = work::spawn(&j.id);
                return Some(json!({}));
            }
            if let Some(jid) = id.strip_prefix("dismiss:") {
                Job::load(jid)?.forget();
                return Some(json!({}));
            }
            if let Some(m) = id.strip_prefix("remove:") {
                let r = g.remove(m);
                return Some(match r {
                    Ok(()) => json!({"toast": t(ru, "Removed", "Удалён"), "back": true}),
                    Err(e) => json!({"toast": e}),
                });
            }
            None
        }
        _ => None,
    }
}

fn install(c: &Ctx, p: &Path, ru: bool) -> Value {
    if !p.is_file() {
        return json!({"toast": t(ru, "No such file", "Файла нет")});
    }
    match work::start_install(&c.key, &c.root, p) {
        Ok(_) => json!({"toast": t(ru, "Installing…", "Установка…"), "back": true}),
        Err(e) => json!({"toast": e}),
    }
}

fn main_page(c: &Ctx, l: &Layout, g: &Game, ru: bool) -> Value {
    let mut items = Vec::new();
    let jobs: Vec<Job> = Job::all()
        .into_iter()
        .filter(|j| j.kind == "install" && j.game == c.key)
        .collect();
    let mut busy = false;
    for j in &jobs {
        match j.status.as_str() {
            "running" => {
                busy = true;
                items.push(json!({"type": "progress", "label": format!("{} {}", t(ru, "Installing", "Установка"), j.name),
                    "value": j.progress, "hint": format!("{}%", (j.progress * 100.0) as u32)}));
            }
            "choose" => {
                items.push(json!({"type": "header", "text": format!("{} «{}»", t(ru, "Which variant of", "Какой вариант"), j.name)}));
                for (i, o) in j.options.iter().enumerate() {
                    items.push(json!({"type": "button", "id": format!("opt:{}:{i}", j.id), "label": o, "text": t(ru, "Install", "Поставить")}));
                }
                items.push(json!({"type": "button", "id": format!("dismiss:{}", j.id), "label": t(ru, "None of them", "Никакой"), "text": t(ru, "Cancel", "Отмена")}));
            }
            "error" => {
                items.push(json!({"type": "button", "id": format!("dismiss:{}", j.id),
                    "label": format!("{} {}", t(ru, "Couldn't install", "Не установился"), j.name),
                    "hint": j.message, "text": "OK"}));
            }
            _ => {
                items.push(json!({"type": "button", "id": format!("dismiss:{}", j.id),
                    "label": format!("{} {}", t(ru, "Installed", "Установлен"), j.message), "text": "OK"}));
            }
        }
    }
    let kind = l.kind_name();
    let what = match (kind, l.ue4ss_mods.is_some(), l.bepinex) {
        ("Unreal", true, _) => t(
            ru,
            "Unreal Engine with UE4SS: paks and Lua/C++ mods",
            "Unreal Engine с UE4SS: pak-моды и Lua/C++ моды",
        ),
        ("Unreal", false, _) => t(
            ru,
            "Unreal Engine: pak mods (UE4SS isn't in: its archive installs like a mod)",
            "Unreal Engine: pak-моды (UE4SS нет: его архив ставится как мод)",
        ),
        ("Unity", _, true) => t(ru, "Unity with BepInEx", "Unity с BepInEx"),
        ("Unity", _, false) => t(
            ru,
            "Unity (BepInEx isn't in: its archive installs like a mod)",
            "Unity (BepInEx нет: его архив ставится как мод)",
        ),
        _ => t(
            ru,
            "Archives laid out like the game go in as they are",
            "Архивы, разложенные как игра, ставятся как есть",
        ),
    };
    items.push(json!({"type": "link", "page": "add", "label": t(ru, "Add a mod", "Добавить мод"), "hint": what}));
    if !g.mods.is_empty() {
        let on = g.mods.iter().filter(|m| m.enabled).count();
        items.push(json!({"type": "header", "text": format!("{} · {on}/{}", t(ru, "Installed by Lenta", "Установлены Лентой"), g.mods.len())}));
        let conf = g.conflicts();
        for m in &g.mods {
            let clash = conf.values().any(|ids| ids.contains(&m.id));
            let mut hint = vec![m.kind.clone()];
            if !m.version.is_empty() {
                hint.push(m.version.clone());
            }
            if clash {
                hint.push(t(
                    ru,
                    "⚠ shares files with another",
                    "⚠ пересекается с другим",
                ));
            }
            items.push(json!({"type": "toggle", "id": format!("m:{}", m.id), "label": m.name, "value": m.enabled, "hint": hint.join(" · ")}));
        }
        items.push(json!({"type": "header", "text": t(ru, "Each one", "Подробнее")}));
        for m in &g.mods {
            items.push(
                json!({"type": "link", "page": format!("mod:{}", m.id), "label": m.name,
                "value": if m.enabled { t(ru, "on", "вкл") } else { t(ru, "off", "выкл") }}),
            );
        }
    }
    let found = g.found(l);
    if !found.is_empty() {
        items.push(json!({"type": "header", "text": t(ru, "Found in the game", "Найдены в игре")}));
        for f in found {
            items.push(json!({"type": "toggle", "id": format!("f:{}", f.id), "label": f.name, "value": f.enabled, "hint": f.kind}));
        }
    }
    if dry() {
        items.push(json!({"type": "text", "text": t(ru, "Dry run: the game's files aren't changed.", "Пробный запуск: файлы игры не меняются.")}));
    }
    let mut out = json!({"title": t(ru, "Mods", "Моды"), "items": items});
    if busy {
        out["refresh"] = json!(800);
    }
    out
}

/// Archives in Downloads, newest first.
fn archives() -> Vec<(PathBuf, u64)> {
    let mut v = Vec::new();
    for d in [dirs::download_dir(), Some(downloads())]
        .into_iter()
        .flatten()
    {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let n = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if (n.ends_with(".zip") || n.ends_with(".7z") || n.ends_with(".rar")) && p.is_file() {
                let t = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                v.push((p, t));
            }
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    v.dedup_by(|a, b| a.0 == b.0);
    v
}

fn add_page(g: &Game, ru: bool) -> Value {
    let mut items = vec![json!({
        "type": "file", "id": "pick", "label": t(ru, "Choose an archive…", "Выбрать архив…"),
        "exts": [".zip", ".7z", ".rar"],
        "hint": t(ru, "zip, 7z or rar; where it goes is worked out from what's inside", "zip, 7z или rar; куда ставить, Лента поймёт по содержимому"),
    })];
    let have: Vec<String> = g.mods.iter().map(|m| m.archive.clone()).collect();
    let list = archives();
    if !list.is_empty() {
        items.push(json!({"type": "header", "text": t(ru, "In Downloads", "В «Загрузках»")}));
        for (p, _) in list.into_iter().take(40) {
            let file = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let (name, version) = layout::parse_name(&file);
            let done = have.contains(&file);
            items.push(json!({"type": "button", "id": format!("file:{}", p.display()), "label": name,
                "hint": format!("{}{}", if version.is_empty() { String::new() } else { format!("{version} · ") }, file),
                "text": if done { t(ru, "Again", "Заново") } else { t(ru, "Install", "Поставить") }}));
        }
    }
    json!({"title": t(ru, "Add a mod", "Добавить мод"), "items": items})
}

fn mod_page(g: &Game, id: &str, ru: bool) -> Value {
    let Some(m) = g.get(id) else {
        return json!({"back": true});
    };
    let mut items = vec![
        json!({"type": "toggle", "id": format!("m:{}", m.id), "label": t(ru, "On", "Включён"), "value": m.enabled}),
        json!({"type": "info", "label": t(ru, "Kind", "Вид"), "value": m.kind}),
    ];
    if !m.version.is_empty() {
        items
            .push(json!({"type": "info", "label": t(ru, "Version", "Версия"), "value": m.version}));
    }
    items.push(json!({"type": "info", "label": t(ru, "From", "Из"), "value": m.archive}));
    items.push(json!({"type": "header", "text": format!("{} · {}", t(ru, "Files", "Файлы"), m.files.len())}));
    let shown: Vec<&String> = m.files.iter().take(24).collect();
    items.push(json!({"type": "text", "text": shown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n")}));
    items.push(json!({"type": "button", "id": format!("remove:{}", m.id), "label": t(ru, "Remove the mod", "Удалить мод"),
        "text": t(ru, "Remove", "Удалить"), "danger": true,
        "hint": t(ru, "Its files leave the game; the game's own come back", "Его файлы уйдут из игры, собственные файлы игры вернутся")}));
    json!({"title": m.name, "items": items})
}
