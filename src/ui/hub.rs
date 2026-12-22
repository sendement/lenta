//! The hub from Settings: its folder, and who plays on this device.

use std::path::PathBuf;

use crate::app::App;
use crate::hub;
use crate::i18n::tr;
use crate::ui::choose::Row;

impl App {
    /// Settings → the hub's folder: choose one, or what to do with it.
    pub fn hub_menu(&mut self) {
        let l = hub::local();
        if l.folder.as_os_str().is_empty() {
            self.hub_pick();
            return;
        }
        let there = hub::devices();
        let sub = match hub::went() {
            Some(Err(e)) => e,
            _ if there.is_empty() => tr("hub_alone_sub").to_string(),
            _ => there.join(", "),
        };
        let rows = vec![
            Row::new(tr("hub_now"), sub),
            Row::new(tr("hub_other"), l.folder.display().to_string()),
            Row::new(tr("hub_leave"), tr("hub_leave_sub")),
        ];
        self.choose(tr("hub"), "", rows, |app, i| match i {
            0 => {
                app.toast(tr("hub_going"));
                app.hub_exchange();
            }
            1 => app.hub_pick(),
            _ => {
                if let Err(e) = hub::leave() {
                    app.toast(e);
                }
            }
        });
    }

    fn hub_pick(&mut self) {
        self.pick_folder(tr("hub_where"), |app, dir| match hub::prepare(&dir) {
            Ok(root) => app.hub_profiles(root),
            Err(e) => app.toast(e),
        });
    }

    /// Who plays here: a profile of the hub's, or a new one.
    pub fn hub_profiles(&mut self, root: PathBuf) {
        let list = hub::profiles(&root);
        if list.is_empty() {
            self.hub_new_profile(root);
            return;
        }
        let now = hub::local().profile;
        let mut rows: Vec<Row> = list
            .iter()
            .map(|p| {
                let mark = if p.id == now { "   ✓" } else { "" };
                Row::new(format!("{}{mark}", p.name), "")
            })
            .collect();
        let at = list.iter().position(|p| p.id == now);
        rows.push(Row::new(tr("hub_new"), tr("hub_new_sub")));
        self.choose(tr("hub_who"), tr("hub_who_note"), rows, move |app, i| {
            match list.get(i) {
                Some(p) => app.hub_join(root, p.clone()),
                None => app.hub_new_profile(root),
            }
        });
        if let (Some(c), Some(i)) = (&mut self.modals.choose, at) {
            c.sel = i;
        }
    }

    fn hub_new_profile(&mut self, root: PathBuf) {
        let name = std::env::var("USER").unwrap_or_default();
        self.type_text(tr("hub_name").to_string(), name, move |app, name| {
            if name.trim().is_empty() {
                return;
            }
            match hub::new_profile(&root, &name) {
                Ok(p) => app.hub_join(root, p),
                Err(e) => app.toast(e),
            }
        });
    }

    fn hub_join(&mut self, root: PathBuf, p: hub::Profile) {
        match hub::join(&root, &p) {
            Ok(()) => {
                self.toast(format!("{}: {}", tr("hub_profile"), p.name));
                self.hub_exchange();
            }
            Err(e) => self.toast(e),
        }
    }
}
