//! Whole games to the hub and from it (src/shelf.rs): the game's menu, the
//! Own tab's tile, and Play on a game whose files aren't here.

use crate::app::App;
use crate::game::{Game, Source};
use crate::i18n::tr;
use crate::maint::human;
use crate::progs::Store;
use crate::relocate;
use crate::shelf::{self, Copy};
use crate::ui::choose::Row;

fn row(c: &Copy) -> Row {
    let part = match (c.whole, &c.pack) {
        (false, _) => format!("  ·  {}", tr("gh_part")),
        (_, Some(_)) => format!("  ·  {}", tr("gh_packed")),
        _ => String::new(),
    };
    Row::new(
        c.title.clone(),
        format!("{}  ·  {}  ·  {}{part}", human(c.bytes), c.device_name, crate::game::date_time(c.time)),
    )
}

impl App {
    pub fn can_shelf(&self, key: &str) -> bool {
        self.game_by_key(key).is_some_and(|g| g.source == Source::Own) || self.can_port(key)
    }

    /// No hub yet: its folder is chosen first.
    fn shelf_no_hub(&mut self) -> bool {
        let none = !crate::hub::active();
        if none {
            self.toast(tr("gh_no_hub"));
            self.hub_menu();
        }
        none
    }

    /// The game menu's "In the hub".
    pub fn shelf_menu(&mut self, key: &str) {
        if self.shelf_no_hub() {
            return;
        }
        if self.can_port(key) {
            // Lenta's first: its recipe goes with it.
            self.port_menu(key, Some(crate::ui::port::Next::Hub));
            return;
        }
        let Some(g) = self.game_by_key(key).cloned() else { return };
        let title = g.title.clone();
        self.saves_job(move || shelf::of(&title), move |app, list| {
            if g.installed {
                app.shelf_give_menu(g, list);
            } else if list.is_empty() {
                app.toast(tr("gh_none"));
            } else {
                app.shelf_open(list);
            }
        });
    }

    /// Play on an own game whose program is gone: from the hub when it is
    /// there, else its settings.
    pub(crate) fn shelf_or_settings(&mut self, key: &str) {
        let Some(title) = self.game_by_key(key).map(|g| g.title.clone()) else { return };
        let key = key.to_string();
        let ask = crate::hub::active();
        self.saves_job(move || if ask { shelf::of(&title) } else { Vec::new() }, move |app, list| {
            if list.is_empty() {
                app.toast(tr("pg_exe_missing"));
                app.program_settings(&key);
            } else {
                app.shelf_open(list);
            }
        });
    }

    pub(crate) fn shelf_give_menu(&mut self, g: Game, there: Vec<Copy>) {
        let mut rows = vec![
            Row::new(tr("gh_copy_to"), tr("gh_copy_to_sub")),
            Row::new(tr("gh_move_to"), tr("gh_move_to_sub")),
        ];
        if !there.is_empty() {
            rows.push(Row::new(tr("gh_there"), row(&there[0]).sub));
        }
        let title = format!("{} «{}»", tr("gh_title"), g.title);
        self.choose(title, "", rows, move |app, i| match i {
            0 | 1 => app.pick_whole(g, move |app, g, folder| app.shelf_give(g, folder, i == 1)),
            _ => app.shelf_open(there),
        });
    }

    fn shelf_give(&mut self, g: Game, folder: Option<std::path::PathBuf>, away: bool) {
        if self.is_running(&g.key) {
            self.toast(tr("mg_close_game"));
            return;
        }
        let Some(p) = crate::progs::id_of(&g.key).and_then(|id| Store::load().program(id).cloned()) else {
            return;
        };
        let gone = folder.clone().unwrap_or_else(|| p.prefix.clone());
        if away {
            // Another launcher's game in it would be left without files.
            let all = relocate::touched(self.games.iter(), &[(gone.clone(), false)]);
            if let Some(o) = all.iter().find(|o| o.key != g.key) {
                let t = format!("{}: {} ({})", tr("gh_shared"), o.title, o.source.name());
                self.toast(t);
                return;
            }
        }
        let hub = crate::hub::local().folder;
        let mut lines = vec![
            format!("{}: {}", tr("mg_size"), human(crate::steamlib::tree_size(&gone))),
            format!("{} → {}", gone.display(), hub.display()),
        ];
        if folder.is_none() {
            lines.push(tr("gh_with_prefix").to_string());
        }
        if away {
            lines.push(tr("gh_away_note").to_string());
        }
        let (q, yes, label) = if away {
            ("gh_move_to_q", "mg_move", "mg_moving")
        } else {
            ("gh_copy_to_q", "gh_copy", "gh_copying")
        };
        let label = format!("{} «{}»", tr(label), g.title);
        self.ask(format!("{} «{}»?", tr(q), g.title), lines, tr(yes), move |app| {
            if app.busy() {
                return;
            }
            app.start_job(
                Some(g.key),
                label,
                move |report, cancel| {
                    shelf::give(&p, folder.as_deref(), away, report, cancel)?;
                    Ok(format!("{}: {}", tr("gh_given"), p.title))
                },
                |_, _| {},
            );
        });
    }

    /// The Own tab's tile, while there is no hub.
    pub fn shelf_all(&mut self) {
        if self.shelf_no_hub() {
            return;
        }
        self.saves_job(shelf::list, |app, r| match r {
            Ok(v) if v.is_empty() => app.toast(tr("gh_none")),
            Ok(v) => app.shelf_open(v),
            Err(e) => app.toast(e),
        });
    }

    pub(crate) fn shelf_open(&mut self, list: Vec<Copy>) {
        if let [one] = list.as_slice() {
            self.shelf_actions(one.clone());
            return;
        }
        let rows = list.iter().map(row).collect();
        self.choose(tr("gh_games"), "", rows, move |app, i| {
            if let Some(c) = list.get(i).cloned() {
                app.shelf_actions(c);
            }
        });
    }

    pub(crate) fn shelf_actions(&mut self, c: Copy) {
        let mut rows = vec![
            Row::new(tr("gh_copy_from"), tr("gh_copy_from_sub")),
            Row::new(tr("gh_move_from"), tr("gh_move_from_sub")),
            Row::new(tr("gh_drop"), ""),
        ];
        rows[0].on = c.whole;
        rows[1].on = c.whole;
        // Here already: its page first.
        let here = self.hub_here(&crate::hub::game_id(None, &c.title));
        let more = here.is_some() as usize;
        if more == 1 {
            rows.insert(0, Row::new(tr("gh_page"), tr("hb_here")));
        }
        self.choose(c.title.clone(), row(&c).sub, rows, move |app, i| {
            if let (Some(k), 0) = (&here, i) {
                app.open_game(k.clone());
                return;
            }
            let i = i - more;
            if i < 2 {
                app.shelf_take(c, i == 1);
                return;
            }
            let lines = vec![format!("{} {}", tr("mg_frees"), human(c.bytes)), tr("gh_drop_note").to_string()];
            app.ask(format!("{}: «{}»?", tr("gh_drop"), c.title), lines, tr("mg_uninstall"), move |app| {
                app.saves_job(move || shelf::drop_copy(&c), |app, r| {
                    app.toast(r.map_or_else(|e| e, |()| tr("gh_dropped").to_string()));
                    app.hub_look();
                });
            });
        });
    }

    fn shelf_take(&mut self, c: Copy, away: bool) {
        if self.busy() {
            return;
        }
        let title = format!("{} «{}»", tr("gh_where"), c.title);
        self.pick_base(title, |_| false, move |app, base| {
            let prefix = app.new_prefix_path(&c.title);
            let label = format!("{} «{}»", tr(if away { "mg_moving" } else { "gh_copying" }), c.title);
            app.start_job(
                None,
                label,
                move |report, cancel| {
                    let left = shelf::take(&c, &base, &prefix, away, report, cancel)?;
                    Ok(left.unwrap_or_else(|| format!("{}: {}", tr("gh_taken"), c.title)))
                },
                |_, _| {},
            );
        });
    }
}
