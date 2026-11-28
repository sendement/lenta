//! The shine of what's earned: frames by how rare an achievement is
//! (three styles) and moving backgrounds by a game's grade (three). All of
//! it is a function of a phase going 0 → 1 in a loop.

use std::f32::consts::TAU;

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::config::{GradeStyle, RarityStyle};
use crate::trophy::Tier;

/// Seconds a loop takes.
pub const PERIOD: f64 = 3.0;

pub fn phase(seconds: f64) -> f32 {
    (seconds / PERIOD).rem_euclid(1.0) as f32
}

/// How rare, by the share of players who have it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rarity {
    /// Over 20 % (or unknown).
    #[default]
    Common,
    /// 5–20 %.
    Rare,
    /// 1–5 %.
    VeryRare,
    /// Under 1 %.
    Legendary,
}

impl Rarity {
    pub fn of(percent: Option<f32>) -> Rarity {
        match percent {
            Some(p) if p < 1.0 => Rarity::Legendary,
            Some(p) if p < 5.0 => Rarity::VeryRare,
            Some(p) if p <= 20.0 => Rarity::Rare,
            _ => Rarity::Common,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Rarity::Common => "rar_common",
            Rarity::Rare => "rar_rare",
            Rarity::VeryRare => "rar_very",
            Rarity::Legendary => "rar_legend",
        }
    }

    fn cols(self) -> [Color32; 4] {
        let c = Color32::from_rgb;
        match self {
            Rarity::Common => [
                c(120, 128, 145),
                c(150, 158, 175),
                c(120, 128, 145),
                c(100, 108, 125),
            ],
            Rarity::Rare => [
                c(60, 150, 255),
                c(120, 215, 255),
                c(50, 110, 230),
                c(90, 180, 255),
            ],
            Rarity::VeryRare => [
                c(160, 90, 255),
                c(255, 110, 220),
                c(110, 90, 240),
                c(210, 140, 255),
            ],
            Rarity::Legendary => [
                c(255, 196, 60),
                c(255, 120, 150),
                c(110, 220, 255),
                c(255, 240, 150),
            ],
        }
    }

    /// The colour of its name.
    pub fn color(self, ph: f32) -> Color32 {
        match self {
            Rarity::Common => Color32::from_gray(150),
            Rarity::Legendary => cyc(&self.cols(), 0.1 - ph),
            _ => self.cols()[0],
        }
    }
}

/// One achievement's plate: where, its icon, how rare and how drawn.
#[derive(Clone, Copy)]
pub struct Plate {
    pub rect: Rect,
    pub round: f32,
    pub icon: Rect,
    pub rarity: Rarity,
    pub style: RarityStyle,
    pub ph: f32,
}

impl Plate {
    fn flow(&self) -> impl Fn(f32) -> Color32 + use<> {
        let (cols, ph) = (self.rarity.cols(), self.ph);
        move |t| cyc(&cols, t * 2.0 - ph)
    }

    /// Before the plate is filled: the glow around it.
    pub fn under(&self, p: &Painter) {
        let lv = self.rarity as u8;
        if self.style == RarityStyle::Glow && lv > 0 {
            let flow = self.flow();
            let pulse = 0.75 + 0.25 * (self.ph * TAU).sin();
            let reach = 5.0 + 4.0 * lv as f32;
            band(
                p,
                self.rect,
                self.round,
                0.0,
                reach,
                |t| flow(t).gamma_multiply(0.55 * pulse),
                |_| Color32::TRANSPARENT,
            );
        }
    }

    /// On the filled plate, before the icon.
    pub fn wash(&self, p: &Painter) {
        let lv = self.rarity as u8;
        if self.style != RarityStyle::Glow || lv == 0 {
            return;
        }
        let first = self.rarity.cols()[0];
        let reach = self.icon.right() - self.rect.left();
        fill(p, self.rect, self.round, |u, _| {
            let x = u * self.rect.width() / (reach * 3.5);
            first.gamma_multiply((0.30 * (1.0 - x)).max(0.0))
        });
        if lv >= 2 {
            let flow = self.flow();
            band(
                p,
                self.icon,
                8.0,
                0.0,
                10.0,
                |t| flow(t).gamma_multiply(0.7),
                |_| Color32::TRANSPARENT,
            );
        }
    }

    /// Over the icon: the rims, the sheen and the sparks (text goes after).
    pub fn over(&self, p: &Painter) {
        let lv = self.rarity as u8;
        if lv == 0 {
            return;
        }
        let (r, round, ph) = (self.rect, self.round, self.ph);
        let cols = self.rarity.cols();
        let flow = self.flow();
        match self.style {
            RarityStyle::Rim => {
                band(p, self.icon, 4.0, 0.0, 1.5, &flow, &flow);
                // Rare: still; very rare and up: flowing.
                let col = |t: f32| if lv == 1 { cols[0] } else { flow(t) };
                band(p, r, round, -2.5, 0.0, col, col);
            }
            RarityStyle::Glow => {
                band(p, self.icon, 4.0, 0.0, 1.5, &flow, &flow);
                let col = |t: f32| flow(t).gamma_multiply(0.85);
                band(p, r, round, -1.2, 0.0, col, col);
            }
            RarityStyle::Comet => {
                // A comet of light running round a dim rim.
                let base = cols[0].gamma_multiply(0.35);
                band(p, r, round, -2.0, 0.0, |_| base, |_| base);
                let heads = if lv == 3 { 2.0 } else { 1.0 };
                let comet = |t: f32| {
                    let d = (ph - t).rem_euclid(1.0 / heads) * heads;
                    let tail = (1.0 - d * (5.0 - lv as f32)).max(0.0);
                    // A soft front just ahead of the head.
                    let front = (1.0 - (1.0 - d) / 0.03).max(0.0);
                    let k = tail.max(front);
                    let head = mix(cyc(&cols, t + ph), Color32::WHITE, (k - 0.72) / 0.28);
                    mix(Color32::TRANSPARENT, head, k)
                };
                band(p, r, round, -2.5, 0.5, comet, comet);
                band(
                    p,
                    r,
                    round,
                    0.5,
                    7.0,
                    |t| comet(t).gamma_multiply(0.5),
                    |_| Color32::TRANSPARENT,
                );
                let solid = |_: f32| cols[0];
                band(p, self.icon, 4.0, 0.0, 1.5, solid, solid);
            }
        }
        // Foil: a slanted sheen crossing very rare and legendary ones.
        if lv >= 2 {
            let at = ph * 1.8 - 0.4;
            fill(p, r.shrink(2.0), round - 2.0, |u, v| {
                let d = (u + v * 0.08 - at).abs();
                let k = (1.0 - d / 0.09).max(0.0);
                Color32::from_white_alpha((34.0 * k * k) as u8)
            });
        }
        if lv == 3 {
            for i in 0..9 {
                let s = i as f32;
                let tw = ((ph + s * 0.37).rem_euclid(1.0) * TAU / 2.0)
                    .sin()
                    .max(0.0)
                    .powi(3);
                let y = if i % 2 == 0 {
                    r.top() + 2.0 + (s % 3.0)
                } else {
                    r.bottom() - 3.0 - (s % 3.0)
                };
                let at = pos2(r.left() + r.width() * ((s * 0.618 + 0.07) % 1.0), y);
                spark(p, at, 7.0 * tw, cyc(&cols, s * 0.23).gamma_multiply(tw));
            }
        }
    }
}

/// A grade's moving background, with its metal rim.
pub fn grade(p: &Painter, r: Rect, round: f32, tier: Tier, style: GradeStyle, ph: f32) {
    let (light, dark) = tier.colors();
    let base = Color32::from_rgb(22, 24, 34);
    match style {
        // Slow waves of the metal.
        GradeStyle::Flow => fill(p, r, round, |u, v| {
            let w = 0.5 + 0.5 * ((u * 0.9 + v * 0.35 - ph) * TAU).sin();
            mix(base, mix(dark, light, w), 0.22 + 0.30 * w * (1.0 - u * 0.4))
        }),
        // Metal with two glints going across.
        GradeStyle::Metal => fill(p, r, round, |u, v| {
            let at = ph * 1.9 - 0.45;
            let g = (1.0 - ((u - v * 0.12 - at).abs() / 0.13)).max(0.0);
            let g2 = (1.0 - ((u - v * 0.12 - at + 0.2).abs() / 0.04)).max(0.0);
            let c = mix(base, dark, 0.60 - u * 0.25 - (v - 0.35).abs() * 0.25);
            mix(c, light, g * g * 0.45 + g2 * g2 * 0.35)
        }),
        // Soft lights drifting, like an aurora.
        GradeStyle::Aurora => fill(p, r, round, |u, v| {
            let blob = |cx: f32, cy: f32, s: f32| {
                let (dx, dy) = ((u - cx) * 2.2, v - cy);
                (-(dx * dx + dy * dy) / s).exp()
            };
            let a = ph * TAU;
            let x = blob(0.2 + 0.12 * a.cos(), 0.3 + 0.35 * a.sin(), 0.22);
            let y = blob(
                0.62 + 0.14 * (a + 2.0).sin(),
                0.75 + 0.3 * (a + 2.0).cos(),
                0.30,
            );
            let z = blob(
                0.92 + 0.08 * (a + 4.0).cos(),
                0.2 + 0.3 * (a + 4.0).sin(),
                0.18,
            );
            let third = if tier == Tier::Platinum {
                Color32::from_rgb(170, 130, 255)
            } else {
                light
            };
            let c = mix(base, light, x * 0.55);
            let c = mix(c, dark, y * 0.85);
            mix(c, third, z * 0.5)
        }),
    }
    let edge = |t: f32| mix(dark, light, 0.5 + 0.5 * ((t * 2.0 - ph) * TAU).sin());
    band(p, r, round, -1.2, 0.0, edge, edge);
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

fn cyc(cols: &[Color32], t: f32) -> Color32 {
    let n = cols.len() as f32;
    let x = t.rem_euclid(1.0) * n;
    let i = x.floor() as usize % cols.len();
    mix(cols[i], cols[(i + 1) % cols.len()], x.fract())
}

/// A rounded rectangle filled with a colour per point (u, v in 0…1).
fn fill(p: &Painter, r: Rect, round: f32, f: impl Fn(f32, f32) -> Color32) {
    let (nx, ny) = (120u32, 14u32);
    let mut m = Mesh::default();
    for i in 0..=nx {
        let x = r.left() + r.width() * i as f32 / nx as f32;
        let d = (x - r.left()).min(r.right() - x);
        let inset = if d < round {
            round - (round * round - (round - d) * (round - d)).max(0.0).sqrt()
        } else {
            0.0
        };
        for j in 0..=ny {
            let y = r.top() + inset + (r.height() - 2.0 * inset) * j as f32 / ny as f32;
            m.colored_vertex(
                pos2(x, y),
                f((x - r.left()) / r.width(), (y - r.top()) / r.height()),
            );
        }
    }
    for i in 0..nx {
        for j in 0..ny {
            let a = i * (ny + 1) + j;
            let b = a + ny + 1;
            m.add_triangle(a, b, a + 1);
            m.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(m));
}

/// Points round a rounded rect with outward normals and how far along it
/// each is (0…1). The corners get their own points however long the sides
/// are, so they stay round on a wide row.
fn around(r: Rect, round: f32) -> Vec<(Pos2, egui::Vec2, f32)> {
    let (w, h) = (r.width() - 2.0 * round, r.height() - 2.0 * round);
    let arc = TAU / 4.0 * round;
    let total = 2.0 * (w + h) + 4.0 * arc;
    let (l, t) = (r.left() + round, r.top() + round);
    let (rr, b) = (r.right() - round, r.bottom() - round);
    // Fine enough along the sides for a short comet.
    let step = (total / 260.0).max(1.0);
    let mut out = Vec::new();
    let mut at = 0.0;
    let side = |out: &mut Vec<_>, from: Pos2, to: Pos2, d: egui::Vec2, at: &mut f32| {
        let len = from.distance(to);
        let n = (len / step).ceil().max(1.0) as usize;
        for i in 0..n {
            let k = i as f32 / n as f32;
            out.push((from + (to - from) * k, d, (*at + len * k) / total));
        }
        *at += len;
    };
    let corner = |out: &mut Vec<_>, c: Pos2, from: f32, at: &mut f32| {
        const N: usize = 10;
        for i in 0..N {
            let k = i as f32 / N as f32;
            let a = from + k * TAU / 4.0;
            let d = vec2(a.cos(), a.sin());
            out.push((c + d * round, d, (*at + arc * k) / total));
        }
        *at += arc;
    };
    side(
        &mut out,
        pos2(l, r.top()),
        pos2(rr, r.top()),
        vec2(0.0, -1.0),
        &mut at,
    );
    corner(&mut out, pos2(rr, t), -TAU / 4.0, &mut at);
    side(
        &mut out,
        pos2(r.right(), t),
        pos2(r.right(), b),
        vec2(1.0, 0.0),
        &mut at,
    );
    corner(&mut out, pos2(rr, b), 0.0, &mut at);
    side(
        &mut out,
        pos2(rr, r.bottom()),
        pos2(l, r.bottom()),
        vec2(0.0, 1.0),
        &mut at,
    );
    corner(&mut out, pos2(l, b), TAU / 4.0, &mut at);
    side(
        &mut out,
        pos2(r.left(), b),
        pos2(r.left(), t),
        vec2(-1.0, 0.0),
        &mut at,
    );
    corner(&mut out, pos2(l, t), TAU / 2.0, &mut at);
    // Closed: back at the start.
    out.push((pos2(l, r.top()), vec2(0.0, -1.0), 1.0));
    out
}

/// A band round the rect from offset `a` to `b` (outwards positive), with
/// a colour per place along it at each edge.
fn band(
    p: &Painter,
    r: Rect,
    round: f32,
    a: f32,
    b: f32,
    ca: impl Fn(f32) -> Color32,
    cb: impl Fn(f32) -> Color32,
) {
    let pts = around(r, round);
    let mut m = Mesh::default();
    for (q, d, t) in &pts {
        m.colored_vertex(*q + *d * a, ca(*t));
        m.colored_vertex(*q + *d * b, cb(*t));
    }
    for i in 0..pts.len() as u32 - 1 {
        let v = i * 2;
        m.add_triangle(v, v + 1, v + 2);
        m.add_triangle(v + 2, v + 1, v + 3);
    }
    p.add(Shape::mesh(m));
}

fn spark(p: &Painter, c: Pos2, s: f32, color: Color32) {
    for d in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
        let side = vec2(d.y, d.x) * s * 0.16;
        p.add(Shape::convex_polygon(
            vec![c - d * s, c + side, c + d * s, c - side],
            color,
            Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_share() {
        assert_eq!(Rarity::of(None), Rarity::Common);
        assert_eq!(Rarity::of(Some(48.0)), Rarity::Common);
        assert_eq!(Rarity::of(Some(20.0)), Rarity::Rare);
        assert_eq!(Rarity::of(Some(4.9)), Rarity::VeryRare);
        assert_eq!(Rarity::of(Some(0.6)), Rarity::Legendary);
    }
}
