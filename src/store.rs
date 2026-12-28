//! A Steam game's store page (description, developer, genres, screenshots)
//! from the store's appdetails API, kept in the base (base.rs); and its achievements
//! read from Steam's local cache. Both loaded off the UI thread.

use std::collections::HashMap;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use serde_json::Value;

use crate::game::{Art, Game};
use crate::sources::steam::{self, Achievement};
use crate::sources::{emu, web};

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub short: String,
    pub about: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub released: Option<String>,
    pub metacritic: Option<i64>,
    /// (thumbnail, full size).
    pub shots: Vec<(Art, Art)>,
}

pub enum State<T> {
    Loading,
    Ready(T),
    Failed,
}

enum Msg {
    Details(u32, Option<Details>),
    Ach(String, Option<Vec<Achievement>>),
    Tally(String, crate::trophy::Tally),
}

pub struct Store {
    ctx: egui::Context,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    details: HashMap<u32, State<Details>>,
    /// By game key: the same store id may be two games with two saves.
    ach: HashMap<String, State<Vec<Achievement>>>,
    /// Each game's grade as last counted, kept on disk.
    trophies: HashMap<String, crate::trophy::Tally>,
    /// Being counted on the trophies thread.
    counting: std::collections::HashSet<String>,
}

/// What a game's achievements are read from.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Want {
    steam_id: Option<u32>,
    /// An own program with a known id: its save may have shown up since
    /// the scan, and with none yet the list is shown unearned.
    own_id: Option<u32>,
    emu: Option<emu::Save>,
    prefix: Option<std::path::PathBuf>,
    dir: Option<std::path::PathBuf>,
}

impl Want {
    pub fn of(g: &Game) -> Want {
        Want {
            steam_id: g.steam_appid,
            own_id: (g.source == crate::game::Source::Own)
                .then_some(g.store_appid)
                .flatten(),
            emu: g.emu.clone(),
            prefix: g.prefix.clone(),
            dir: g.install_dir.clone(),
        }
    }

    pub fn any(&self) -> bool {
        self.steam_id.is_some() || self.own_id.is_some() || self.emu.is_some()
    }

    /// The list, with how rare each one is when `rarity` (Steam's own
    /// games ask the store for it).
    pub fn load(self, rarity: bool) -> Option<Vec<Achievement>> {
        let lang = crate::i18n::steam_lang();
        let own_id = self.own_id;
        let emu = self
            .emu
            .or_else(|| emu::save_of(self.prefix.as_deref()?, self.dir.as_deref(), own_id?));
        match (self.steam_id, emu) {
            (Some(id), _) => steam::achievements(id, lang).map(|mut l| {
                if !rarity {
                    return l;
                }
                // How rare each is, when the store answers.
                if let Some(all) = web::achievement_list(id, lang) {
                    let pct: HashMap<&str, f32> = all
                        .iter()
                        .filter_map(|a| Some((a.id.as_str(), a.percent?)))
                        .collect();
                    for a in &mut l {
                        a.percent = pct.get(a.id.as_str()).copied();
                    }
                }
                l
            }),
            (None, Some(save)) => web::achievement_list(save.appid, lang).map(|mut l| {
                let got = emu::unlocked(&save.file);
                let lower: HashMap<String, u64> =
                    got.iter().map(|(k, v)| (k.to_lowercase(), *v)).collect();
                for a in &mut l {
                    a.unlocked = got
                        .get(&a.id)
                        .or_else(|| lower.get(&a.id.to_lowercase()))
                        .copied();
                }
                crate::hub::mix(save.appid, &mut l);
                l
            }),
            (None, None) => own_id.and_then(|id| {
                web::achievement_list(id, lang).map(|mut l| {
                    crate::hub::mix(id, &mut l);
                    l
                })
            }),
        }
    }
}

const FRESH: Duration = Duration::from_secs(7 * 86400);

impl Store {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Store {
            ctx,
            tx,
            rx,
            details: HashMap::new(),
            ach: HashMap::new(),
            trophies: crate::trophy::load(),
            counting: Default::default(),
        }
    }

    pub fn pump(&mut self) {
        let mut changed = false;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Details(id, d) => {
                    self.details
                        .insert(id, d.map_or(State::Failed, State::Ready));
                }
                Msg::Ach(id, a) => {
                    if let Some(l) = &a {
                        let t = crate::trophy::Tally::of(l);
                        if self.trophies.get(&id) != Some(&t) {
                            self.trophies.insert(id.clone(), t);
                            changed = true;
                        }
                    }
                    self.ach.insert(id, a.map_or(State::Failed, State::Ready));
                }
                Msg::Tally(id, t) => {
                    self.counting.remove(&id);
                    if self.trophies.get(&id) != Some(&t) {
                        self.trophies.insert(id, t);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            crate::trophy::save(&self.trophies);
        }
    }

    pub fn details(&mut self, appid: u32) -> &State<Details> {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.details.entry(appid).or_insert_with(|| {
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Details(appid, fetch(appid, crate::i18n::steam_lang())));
                ctx.request_repaint();
            });
            State::Loading
        })
    }

    /// A game's achievements: Steam's own record for a Steam game, an
    /// emulator's save matched to the store's list for one from elsewhere.
    pub fn achievements(&mut self, g: &Game) -> &State<Vec<Achievement>> {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let (key, want) = (g.key.clone(), Want::of(g));
        self.ach.entry(g.key.clone()).or_insert_with(|| {
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Ach(key, want.load(true)));
                ctx.request_repaint();
            });
            State::Loading
        })
    }

    /// Reads a game's achievements (on a thread of the caller's), with
    /// how rare each is when asked; None for a game that has none.
    pub fn loader(
        &self,
        g: &Game,
    ) -> Option<impl FnOnce(bool) -> Option<Vec<Achievement>> + Send + 'static> {
        let want = Want::of(g);
        want.any().then_some(move |rarity| want.load(rarity))
    }

    pub fn trophies(&self) -> &HashMap<String, crate::trophy::Tally> {
        &self.trophies
    }

    /// Tallies read elsewhere (the hall reads every game).
    pub fn set_tallies(&mut self, all: Vec<(String, crate::trophy::Tally)>) {
        let mut changed = false;
        for (key, t) in all {
            if self.trophies.get(&key) != Some(&t) {
                self.trophies.insert(key, t);
                changed = true;
            }
        }
        if changed {
            crate::trophy::save(&self.trophies);
        }
    }

    /// Count this game again (it earned something while playing).
    pub fn recount(&mut self, g: &Game) {
        self.trophies.remove(&g.key);
        self.count_trophies(std::slice::from_ref(g));
    }

    /// A game's grade as last counted (cards show it).
    pub fn tally(&self, key: &str) -> Option<crate::trophy::Tally> {
        self.trophies.get(key).copied().filter(|t| t.total > 0)
    }

    /// Count the installed games not counted yet, one after another on a
    /// thread of its own (Steam's are read from its files, without the
    /// rarity the store would tell).
    pub fn count_trophies(&mut self, games: &[Game]) {
        let todo: Vec<(String, Want)> = games
            .iter()
            .filter(|g| g.installed && !self.trophies.contains_key(&g.key))
            .filter(|g| !self.counting.contains(&g.key))
            .map(|g| (g.key.clone(), Want::of(g)))
            .filter(|(_, w)| w.any())
            .collect();
        if todo.is_empty() {
            return;
        }
        self.counting.extend(todo.iter().map(|(k, _)| k.clone()));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let _ = std::thread::Builder::new()
            .name("lenta-trophies".into())
            .spawn(move || {
                for (key, want) in todo {
                    let list = want.load(false);
                    let t = list
                        .as_deref()
                        .map(crate::trophy::Tally::of)
                        .unwrap_or_default();
                    let _ = tx.send(Msg::Tally(key, t));
                }
                ctx.request_repaint();
            });
    }

    /// Forget what was loaded (after a rescan: play time and achievements
    /// may have moved on).
    pub fn forget_achievements(&mut self) {
        self.ach.retain(|_, s| matches!(s, State::Loading));
    }

    /// Forget one game's achievements (it earned one).
    pub fn forget_achievements_of(&mut self, key: &str) {
        if !matches!(self.ach.get(key), Some(State::Loading)) {
            self.ach.remove(key);
        }
    }

    /// Forget everything (the language changed).
    pub fn clear(&mut self) {
        self.details.retain(|_, s| matches!(s, State::Loading));
        self.forget_achievements();
    }
}

/// From the base at once; the network is waited for only the first time.
fn fetch(appid: u32, lang: &str) -> Option<Details> {
    parse(appid, &text(appid, lang)?)
}

fn text(appid: u32, lang: &str) -> Option<Vec<u8>> {
    crate::base::text(
        crate::base::info_file(appid, lang),
        &crate::net::cache_dir().join(format!("store/{appid}-{lang}.json")),
        &crate::base::info_url(appid, lang),
        appid,
        FRESH,
        |id, b| parse(id, b).is_some(),
    )
}

/// Have the store's page of a game in the base. False: it can't be had.
pub fn keep_info(appid: u32, lang: &str) -> bool {
    text(appid, lang).is_some()
}

fn parse(appid: u32, body: &[u8]) -> Option<Details> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let app = v.get(appid.to_string())?;
    if app.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let d = app.get("data")?;
    let s = |k: &str| {
        d.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let list = |k: &str| {
        d.get(k)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(Details {
        short: html_to_text(&s("short_description")),
        about: html_to_text(&{
            let a = s("about_the_game");
            if a.trim().is_empty() {
                s("detailed_description")
            } else {
                a
            }
        }),
        developers: list("developers"),
        publishers: list("publishers"),
        genres: d
            .get("genres")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|g| g.get("description")?.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        released: d
            .pointer("/release_date/date")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        metacritic: d.pointer("/metacritic/score").and_then(Value::as_i64),
        shots: d
            .get("screenshots")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        Some((
                            Art::Url(x.get("path_thumbnail")?.as_str()?.to_string()),
                            Art::Url(x.get("path_full")?.as_str()?.to_string()),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// Store HTML as plain text: paragraphs, line breaks and list bullets kept.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[i + 1..i + j].trim().to_lowercase();
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        match name {
            "br" => out.push('\n'),
            "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "ul" | "ol" => {
                if !out.ends_with("\n\n") {
                    out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
                }
            }
            "li" if !tag.starts_with('/') => out.push_str("\n• "),
            _ => {}
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    let text = decode_entities(&out);
    // Tidy: no trailing spaces, at most one blank line in a row.
    let mut tidy = String::new();
    let mut blank = 0;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() {
            blank += 1;
            if blank == 1 && !tidy.is_empty() {
                tidy.push('\n');
            }
        } else {
            blank = 0;
            tidy.push_str(l);
            tidy.push('\n');
        }
    }
    tidy.trim().to_string()
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let ent = &tail[1..e];
            let c = match ent {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" | "#39" => '\'',
                "nbsp" => ' ',
                "mdash" => '—',
                "ndash" => '–',
                "laquo" => '«',
                "raquo" => '»',
                "hellip" => '…',
                "trade" => '™',
                "reg" => '®',
                "copy" => '©',
                _ if ent.starts_with("#x") => {
                    char::from_u32(u32::from_str_radix(&ent[2..], 16).ok()?)?
                }
                _ if ent.starts_with('#') => char::from_u32(ent[1..].parse().ok()?)?,
                _ => return None,
            };
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html() {
        let t = html_to_text(
            "<h2>Story</h2><p>One &amp; two<br>three</p><ul><li>a</li><li>b</li></ul><img src=\"x\">",
        );
        assert_eq!(t, "Story\n\nOne & two\nthree\n\n• a\n• b");
    }
}
