//! The side panel: sections, folded to icons until it's in use.

use egui::{Align2, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

use super::widgets::{self, Icon};
use crate::app::{App, Page};
use crate::i18n::tr;

pub const COLLAPSED: f32 = 76.0;
pub const EXPANDED: f32 = 250.0;
/// Left under its last row.
const LOW: f32 = 12.0;

fn icon_of(p: Page) -> Icon {
    match p {
        Page::Home => Icon::Home,
        Page::Library => Icon::Library,
        Page::Trophies => Icon::Trophy,
        Page::Events => Icon::Clock,
        Page::System => Icon::System,
        Page::Proton => Icon::Proton,
        Page::Sounds => Icon::Sound,
        Page::Module(_) | Page::Modules => Icon::Module,
        Page::Settings => Icon::Settings,
        Page::About => Icon::About,
    }
}

impl App {
    /// `area` runs to the window's bottom, over the hints bar: its words
    /// begin right of the folded panel.
    pub fn draw_sidebar(&mut self, ui: &mut Ui, area: Rect) {
        let id = ui.id().with("sidebar");
        let hover_rect = Rect::from_min_size(
            area.min,
            vec2(
                if self.side_open_last(ui) {
                    EXPANDED
                } else {
                    COLLAPSED
                },
                area.height(),
            ),
        );
        let hovered = ui.rect_contains_pointer(hover_rect) && ui.input(|i| i.pointer.has_pointer());
        let open = self.cfg.sidebar_pinned || self.side_focus || hovered;
        let t = ui.ctx().animate_bool_with_time(id, open, 0.18);
        ui.data_mut(|d| d.insert_temp(id.with("open"), open));
        let w = COLLAPSED + (EXPANDED - COLLAPSED) * t;
        let rect = Rect::from_min_size(area.min, vec2(w, area.height()));
        let p = ui.painter_at(rect.expand2(vec2(40.0, 0.0)));
        // Panel: a dark veil, more solid as it opens.
        let a = (110.0 + 138.0 * t) as u8;
        p.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(8, 9, 14, a));
        widgets::gradient_rect(
            &p,
            Rect::from_min_size(rect.right_top(), vec2(28.0, rect.height())),
            Color32::from_black_alpha((a as f32 * 0.5) as u8),
            Color32::TRANSPARENT,
        );
        let (c1, c2) = self.accent;
        // The mark at the top.
        let mark = Rect::from_center_size(
            pos2(rect.left() + COLLAPSED / 2.0, rect.top() + 40.0),
            vec2(28.0, 28.0),
        );
        widgets::gradient_rect(&p, Rect::from_min_size(mark.min, vec2(28.0, 6.0)), c1, c2);
        widgets::gradient_rect(
            &p,
            Rect::from_min_size(mark.min + vec2(0.0, 11.0), vec2(20.0, 6.0)),
            c1,
            c2,
        );
        widgets::gradient_rect(
            &p,
            Rect::from_min_size(mark.min + vec2(0.0, 22.0), vec2(12.0, 6.0)),
            c1,
            c2,
        );
        if t > 0.3 {
            let alpha = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
            p.text(
                pos2(mark.right() + 22.0, mark.center().y),
                Align2::LEFT_CENTER,
                "lenta",
                FontId::proportional(24.0),
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
        let top = rect.top() + 100.0;
        let pages = self.pages();
        // Rows shrink a little when the window is too low for them all
        // (power and About under the rest), then those above scroll.
        let room = rect.bottom() - LOW - top;
        let row_h = (room / (pages.len() as f32 + 1.0) - 6.0).clamp(48.0, 58.0);
        // Power at the very bottom, About over it.
        let low = |k: f32| rect.bottom() - LOW - row_h * k - 6.0 * (k - 1.0);
        let step = row_h + 6.0;
        let rows = pages.iter().filter(|p| **p != Page::About).count();
        let mut view = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), low(2.0) - 6.0));
        let all = rows as f32 * step - 6.0;
        if all > view.height() + 0.5 {
            // Room for the arrow.
            view.max.y -= 18.0;
        }
        let max = if all > view.height() + 0.5 { all - view.height() } else { 0.0 };
        let at = if self.side_focus {
            self.side_sel
        } else {
            pages.iter().position(|p| *p == self.page).unwrap_or(0)
        };
        if self.side_at != Some(at) {
            self.side_at = Some(at);
            // About and power are always in sight.
            self.side_follow = at < rows;
        }
        if crate::touch::over(ui, view) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.side_scroll -= d;
                self.side_follow = false;
            }
        }
        if self.side_follow {
            let want = super::modules::nav_want(self.side_scroll, at, step, view.height(), max);
            let k = self.ease(12.0);
            self.side_scroll += (want - self.side_scroll) * k;
            if (want - self.side_scroll).abs() < 0.5 {
                self.side_scroll = want;
                self.side_follow = false;
            }
        }
        self.side_scroll = self.side_scroll.clamp(0.0, max);
        let scroll = self.side_scroll;
        for (more, y, d) in [
            (scroll > 1.0, view.top() - 14.0, -1.0),
            (scroll < max - 1.0, view.bottom() + 11.0, 1.0),
        ] {
            if more {
                widgets::more(&p, pos2(rect.left() + COLLAPSED / 2.0, y), d);
            }
        }
        // Snow lies over a row's top edge: not cut off.
        let mut clip = view.expand2(vec2(40.0, 0.0));
        if scroll < 1.0 {
            clip.min.y -= 20.0;
        }
        let whole = p.clone();
        {
            let i = pages.len();
            let r = Rect::from_min_size(pos2(rect.left() + 10.0, low(1.0)), vec2(w - 20.0, row_h));
            let resp = ui.interact(r, id.with("power"), Sense::click());
            let focused = self.side_focus && self.side_sel == i;
            if focused {
                p.rect_stroke(
                    r,
                    14.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_filled(r, 14.0, Color32::from_white_alpha(12));
            }
            let color = if focused {
                Color32::WHITE
            } else {
                Color32::from_gray(170)
            };
            let ic = pos2(rect.left() + COLLAPSED / 2.0, r.center().y);
            widgets::icon(&p, ic, 26.0, Icon::Power, color);
            if t > 0.3 {
                let alpha = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                p.text(
                    pos2(rect.left() + COLLAPSED - 2.0, r.center().y),
                    Align2::LEFT_CENTER,
                    tr("power"),
                    FontId::proportional(19.0),
                    color.gamma_multiply(alpha),
                );
            }
            if resp.clicked() {
                self.side_focus = false;
                self.open_menu(crate::ui::menu::MenuFor::Power, Some(r.right_top()));
            }
        }
        for (i, page) in pages.iter().enumerate() {
            let fixed = *page == Page::About;
            let y = if fixed { low(2.0) } else { top + i as f32 * step - scroll };
            let r = Rect::from_min_size(pos2(rect.left() + 10.0, y), vec2(w - 20.0, row_h));
            if !fixed && (r.bottom() < view.top() || r.top() > view.bottom()) {
                continue;
            }
            let p = if fixed { whole.clone() } else { whole.with_clip_rect(whole.clip_rect().intersect(clip)) };
            let hit = if fixed { r } else { r.intersect(view) };
            let resp = ui.interact(hit, id.with(i), Sense::click());
            let current = self.page == *page;
            let focused = self.side_focus && self.side_sel == i;
            if current {
                p.rect_filled(
                    r,
                    14.0,
                    Color32::from_white_alpha(if self.side_focus { 18 } else { 26 }),
                );
            }
            if focused {
                p.rect_stroke(
                    r,
                    14.0,
                    egui::Stroke::new(2.0, c1),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_filled(r, 14.0, Color32::from_white_alpha(12));
            }
            // Over the outline: snow lies on it.
            if current {
                crate::ui::festive::adorn(&p, r);
            }
            let color = if current || focused {
                Color32::WHITE
            } else {
                Color32::from_gray(170)
            };
            let ic = pos2(rect.left() + COLLAPSED / 2.0, r.center().y);
            match page {
                Page::Module(m) => self.mod_icon(&p, ic, 26.0, *m as usize, color),
                _ => widgets::icon(&p, ic, 26.0, icon_of(*page), color),
            }
            if t > 0.3 {
                let alpha = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                let name = match page {
                    Page::Module(m) => self
                        .mods
                        .list
                        .get(*m as usize)
                        .map(|m| m.name.clone())
                        .unwrap_or_default(),
                    _ => tr(page.key()).to_string(),
                };
                p.text(
                    pos2(rect.left() + COLLAPSED - 2.0, r.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(19.0),
                    color.gamma_multiply(alpha),
                );
            }
            if resp.clicked() {
                self.go(*page);
                self.side_focus = false;
            }
        }
    }

    fn side_open_last(&self, ui: &Ui) -> bool {
        ui.data(|d| d.get_temp::<bool>(ui.id().with("sidebar").with("open")))
            .unwrap_or(false)
    }
}
