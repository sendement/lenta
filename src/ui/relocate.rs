//! Moving an own program or a Lutris game: which folder is the game, where
//! to, and the question before it.

use std::path::{Path, PathBuf};

use crate::app::App;
use crate::game::Game;
use crate::i18n::tr;
use crate::maint::human;
use crate::relocate;
use crate::steamlib;
use crate::ui::choose::Row;

/// On a drive: where Lenta keeps games.
const HOME: &str = "Games/Lenta";

impl App {
    pub(crate) fn relocate(&mut self, g: Game) {
        self.pick_whole(g, |app, g, folder| app.relocate_where(g, folder));
    }

    /// The game's whole folder (none: it is in its prefix); the user says
    /// when it isn't plain.
    pub(crate) fn pick_whole(&mut self, g: Game, then: impl FnOnce(&mut App, Game, Option<PathBuf>) + 'static) {
        if self.busy() {
            return;
        }
        let in_prefix = g
            .install_dir
            .as_ref()
            .is_some_and(|d| g.prefix.as_ref().is_some_and(|p| d.starts_with(p)));
        let list = match &g.install_dir {
            Some(d) if !in_prefix => relocate::folders(d),
            _ => Vec::new(),
        };
        if list.is_empty() && !in_prefix {
            self.toast(tr("rl_nothing"));
            return;
        }
        if list.len() < 2 {
            then(self, g, list.into_iter().next());
            return;
        }
        let rows = list
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let name = d.file_name().unwrap_or_default().to_string_lossy();
                let likely = if i == 0 { format!("  ·  {}", tr("rl_likely")) } else { String::new() };
                Row::new(format!("{name}{likely}"), d.display().to_string())
            })
            .collect();
        self.choose(tr("rl_which"), "", rows, move |app, i| {
            let d = list.get(i).cloned();
            then(app, g, d);
        });
    }

    /// Where to put a game: a drive, or any folder.
    pub(crate) fn pick_base(
        &mut self,
        title: String,
        skip: impl Fn(&Path) -> bool,
        then: impl FnOnce(&mut App, PathBuf) + 'static,
    ) {
        let mut bases: Vec<PathBuf> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        for d in steamlib::drives(&[]) {
            let Some(top) = d.folder.parent() else { continue };
            let base = top.join(HOME);
            if skip(&base) {
                continue;
            }
            rows.push(Row::new(
                base.display().to_string(),
                format!("{} {} {} {}  ·  {}", tr("mg_free"), human(d.free), tr("mg_of"), human(d.total), d.fs),
            ));
            bases.push(base);
        }
        rows.push(Row::new(tr("rl_other"), tr("rl_other_sub")));
        self.choose(title, "", rows, move |app, i| match bases.get(i).cloned() {
            Some(b) => then(app, b),
            None => app.pick_folder(tr("mg_where_move"), then),
        });
    }

    fn relocate_where(&mut self, g: Game, folder: Option<PathBuf>) {
        let sources = relocate::sources(&g, folder.as_deref());
        if sources.is_empty() {
            self.toast(tr("rl_nothing"));
            return;
        }
        let touched: Vec<Game> = relocate::touched(self.games.iter(), &sources).into_iter().cloned().collect();
        if let Some((by, t)) = relocate::foreign(&touched.iter().collect::<Vec<_>>()) {
            self.toast(format!("«{t}»: {} {}", tr("rl_foreign"), by.name()));
            return;
        }
        if touched.iter().any(|t| self.is_running(&t.key)) {
            self.toast(tr("mg_close_game"));
            return;
        }
        let title = format!("{} «{}»", tr("mg_where_move"), g.title);
        let from = sources.clone();
        // All of it there already: not offered.
        let there = move |b: &Path| relocate::parts(&from, b).iter().all(|p| p.from == p.to);
        self.pick_base(title, there, move |app, b| app.relocate_ask(g, sources, touched, &b));
    }

    fn relocate_ask(&mut self, g: Game, sources: Vec<(PathBuf, bool)>, touched: Vec<Game>, base: &Path) {
        let plan = match relocate::plan(&sources, base) {
            Ok(p) => p,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        let mut lines = vec![format!("{}: {}", tr("mg_size"), human(plan.bytes))];
        for p in &plan.parts {
            lines.push(format!("{} → {}", p.from.display(), p.to.display()));
        }
        let with: Vec<&str> = touched.iter().filter(|t| t.key != g.key).map(|t| t.title.as_str()).collect();
        if !with.is_empty() {
            lines.push(format!("{}: {}", tr("rl_with"), with.join(", ")));
        }
        lines.push(tr("rl_note").to_string());
        let label = format!("{} «{}»", tr("mg_moving"), g.title);
        self.ask(format!("{} «{}»?", tr("mg_move_q"), g.title), lines, tr("mg_move"), move |app| {
            if app.busy() {
                return;
            }
            let title = g.title.clone();
            app.start_job(
                Some(g.key),
                label,
                move |report, cancel| {
                    let lutris: Vec<PathBuf> =
                        crate::sources::lutris::roots().into_iter().map(|(r, _)| r).collect();
                    // It would write its own records over.
                    if !lutris.is_empty() && crate::running::named("lutris") {
                        return Err(tr("rl_lutris").to_string());
                    }
                    Ok(match relocate::run(&plan, &lutris, report, cancel)? {
                        None => format!("{}: {title}", tr("mg_moved")),
                        Some(left) => format!("{}: {left}", tr("rl_left")),
                    })
                },
                |_, _| {},
            );
        });
    }
}
