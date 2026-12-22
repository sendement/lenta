//! Setting a game up as on another device (src/kit.rs), from adding a
//! program; whole prefixes to the hub and from it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::app::App;
use crate::i18n::tr;
use crate::kit::{self, Pack, Recipe};
use crate::maint::human;
use crate::progs::{self, Prefix, Program, Store};
use crate::ui::choose::Row;

fn row(r: &Recipe) -> Row {
    let here = r.device == crate::hub::local().device;
    let on = if here { tr("sv_this") } else { r.device_name.as_str() };
    let runner = match r.runner.as_str() {
        "" => tr("rn_umu"),
        "wine" => tr("rn_wine"),
        n => n,
    };
    let mut sub = runner.to_string();
    if !r.verbs.is_empty() {
        sub += &format!("  ·  {}", r.verbs.join(", "));
    }
    Row::new(format!("{}: {on}", tr("kit_as_on")), sub)
}

impl App {
    pub(super) fn new_prefix_path(&self, name: &str) -> PathBuf {
        let (root, base, s) = (self.prefix_root(), progs::folder_name(name), Store::load());
        (1..)
            .map(|n| root.join(if n == 1 { base.clone() } else { format!("{base} {n}") }))
            .find(|p| !p.exists() && s.prefix(p).is_none())
            .unwrap_or(root)
    }

    /// A prefix for what is being added: as it is on another device, when
    /// the hub knows it, else chosen as ever.
    pub(crate) fn with_recipe(
        &mut self,
        title: String,
        exe: PathBuf,
        installer: bool,
        then: impl FnOnce(&mut App, Prefix) + Send + 'static,
    ) {
        if !crate::hub::active() {
            self.pick_prefix(title, then);
            return;
        }
        let (name, at) = (title.clone(), exe.clone());
        self.saves_job(
            move || {
                let Ok(root) = crate::hub::reach(&crate::hub::local()) else {
                    return Vec::new();
                };
                let id = crate::sources::emu::resolve_as(None, at.parent(), None).0;
                kit::recipes(&root, id, &name)
            },
            move |app, list: Vec<Recipe>| {
                if list.is_empty() {
                    app.pick_prefix(title, then);
                    return;
                }
                let mut rows: Vec<Row> = list.iter().map(row).collect();
                rows.push(Row::new(tr("kit_myself"), tr("kit_myself_sub")));
                let head = format!("{} «{title}»", tr("kit_how"));
                app.choose(head, tr("kit_how_note"), rows, move |app, i| match list.get(i).cloned() {
                    Some(r) => app.kit_cook(r, exe, installer, then),
                    None => app.pick_prefix(title, then),
                });
            },
        );
    }

    fn kit_cook(&mut self, r: Recipe, exe: PathBuf, installer: bool, then: impl FnOnce(&mut App, Prefix) + 'static) {
        if self.busy() {
            return;
        }
        let path = self.new_prefix_path(&r.title);
        let done: Arc<Mutex<Option<Prefix>>> = Arc::default();
        let (out, rec) = (done.clone(), r.clone());
        self.start_job(
            None,
            format!("{} «{}»", tr("kit_setting"), r.title),
            move |report, cancel| {
                let (p, left) = kit::cook(&rec, &rec.title, &path, report, cancel)?;
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                Ok(left.unwrap_or_else(|| tr("kit_set").to_string()))
            },
            move |app, _| {
                let Some(p) = done.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                    return;
                };
                let keep = p.clone();
                if !app.save_store(move |s| s.prefixes.push(keep)) {
                    return;
                }
                if installer {
                    then(app, p);
                    return;
                }
                let prog = Program {
                    title: r.title,
                    exe,
                    prefix: p.path,
                    args: r.args,
                    env: r.env,
                    shader_gb: r.shader_gb,
                    steam_id: r.steam_id,
                    ..Default::default()
                };
                app.save_store(|s| {
                    s.add_program(prog);
                });
            },
        );
    }

    /// The whole prefix to the hub.
    pub(super) fn kit_give(&mut self, p: Prefix) {
        if self.busy() {
            return;
        }
        let used = self.games.iter().any(|g| g.prefix.as_ref() == Some(&p.path) && self.is_running(&g.key));
        if used {
            self.toast(tr("mg_close_game"));
            return;
        }
        let label = format!("{} «{}»", tr("kit_giving"), p.name);
        self.start_job(
            None,
            label,
            move |report, cancel| {
                let k = kit::give_prefix(&p, report, cancel)?;
                Ok(format!("{}: {}", tr("kit_given"), human(k.size)))
            },
            |_, _| {},
        );
    }

    /// The whole prefixes in the hub.
    pub(super) fn kit_prefixes(&mut self) {
        self.saves_job(kit::prefixes, |app, list| {
            if list.is_empty() {
                app.toast(tr("kit_no_prefixes"));
                return;
            }
            let rows = list
                .iter()
                .map(|k| {
                    Row::new(
                        k.title.clone(),
                        format!("{}  ·  {}  ·  {}", k.device_name, crate::game::date_time(k.time), human(k.bytes)),
                    )
                })
                .collect();
            app.choose(tr("kit_from"), "", rows, move |app, i| {
                if let Some(k) = list.get(i).cloned() {
                    app.kit_take(k);
                }
            });
        });
    }

    fn kit_take(&mut self, k: Pack) {
        if self.busy() {
            return;
        }
        let path = self.new_prefix_path(&k.title);
        type Got = (Prefix, Vec<Program>);
        let done: Arc<Mutex<Option<Got>>> = Arc::default();
        let out = done.clone();
        self.start_job(
            None,
            format!("{} «{}»", tr("kit_taking"), k.title),
            move |report, cancel| {
                let got = kit::take_prefix(&k, &path, report, cancel)?;
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
                Ok(tr("kit_set").to_string())
            },
            move |app, _| {
                if let Some((p, programs)) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    app.save_store(move |s| {
                        s.prefixes.push(p);
                        for x in programs {
                            s.add_program(x);
                        }
                    });
                }
            },
        );
    }
}
