//! "Make it Lenta's" for a game of Lutris's or Hydra's (src/port.rs), by
//! itself or on the way to moving it.

use std::sync::{Arc, Mutex};

use crate::app::App;
use crate::game::{Game, Source};
use crate::i18n::tr;
use crate::port::{self, Setup};
use crate::progs;

/// What it was made Lenta's for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    Move,
    Hub,
}

impl App {
    pub fn can_port(&self, key: &str) -> bool {
        self.game_by_key(key).is_some_and(port::can)
    }

    pub fn port_menu(&mut self, key: &str, next: Option<Next>) {
        let Some(g) = self.game_by_key(key).cloned() else { return };
        if self.busy() {
            return;
        }
        if self.is_running(key) || self.is_starting(key) {
            self.toast(tr("mg_close_game"));
            return;
        }
        let look = g.clone();
        self.saves_job(
            move || port::look(&look),
            move |app, r| match r {
                Err(e) => app.toast(e),
                Ok(s) if s.runner.is_none() && progs::Store::load().prefix(&s.prefix).is_none() => {
                    app.toast(match s.runner_name.as_str() {
                        "" => tr("pt_no_runner").to_string(),
                        n => format!("{}: {n}", tr("pt_no_such_runner")),
                    });
                    let what = g.title.clone();
                    app.pick_runner(&what, None, move |app, r| app.port_ask(g, Setup { runner: Some(r), ..s }, next));
                }
                Ok(s) => app.port_ask(g, s, next),
            },
        );
    }

    pub(crate) fn port_ask(&mut self, g: Game, s: Setup, next: Option<Next>) {
        let store = progs::Store::load();
        let runner = store.prefix(&s.prefix).map(|p| p.runner.clone()).or(s.runner.clone()).unwrap_or_default();
        let mut lines = vec![
            tr("pt_note").to_string(),
            format!("{}  ·  {}", progs::runner_name(&runner), s.prefix.display()),
        ];
        if !s.lost.is_empty() {
            lines.push(format!("{}: {}", tr("pt_lost"), s.lost.join("; ")));
        }
        lines.push(format!("{} {}", tr("pt_launcher"), g.source.name()));
        // Its base is locked while it runs.
        let up = g.source == Source::Hydra && crate::running::named("hydralauncher");
        if up {
            lines.push(format!("{} Hydra.", tr("mg_launcher_close")));
        }
        if let Some(n) = next {
            lines.push(tr(if n == Next::Move { "pt_then_move" } else { "pt_then_hub" }).to_string());
        }
        self.ask(format!("{} «{}»?", tr("pt_q"), g.title), lines, tr("pt_yes"), move |app| {
            if app.busy() {
                return;
            }
            // The time the launcher counted before Lenta kept the diary.
            let known = app.journal.lock().map_or(0, |j| crate::journal::played(&j, &g.key).0);
            let before = g.playtime_min.unwrap_or(0).saturating_sub(known);
            let id: Arc<Mutex<Option<u64>>> = Arc::default();
            let (out, old) = (id.clone(), g.key.clone());
            app.start_job(
                Some(g.key.clone()),
                format!("{} «{}»", tr("pt_doing"), g.title),
                move |_, _| {
                    if up && !crate::running::close_named("hydralauncher", 15) {
                        return Err(format!("{} Hydra", tr("mg_launcher_stuck")));
                    }
                    let r = progs::edit(|st| *out.lock().unwrap() = Some(port::put(st, &g, &s, before)));
                    // In Lenta first: whatever fails after, it can be played.
                    let r = r.and_then(|_| port::forget(&g));
                    if up {
                        let _ = crate::game::run_first(&[vec!["hydralauncher".into(), "--hidden".into()]]);
                    }
                    r.map(|()| format!("{}: {}", tr("pt_done"), g.title))
                },
                move |app, r| {
                    // Rescanned after a job only when it went well.
                    if r.is_err() {
                        app.rescan();
                        return;
                    }
                    if let Some(id) = id.lock().ok().and_then(|i| *i) {
                        let new = progs::game_key(id);
                        app.port_rename(&old, &new);
                        app.after_port = next.map(|n| (new, n));
                    }
                },
            );
        });
    }

    /// Everything Lenta keeps by the game's key.
    pub(crate) fn port_rename(&mut self, old: &str, new: &str) {
        crate::journal::rename(&self.journal, old, new);
        self.story_of.2 = usize::MAX;
        for r in [
            crate::sgdb::rename(old, new),
            self.launch.rename(old, new),
            {
                self.colls.rename(old, new);
                self.colls.save().map_err(|e| e.to_string())
            },
        ] {
            if let Err(e) = r {
                self.toast(e);
            }
        }
        if self.game.as_ref().is_some_and(|v| v.key == old) {
            self.game = None;
        }
    }

    /// The games are found anew: on with what it was for.
    pub(crate) fn port_next(&mut self) {
        let Some((key, next)) = self.after_port.clone() else { return };
        if self.busy() || self.game_by_key(&key).is_none() {
            return;
        }
        self.after_port = None;
        match next {
            Next::Move => self.manage_move(&key),
            Next::Hub => self.shelf_menu(&key),
        }
    }
}
