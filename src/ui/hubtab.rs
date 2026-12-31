//! The library's Hub tab: the games that lie in the hub (src/shelf.rs) as
//! cards, one for a game however many devices put it there.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::game::{Arts, Game, Source};
use crate::hub;
use crate::i18n::tr;
use crate::maint::human;
use crate::shelf::{self, Copy};
use crate::ui::choose::Row;
use crate::ui::library::Shelf;

/// Looked at again so often while the hub's folder is away.
const AWAY: Duration = Duration::from_secs(3);
/// Not drawn for so long: the library is opened anew.
const LEFT: Duration = Duration::from_secs(2);

/// A game in the hub.
pub struct Entry {
    pub id: String,
    /// The newest first.
    pub copies: Vec<Copy>,
    /// Its card: a game of the library, or made up from the hub's note.
    pub card: Game,
    /// The own game installed here (its key).
    pub here: Option<String>,
}

impl Entry {
    pub fn bytes(&self) -> u64 {
        self.copies.iter().map(|c| c.bytes).sum()
    }

    /// One of the copies can be taken.
    pub fn whole(&self) -> bool {
        self.copies.iter().any(|c| c.whole)
    }
}

#[derive(Default)]
pub struct HubTab {
    /// None: not looked yet.
    pub list: Option<Result<Vec<Entry>, String>>,
    /// The disk's free bytes.
    pub free: Option<u64>,
    going: bool,
    /// Changed while it was being looked at: once more.
    again: bool,
    looked: Option<Instant>,
    drawn: Option<Instant>,
}

/// One entry for a game, by its name; a game's copies newest first.
fn by_game(copies: Vec<Copy>) -> Vec<(String, Vec<Copy>)> {
    let mut m: BTreeMap<String, Vec<Copy>> = BTreeMap::new();
    for c in copies {
        m.entry(hub::game_id(None, &c.title)).or_default().push(c);
    }
    let mut v: Vec<_> = m.into_iter().collect();
    for (_, l) in &mut v {
        l.sort_by_key(|c| std::cmp::Reverse(c.time));
    }
    v.sort_by_key(|(_, l)| l[0].title.to_lowercase());
    v
}

/// A card for a game this device doesn't know.
fn made_up(id: &str, c: &Copy) -> Game {
    Game {
        dl: None,
        key: format!("hub:{id}"),
        title: c.title.clone(),
        source: Source::Own,
        sub: None,
        art: Arts::default(),
        playtime_min: None,
        last_played: None,
        steam_appid: None,
        store_appid: c.recipe.steam_id,
        emu: None,
        prefix: None,
        installed: false,
        compat_id: None,
        install_dir: None,
        launch: Vec::new(),
    }
}

impl App {
    /// The own game installed here that a hub's one is.
    pub(super) fn hub_here(&self, id: &str) -> Option<String> {
        self.games
            .iter()
            .find(|g| g.source == Source::Own && g.installed && hub::game_id(None, &g.title) == id)
            .map(|g| g.key.clone())
    }

    /// Its look: the library's own (any launcher's), else what was found
    /// for it before.
    fn hub_card(&self, id: &str, c: &Copy) -> Game {
        let known = |g: &&Game| hub::game_id(None, &g.title) == id && (g.art.portrait.is_some() || g.art.landscape.is_some());
        let all = || self.games.iter().chain(&self.steam.more).filter(known);
        if let Some(g) = all().find(|g| g.source == Source::Own).or_else(|| all().next()) {
            return g.clone();
        }
        match &self.hubtab.list {
            Some(Ok(l)) => l.iter().find(|e| e.id == id).map(|e| e.card.clone()),
            _ => None,
        }
        .unwrap_or_else(|| made_up(id, c))
    }

    /// Look at what is there, on a thread: the drive may have to wake up.
    pub fn hub_look(&mut self) {
        if !hub::active() {
            self.hubtab.list = None;
            return;
        }
        if self.hubtab.going {
            self.hubtab.again = true;
            return;
        }
        self.hubtab.going = true;
        self.saves_job(
            || (shelf::list(), crate::steamlib::space(&hub::local().folder).map(|s| s.0)),
            |app, (r, free)| {
                app.hubtab.going = false;
                app.hubtab.looked = Some(Instant::now());
                app.hubtab.free = free;
                let list = r.map(|l| {
                    by_game(l)
                        .into_iter()
                        .map(|(id, copies)| Entry {
                            card: app.hub_card(&id, &copies[0]),
                            here: app.hub_here(&id),
                            copies,
                            id,
                        })
                        .collect::<Vec<_>>()
                });
                app.hubtab.list = Some(list);
                if std::mem::take(&mut app.hubtab.again) {
                    app.hub_look();
                } else {
                    app.hub_art();
                }
            },
        );
    }

    /// Covers for those the library doesn't have.
    fn hub_art(&self) {
        let Some(Ok(l)) = &self.hubtab.list else { return };
        let mut bare: Vec<Game> = l
            .iter()
            .map(|e| &e.card)
            .filter(|g| g.key.starts_with("hub:") && g.art.portrait.is_none() && g.art.landscape.is_none())
            .cloned()
            .collect();
        if bare.is_empty() {
            return;
        }
        self.saves_job(
            move || {
                crate::sources::web::enrich(&mut bare);
                bare
            },
            |app, found| {
                let Some(Ok(l)) = &mut app.hubtab.list else { return };
                for g in found {
                    if let Some(e) = l.iter_mut().find(|e| e.card.key == g.key) {
                        e.card = g;
                    }
                }
            },
        );
    }

    /// Every frame of the library: looked at as it is opened, and again and
    /// again while the folder is away.
    pub(super) fn hub_watch(&mut self, shown: bool) {
        let now = Instant::now();
        let anew = self.hubtab.drawn.replace(now).is_none_or(|t| now - t > LEFT);
        let away = shown && matches!(self.hubtab.list, Some(Err(_)));
        if away {
            self.ctx.request_repaint_after(AWAY);
        }
        let due = away && self.hubtab.looked.is_none_or(|t| now - t >= AWAY);
        if (anew || self.hubtab.list.is_none() || due) && !self.hubtab.going {
            self.hub_look();
        }
    }

    /// Those a shelf of the tab shows.
    pub(super) fn hub_entries(&self, shelf: Shelf) -> Vec<&Entry> {
        let Some(Ok(l)) = &self.hubtab.list else { return Vec::new() };
        l.iter()
            .filter(|e| match shelf {
                Shelf::HubAway => e.here.is_none(),
                Shelf::HubHere => e.here.is_some(),
                _ => true,
            })
            .collect()
    }

    fn hub_entry(&self, id: &str) -> Option<&Entry> {
        self.hub_entries(Shelf::HubAll).into_iter().find(|e| e.id == id)
    }

    /// A card pressed: what can be done with it. `play`: that at once, when
    /// the game is here.
    pub(super) fn hub_open(&mut self, id: &str, play: bool) {
        let Some(e) = self.hub_entry(id) else { return };
        match e.here.clone() {
            Some(k) if play => self.play(&k),
            _ => self.shelf_open(e.copies.clone()),
        }
    }

    /// The tab's first tile: which game to put there.
    pub(super) fn hub_put(&mut self) {
        let mut list: Vec<(String, String, String)> = self
            .games
            .iter()
            .filter(|g| g.installed && self.can_shelf(&g.key))
            .map(|g| {
                let there = self.hub_entry(&hub::game_id(None, &g.title));
                let sub = there.map_or_else(|| g.source.name().to_string(), |e| format!("{}  ·  {}", tr("gh_there"), human(e.bytes())));
                (g.key.clone(), g.title.clone(), sub)
            })
            .collect();
        if list.is_empty() {
            self.toast(tr("hb_nothing"));
            return;
        }
        list.sort_by_key(|(_, t, _)| t.to_lowercase());
        let rows = list.iter().map(|(_, t, s)| Row::new(t.clone(), s.clone())).collect();
        self.choose(tr("hb_put_q"), tr("hb_put_note"), rows, move |app, i| {
            if let Some((k, _, _)) = list.get(i) {
                app.shelf_menu(k);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_card_for_a_game() {
        let c = |title: &str, device: &str, time, whole| Copy {
            title: title.into(),
            device: device.into(),
            time,
            whole,
            bytes: 10,
            ..Default::default()
        };
        let v = by_game(vec![
            c("Zeta", "a", 1, true),
            c("Dark Souls™: Remastered", "a", 5, false),
            c("DARK SOULS: REMASTERED", "b", 9, true),
        ]);
        let ids: Vec<_> = v.iter().map(|(_, l)| l.len()).collect();
        assert_eq!(ids, [2, 1]);
        // The newest first.
        assert_eq!(v[0].1[0].device, "b");
        let e = Entry { id: v[0].0.clone(), card: made_up("x", &v[0].1[0]), copies: v[0].1.clone(), here: None };
        assert_eq!(e.bytes(), 20);
        assert!(e.whole());
    }
}
