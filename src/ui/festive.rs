//! Holiday decorations behind everything: a scene along the bottom, a
//! garland (or a cobweb, or bunting) along the top, and things falling or
//! flying about. All drawn here from shapes — no pictures to ship.

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU8, Ordering};

use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use super::home::blob;
use crate::config::{Config, Festive};

// ---------------------------------------------------------------- calendar

/// Days since 1970 for a date (proleptic Gregorian).
fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day since 1970.
fn date(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400) as i32 + i32::from(m <= 2);
    (y, m, d)
}

/// Western Easter Sunday (the anonymous Gregorian reckoning).
fn easter_west(y: i32) -> i64 {
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    days(y, month as u32, day as u32)
}

/// Orthodox Easter Sunday, in the Gregorian calendar (1900–2099).
fn easter_east(y: i32) -> i64 {
    let a = y % 4;
    let b = y % 7;
    let c = y % 19;
    let d = (19 * c + 15) % 30;
    let e = (2 * a + 4 * b - d + 34) % 7;
    let month = (d + e + 114) / 31;
    let day = (d + e + 114) % 31 + 1;
    days(y, month as u32, day as u32) + 13
}

/// The holiday a day falls in, if any.
pub fn on(day: i64) -> Option<Festive> {
    let (y, m, d) = date(day);
    let within = |from: (u32, u32), to: (u32, u32)| (m, d) >= from && (m, d) <= to;
    if within((12, 10), (12, 31)) || within((1, 1), (1, 14)) {
        return Some(Festive::NewYear);
    }
    if within((2, 10), (2, 15)) {
        return Some(Festive::Valentine);
    }
    if within((3, 4), (3, 9)) {
        return Some(Festive::WomensDay);
    }
    if within((4, 10), (4, 13)) {
        return Some(Festive::Cosmonautics);
    }
    // From a week before either Easter till the day after the later one.
    let (w, e) = (easter_west(y), easter_east(y));
    if day >= w.min(e) - 7 && day <= w.max(e) + 1 {
        return Some(Festive::Easter);
    }
    if within((10, 24), (11, 2)) {
        return Some(Festive::Halloween);
    }
    None
}

/// What's up now, by the settings.
pub fn active(cfg: &Config) -> Option<Festive> {
    match cfg.festive {
        Festive::Off => None,
        Festive::Auto => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            on(crate::journal::local_day(now))
        }
        h => Some(h),
    }
}

/// The text key of a holiday's name.
pub fn name(h: Festive) -> &'static str {
    match h {
        Festive::NewYear => "fe_newyear",
        Festive::Valentine => "fe_valentine",
        Festive::WomensDay => "fe_womensday",
        Festive::Easter => "fe_easter",
        Festive::Cosmonautics => "fe_space",
        Festive::Halloween => "fe_halloween",
        Festive::Auto => "fe_auto",
        Festive::Off => "fe_off",
    }
}

/// The holiday's two colours.
pub fn colors(h: Festive) -> Option<(Color32, Color32)> {
    let c = Color32::from_rgb;
    Some(match h {
        Festive::NewYear => (c(235, 70, 80), c(60, 185, 120)),
        Festive::Valentine => (c(255, 85, 135), c(205, 45, 95)),
        Festive::WomensDay => (c(250, 205, 60), c(240, 105, 155)),
        Festive::Easter => (c(130, 205, 120), c(250, 180, 95)),
        Festive::Cosmonautics => (c(95, 145, 255), c(185, 110, 255)),
        Festive::Halloween => (c(255, 135, 35), c(150, 75, 215)),
        Festive::Auto | Festive::Off => return None,
    })
}

// ---------------------------------------------------------------- drawing

/// What every scene is drawn with.
struct F<'a> {
    p: &'a Painter,
    r: Rect,
    /// Scale: 1 at 900 points high.
    s: f32,
    /// Seconds, still at 0 when nothing moves.
    t: f32,
    moving: bool,
    /// How many things fall or fly.
    n: usize,
    /// Where things stand.
    gy: f32,
    /// The room free of Home's text, for the tall things.
    room: (f32, f32),
    /// Where Home's text stays low: only low things stand there.
    text: (f32, f32),
    layer: Layer,
}

/// What's drawn when: far things behind everything, the scene along the
/// bottom (on Home over the ribbon, under the text), what hangs along the
/// top over the page, and small things flying over it all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Back,
    Scene,
    Top,
    Fly,
}

impl F<'_> {
    fn x(&self, f: f32) -> f32 {
        self.r.left() + self.r.width() * f
    }
    fn y(&self, f: f32) -> f32 {
        self.r.top() + self.r.height() * f
    }
}

impl F<'_> {
    fn by_text(&self, x: f32) -> bool {
        x > self.text.0 && x < self.text.1
    }
    /// Across the free room.
    fn fr(&self, u: f32) -> f32 {
        self.room.0 + (self.room.1 - self.room.0) * u
    }
    fn on(&self, l: Layer) -> bool {
        self.layer == l
    }
}

/// Draw a layer of `h` over the window `r`; `t` in seconds, `fx` as in the
/// settings. `ribbon`: where a vertical ribbon starts (its text then
/// stays high on the right, and the scene takes the whole bottom).
pub fn draw(p: &Painter, r: Rect, h: Festive, t: f64, fx: u32, layer: Layer, ribbon: Option<f32>) {
    let s = (r.height() / 900.0).clamp(0.55, 1.8);
    let moving = fx > 0;
    let f = F {
        p,
        r,
        s,
        t: if moving { (t % 100_000.0) as f32 } else { 0.0 },
        moving,
        n: match fx {
            0 => 1,
            1 => 2,
            _ => 4,
        },
        // Above the hints bar.
        gy: r.bottom() - 58.0 * s,
        room: (0.0, 0.0),
        text: (0.0, 0.0),
        layer,
    };
    let f = match ribbon {
        Some(a) => F {
            room: (a + 40.0, r.right()),
            text: (0.0, 0.0),
            ..f
        },
        None => {
            // Home's text is as wide as it is, whatever the window.
            let free = (r.left() + 890.0).max(r.left() + r.width() * 0.57);
            F {
                room: (free, r.right()),
                text: (r.left() + r.width() * 0.07, free),
                ..f
            }
        }
    };
    match h {
        Festive::NewYear => new_year(&f),
        Festive::Valentine => valentine(&f),
        Festive::WomensDay => womens_day(&f),
        Festive::Easter => easter(&f),
        Festive::Cosmonautics => space(&f),
        Festive::Halloween => halloween(&f),
        Festive::Auto | Festive::Off => {}
    }
}

pub(super) fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B) ^ 0x2545_F491;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn al(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    super::card::lerp(a, b, k.clamp(0.0, 1.0))
}

fn rot(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn fill(p: &Painter, pts: Vec<Pos2>, c: Color32) {
    p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
}

fn tri(p: &Painter, a: Pos2, b: Pos2, c: Pos2, col: Color32) {
    fill(p, vec![a, b, c], col);
}

/// A shape seen from a point inside it (any star-like outline).
fn fan(p: &Painter, c: Pos2, pts: &[Pos2], col: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, col);
    for &q in pts {
        m.colored_vertex(q, col);
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(m);
    // A mesh has hard edges: a thin outline smooths them.
    p.add(Shape::closed_line(pts.to_vec(), Stroke::new(1.0, col)));
}

fn ellipse_pts(c: Pos2, rx: f32, ry: f32, a: f32) -> Vec<Pos2> {
    (0..28)
        .map(|i| {
            let t = i as f32 / 28.0 * TAU;
            c + rot(vec2(rx * t.cos(), ry * t.sin()), a)
        })
        .collect()
}

fn ellipse(p: &Painter, c: Pos2, rx: f32, ry: f32, a: f32, col: Color32) {
    fill(p, ellipse_pts(c, rx, ry, a), col);
}

fn line(p: &Painter, pts: Vec<Pos2>, w: f32, c: Color32) {
    p.add(Shape::line(pts, Stroke::new(w, c)));
}

/// A string hanging from `a` to `b`, sagging by `depth`.
fn sag(a: Pos2, b: Pos2, depth: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let k = i as f32 / n as f32;
            a + (b - a) * k + vec2(0.0, depth * 4.0 * k * (1.0 - k))
        })
        .collect()
}

/// Ground from the line `y(x)` down to the bottom.
fn ground(f: &F, y: impl Fn(f32) -> f32, c: Color32) {
    let mut m = Mesh::default();
    let step = 10.0;
    let mut x = f.r.left();
    while x < f.r.right() + step {
        let i = m.vertices.len() as u32;
        m.colored_vertex(pos2(x, y(x)), c);
        m.colored_vertex(pos2(x, f.r.bottom()), c);
        if i >= 2 {
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
        x += step;
    }
    f.p.add(m);
}

/// Strung things along the top: (position, index) for each.
fn along_top(f: &F, swags: usize, depth: f32, gap: f32, from: f32) -> Vec<(Pos2, usize, Vec<Pos2>)> {
    let mut out = Vec::new();
    let left = f.x(from);
    let w = (f.r.right() - left) / swags as f32;
    let mut k = 0;
    for i in 0..swags {
        let a = pos2(left + w * i as f32, f.r.top() + 6.0 * f.s);
        let b = pos2(a.x + w, a.y);
        let pts = sag(a, b, depth, 32);
        let count = (w / gap).floor().max(1.0) as usize;
        for j in 0..count {
            let u = (j as f32 + 0.5) / count as f32;
            let q = a + (b - a) * u + vec2(0.0, depth * 4.0 * u * (1.0 - u));
            out.push((q, k, if j == 0 { pts.clone() } else { Vec::new() }));
            k += 1;
        }
    }
    out
}

/// Things falling from the top (or rising, `up`): positions with their
/// own number, size 0..1 and a turn angle.
fn falling(f: &F, n: usize, speed: (f32, f32), sway: f32, up: bool) -> Vec<(Pos2, u32, f32, f32)> {
    let h = f.r.height() + 40.0 * f.s;
    (0..n as u32)
        .map(|i| {
            let size = hash(i, 2);
            let v = (speed.0 + (speed.1 - speed.0) * hash(i, 1)) * f.s;
            let run = (hash(i, 3) * h + f.t * v) % h;
            let y = if up {
                f.r.bottom() + 20.0 * f.s - run
            } else {
                f.r.top() - 20.0 * f.s + run
            };
            let x = f.x(hash(i, 4))
                + (f.t * (0.4 + hash(i, 5) * 0.6) + i as f32).sin() * sway * f.s * (0.4 + hash(i, 6));
            let turn = f.t * (hash(i, 7) - 0.5) * 3.0 + hash(i, 8) * TAU;
            (pos2(x, y), i, size, turn)
        })
        .collect()
}

fn star(p: &Painter, c: Pos2, r: f32, inner: f32, turn: f32, col: Color32) {
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = turn - PI / 2.0 + i as f32 * PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * inner };
            c + vec2(a.cos(), a.sin()) * rr
        })
        .collect();
    fan(p, c, &pts, col);
}

/// A heart `size` wide, by the classic heart curve (its lobes and point
/// in one outline).
fn heart(p: &Painter, c: Pos2, size: f32, col: Color32) {
    let k = size / 32.0;
    let pts: Vec<Pos2> = (0..40)
        .map(|i| {
            let t = i as f32 / 40.0 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            c + vec2(x, -y - 2.0) * k
        })
        .collect();
    fan(p, c, &pts, col);
}

// ---------------------------------------------------------------- New Year

fn new_year(f: &F) {
    if f.on(Layer::Top) {
        garland(f);
    }
    if f.on(Layer::Fly) {
        snow(f);
    }
    if !f.on(Layer::Scene) {
        return;
    }
    let (p, s) = (f.p, f.s);
    let w = f.r.width();
    // Far snowy hills with a small forest, then the near snow.
    let far = |x: f32| f.gy - 34.0 * s - 16.0 * s * (x / w * TAU * 1.3 + 0.7).sin();
    ground(f, far, al(rgb(150, 170, 210), 0.16));
    for i in 0..11u32 {
        let x = f.x(0.03 + i as f32 * 0.093 + hash(i, 9) * 0.03);
        if f.by_text(x) {
            continue;
        }
        fir(p, pos2(x, far(x) + 6.0 * s), (60.0 + 50.0 * hash(i, 10)) * s, al(rgb(30, 70, 75), 0.45), 0.25);
    }
    let near = |x: f32| f.gy - 6.0 * s * (x * 0.008 / s + 1.0).sin();
    ground(f, near, al(rgb(215, 225, 245), 0.32));
    for (x, h) in [(0.97, 200.0), (0.48, 150.0)] {
        let x = f.fr(x);
        fir(p, pos2(x, near(x) + 4.0 * s), h * s, rgb(28, 92, 70), 1.0);
    }
    // The decorated one, with presents under it.
    let tx = f.fr(0.75);
    let base = pos2(tx, near(tx) + 4.0 * s);
    fir(p, base, 270.0 * s, rgb(30, 105, 75), 1.0);
    tree_lights(f, base, 270.0 * s);
    gift(p, base + vec2(-70.0 * s, 6.0 * s), 46.0 * s, 38.0 * s, rgb(200, 45, 60), rgb(250, 215, 90));
    gift(p, base + vec2(-24.0 * s, 10.0 * s), 34.0 * s, 46.0 * s, rgb(60, 120, 210), rgb(240, 240, 250));
    gift(p, base + vec2(58.0 * s, 8.0 * s), 52.0 * s, 32.0 * s, rgb(240, 190, 60), rgb(200, 40, 70));
    gift(p, base + vec2(18.0 * s, 12.0 * s), 28.0 * s, 26.0 * s, rgb(150, 70, 200), rgb(250, 215, 90));
    // A snowman among snow mounds.
    let sx = f.fr(0.28);
    let sb = pos2(sx, near(sx) + 6.0 * s);
    for (dx, rx, ry) in [
        (-f.r.width() * 0.5, 64.0, 20.0),
        (-f.r.width() * 0.38, 44.0, 14.0),
        (-f.r.width() * 0.24, 56.0, 18.0),
    ] {
        let c = pos2(sx + dx * s, near(sx + dx * s) + 8.0 * s);
        ellipse(p, c, rx * s, ry * s, 0.0, al(rgb(190, 205, 235), 0.9));
        ellipse(p, c + vec2(-rx * 0.08, -ry * 0.12) * s, rx * 0.86 * s, ry * 0.8 * s, 0.0, rgb(232, 238, 250));
    }
    snowman(f, sb);
}

fn fir(p: &Painter, base: Pos2, h: f32, col: Color32, snow: f32) {
    let w = h * 0.46;
    let trunk = mix(rgb(70, 45, 30), Color32::BLACK, 0.2);
    fill(
        p,
        vec![
            base + vec2(-w * 0.08, 0.0),
            base + vec2(w * 0.08, 0.0),
            base + vec2(w * 0.08, -h * 0.14),
            base + vec2(-w * 0.08, -h * 0.14),
        ],
        al(trunk, col.a() as f32 / 255.0),
    );
    let white = al(rgb(235, 242, 255), snow * col.a() as f32 / 255.0);
    for i in 0..3 {
        let k = i as f32;
        let bottom = base.y - h * (0.1 + 0.24 * k);
        let top = bottom - h * (0.46 - 0.04 * k);
        let half = w * (1.0 - 0.26 * k);
        let (l, r, tip) = (pos2(base.x - half, bottom), pos2(base.x + half, bottom), pos2(base.x, top));
        tri(p, l, r, tip, col);
        // Snow on the tip and along the edge.
        let cap = 0.3;
        tri(p, tip + (l - tip) * cap, tip + (r - tip) * cap, tip, white);
        ellipse(p, pos2(base.x, bottom - 1.0), half * 0.82, h * 0.018, 0.0, al(white, 0.7));
    }
}

fn tree_lights(f: &F, base: Pos2, h: f32) {
    let p = f.p;
    let w = h * 0.46;
    let palette = [
        rgb(255, 80, 80),
        rgb(255, 210, 80),
        rgb(90, 180, 255),
        rgb(255, 120, 220),
        rgb(120, 255, 160),
    ];
    for i in 0..18u32 {
        let tier = i % 3;
        let k = tier as f32;
        let bottom = base.y - h * (0.1 + 0.24 * k);
        let height = h * (0.46 - 0.04 * k);
        let half = w * (1.0 - 0.26 * k);
        let v = 0.25 + 0.7 * hash(i, 20);
        let u = (hash(i, 21) - 0.5) * 1.6 * v;
        let at = pos2(base.x + u * half, bottom - height * (1.0 - v) - 4.0);
        let on = blink(f, i);
        let c = palette[i as usize % palette.len()];
        blob(p, at, 14.0 * f.s, al(c, 0.35 * on));
        p.circle_filled(at, 4.6 * f.s, mix(mix(c, Color32::BLACK, 0.5), c, on));
        p.circle_filled(at + vec2(-1.4, -1.4) * f.s, 1.4 * f.s, al(Color32::WHITE, 0.6));
    }
    let top = base + vec2(0.0, -h * 1.02);
    blob(p, top, 46.0 * f.s, al(rgb(255, 220, 120), 0.35 + 0.15 * blink(f, 99)));
    star(p, top, 17.0 * f.s, 0.45, 0.0, rgb(255, 215, 90));
}

/// How lit a bulb is (0..1).
fn blink(f: &F, i: u32) -> f32 {
    if !f.moving {
        return 0.85;
    }
    let v = ((f.t * (1.4 + hash(i, 30) * 1.6) + hash(i, 31) * TAU).sin() + 1.0) / 2.0;
    0.3 + 0.7 * v * v
}

fn gift(p: &Painter, bottom: Pos2, w: f32, h: f32, box_c: Color32, ribbon: Color32) {
    let l = bottom.x - w / 2.0;
    p.rect_filled(Rect::from_min_size(pos2(l, bottom.y - h), vec2(w, h)), 2.0, box_c);
    // The side in shade.
    p.rect_filled(
        Rect::from_min_size(pos2(l + w * 0.72, bottom.y - h), vec2(w * 0.28, h)),
        2.0,
        al(Color32::BLACK, 0.18),
    );
    let lid = Rect::from_min_size(pos2(l - w * 0.05, bottom.y - h - h * 0.16), vec2(w * 1.1, h * 0.22));
    p.rect_filled(lid, 2.0, mix(box_c, Color32::WHITE, 0.15));
    p.rect_filled(
        Rect::from_center_size(pos2(bottom.x, bottom.y - h * 0.55), vec2(w * 0.16, h * 1.1)),
        0.0,
        ribbon,
    );
    p.rect_filled(
        Rect::from_center_size(lid.center(), vec2(w * 1.1, h * 0.09)),
        0.0,
        ribbon,
    );
    let knot = pos2(bottom.x, lid.top());
    let r = w * 0.22;
    ellipse(p, knot + vec2(-r * 0.75, -r * 0.35), r * 0.75, r * 0.38, -0.45, ribbon);
    ellipse(p, knot + vec2(r * 0.75, -r * 0.35), r * 0.75, r * 0.38, 0.45, ribbon);
    ellipse(p, knot + vec2(-r * 0.75, -r * 0.35), r * 0.38, r * 0.16, -0.45, al(Color32::BLACK, 0.25));
    ellipse(p, knot + vec2(r * 0.75, -r * 0.35), r * 0.38, r * 0.16, 0.45, al(Color32::BLACK, 0.25));
    tri(p, knot, knot + vec2(-r * 0.6, r * 0.9), knot + vec2(-r * 0.2, r * 0.9), ribbon);
    tri(p, knot, knot + vec2(r * 0.6, r * 0.9), knot + vec2(r * 0.2, r * 0.9), ribbon);
    p.circle_filled(knot + vec2(0.0, -r * 0.1), r * 0.24, mix(ribbon, Color32::WHITE, 0.2));
}

fn snowman(f: &F, base: Pos2) {
    let (p, s) = (f.p, f.s);
    let white = rgb(238, 243, 253);
    let shade = rgb(178, 195, 230);
    let (r1, r2, r3) = (38.0 * s, 28.0 * s, 20.0 * s);
    let c1 = base - vec2(0.0, r1 * 0.9);
    let c2 = c1 - vec2(0.0, r1 + r2 * 0.75);
    let c3 = c2 - vec2(0.0, r2 + r3 * 0.75);
    // Stick arms behind the middle ball, waving a little.
    let wave = if f.moving { (f.t * 1.5).sin() * 0.12 } else { 0.0 };
    let stick = rgb(95, 60, 35);
    for side in [-1.0f32, 1.0] {
        let from = c2 + vec2(side * r2 * 0.7, -r2 * 0.2);
        let dir = rot(vec2(side, -0.55).normalized(), if side > 0.0 { wave } else { 0.0 });
        let to = from + dir * r2 * 1.45;
        line(p, vec![from, to], 3.0 * s, stick);
        let mid = from + dir * r2 * 1.1;
        line(p, vec![mid, mid + rot(dir, -side * 0.7) * r2 * 0.4], 2.2 * s, stick);
        line(p, vec![to, to + rot(dir, side * 0.6) * r2 * 0.3], 2.0 * s, stick);
    }
    for (c, r) in [(c1, r1), (c2, r2), (c3, r3)] {
        p.circle_filled(c, r, shade);
        p.circle_filled(c + vec2(-r * 0.09, -r * 0.09), r * 0.9, white);
    }
    for i in 0..3 {
        p.circle_filled(c2 + vec2(0.0, -r2 * 0.35 + i as f32 * r2 * 0.35), 3.0 * s, rgb(40, 40, 50));
    }
    // A scarf.
    let red = rgb(210, 45, 60);
    let neck = c2.y - r2 * 0.82;
    fill(
        p,
        vec![
            pos2(c2.x - r2 * 0.75, neck - 3.0 * s),
            pos2(c2.x + r2 * 0.75, neck - 3.0 * s),
            pos2(c2.x + r2 * 0.7, neck + 6.0 * s),
            pos2(c2.x - r2 * 0.7, neck + 6.0 * s),
        ],
        red,
    );
    let flap = if f.moving { (f.t * 2.0).sin() * 2.0 * s } else { 0.0 };
    fill(
        p,
        vec![
            pos2(c2.x + r2 * 0.25, neck),
            pos2(c2.x + r2 * 0.55, neck),
            pos2(c2.x + r2 * 0.6 + flap, neck + 26.0 * s),
            pos2(c2.x + r2 * 0.32 + flap, neck + 26.0 * s),
        ],
        mix(red, Color32::BLACK, 0.15),
    );
    // Face: coal eyes and smile, a carrot.
    let coal = rgb(30, 30, 38);
    for dx in [-0.35, 0.3] {
        p.circle_filled(c3 + vec2(dx * r3, -r3 * 0.2), 2.6 * s, coal);
    }
    for i in 0..5 {
        let a = PI * (0.25 + i as f32 * 0.125);
        p.circle_filled(c3 + vec2(a.cos(), a.sin()) * r3 * 0.55 + vec2(0.0, -r3 * 0.05), 1.5 * s, coal);
    }
    tri(
        p,
        c3 + vec2(0.0, -r3 * 0.05),
        c3 + vec2(0.0, r3 * 0.2),
        c3 + vec2(r3 * 1.0, r3 * 0.12),
        rgb(240, 130, 40),
    );
    // A bucket for a hat.
    let brim = c3.y - r3 * 0.72;
    let hat = rgb(70, 90, 140);
    fill(
        p,
        vec![
            pos2(c3.x - r3 * 0.6, brim),
            pos2(c3.x + r3 * 0.6, brim),
            pos2(c3.x + r3 * 0.45, brim - r3 * 0.95),
            pos2(c3.x - r3 * 0.45, brim - r3 * 0.95),
        ],
        hat,
    );
    p.rect_filled(
        Rect::from_center_size(pos2(c3.x, brim), vec2(r3 * 1.5, 4.0 * s)),
        2.0,
        mix(hat, Color32::BLACK, 0.2),
    );
}

fn garland(f: &F) {
    let p = f.p;
    let palette = [
        rgb(255, 75, 75),
        rgb(255, 205, 70),
        rgb(70, 200, 120),
        rgb(80, 160, 255),
        rgb(255, 110, 210),
    ];
    let wire = al(rgb(30, 40, 35), 0.9);
    for (at, i, pts) in along_top(f, 4, 30.0 * f.s, 36.0 * f.s, 0.0) {
        if !pts.is_empty() {
            line(p, pts, 1.8 * f.s, wire);
        }
        let c = palette[i % palette.len()];
        let on = blink(f, i as u32);
        let swing = if f.moving { (f.t * 1.3 + i as f32 * 0.4).sin() * 0.12 } else { 0.0 };
        let down = rot(vec2(0.0, 1.0), swing);
        let bulb = at + down * 10.0 * f.s;
        blob(p, bulb, 22.0 * f.s, al(c, 0.4 * on));
        p.rect_filled(Rect::from_center_size(at + down * 3.0 * f.s, vec2(5.0, 5.0) * f.s), 1.0, rgb(70, 75, 80));
        ellipse(p, bulb, 4.6 * f.s, 7.5 * f.s, swing, mix(mix(c, Color32::BLACK, 0.55), c, on));
        p.circle_filled(bulb + vec2(-1.5, -2.5) * f.s, 1.5 * f.s, al(Color32::WHITE, 0.5 * on));
    }
}

fn snow(f: &F) {
    let p = f.p;
    for (at, _, size, turn) in falling(f, 45 * f.n, (18.0, 46.0), 24.0, false) {
        let r = (0.9 + 2.8 * size) * f.s;
        let c = al(rgb(235, 242, 255), 0.35 + 0.5 * size);
        if size > 0.8 {
            // A proper flake.
            for k in 0..3 {
                let d = rot(vec2(r * 1.7, 0.0), turn + k as f32 * PI / 3.0);
                line(p, vec![at - d, at + d], 1.2 * f.s, c);
            }
        } else {
            p.circle_filled(at, r, c);
        }
    }
}

// ---------------------------------------------------------------- Halloween

fn halloween(f: &F) {
    let (p, s) = (f.p, f.s);
    let w = f.r.width();
    match f.layer {
        Layer::Back => {
            // A big moon behind it all.
            let moon = pos2(f.x(0.3), f.y(0.17));
            blob(p, moon, 200.0 * s, al(rgb(255, 220, 150), 0.18));
            p.circle_filled(moon, 62.0 * s, rgb(245, 232, 195));
            for (dx, dy, r) in [(-18.0, -12.0, 12.0), (20.0, 10.0, 9.0), (-6.0, 26.0, 7.0), (26.0, -22.0, 6.0)] {
                p.circle_filled(moon + vec2(dx, dy) * s, r * s, rgb(222, 208, 170));
            }
            return;
        }
        Layer::Top => return cobweb(f, pos2(f.r.right(), f.r.top()), 210.0 * s),
        Layer::Fly => {
            bats(f);
            spider(f, f.x(0.42));
            return leaves(f);
        }
        Layer::Scene => {}
    }
    let far = |x: f32| f.gy - 40.0 * s - 22.0 * s * (x / w * TAU * 0.9 + 2.0).sin();
    ground(f, far, al(rgb(55, 28, 75), 0.7));
    dead_tree(f, pos2(f.x(0.05), far(f.x(0.05)) + 10.0 * s), 150.0 * s);
    dead_tree(f, pos2(f.fr(0.05), far(f.fr(0.05)) + 10.0 * s), 110.0 * s);
    let near = |x: f32| f.gy - 8.0 * s * (x * 0.006 / s).sin();
    // Graves on the far hill.
    for (x, h) in [(0.3, 46.0), (0.36, 36.0), (0.55, 40.0)] {
        let x = f.x(x);
        grave(p, pos2(x, far(x) + 12.0 * s), h * s);
    }
    ground(f, near, rgb(24, 14, 32));
    // Pumpkins glowing, the biggest in a witch's hat.
    let flick = |i: u32| {
        if f.moving {
            0.75 + 0.25 * ((f.t * 7.0 + i as f32 * 2.0).sin() * (f.t * 3.1 + i as f32).sin()).abs()
        } else {
            0.9
        }
    };
    for (i, (x, r, face)) in [(0.2, 30.0, 1), (0.25, 20.0, 0), (-0.25, 34.0, 0), (-0.95, 24.0, 1)]
        .into_iter()
        .enumerate()
    {
        // Below zero: across the free room.
        let x = if x < 0.0 { f.fr(-x) } else { f.x(x) };
        pumpkin(p, pos2(x, near(x) - r * 0.75 * s), r * s, face, flick(i as u32));
    }
    let x = f.fr(0.68);
    let c = pos2(x, near(x) - 46.0 * 0.75 * s);
    pumpkin(p, c, 46.0 * s, 2, flick(9));
    witch_hat(p, c + vec2(-4.0 * s, -46.0 * s * 0.92), 92.0 * s, 0.18);
}

fn grave(p: &Painter, base: Pos2, h: f32) {
    let w = h * 0.62;
    let stone = rgb(80, 74, 98);
    p.rect_filled(Rect::from_min_size(pos2(base.x - w / 2.0, base.y - h + w / 2.0), vec2(w, h - w / 2.0)), 0.0, stone);
    p.circle_filled(pos2(base.x, base.y - h + w / 2.0), w / 2.0, stone);
    p.text(
        pos2(base.x, base.y - h * 0.55),
        Align2::CENTER_CENTER,
        "RIP",
        FontId::proportional(h * 0.22),
        rgb(50, 45, 65),
    );
}

fn dead_tree(f: &F, base: Pos2, h: f32) {
    fn branch(f: &F, at: Pos2, ang: f32, len: f32, w: f32, depth: u32, seed: u32) {
        let sway = if f.moving { (f.t * 0.7 + seed as f32).sin() * 0.03 * (4 - depth.min(4)) as f32 } else { 0.0 };
        let ang = ang + sway;
        let to = at + vec2(ang.cos(), ang.sin()) * len;
        line(f.p, vec![at, to], w, rgb(34, 18, 46));
        if depth == 0 {
            return;
        }
        for k in 0..2u32 {
            let side = if k == 0 { -1.0 } else { 1.0 };
            let spread = 0.3 + 0.35 * hash(seed, k + 40);
            branch(f, to, ang + side * spread, len * (0.62 + 0.15 * hash(seed, k + 50)), w * 0.66, depth - 1, seed * 3 + k + 1);
        }
    }
    branch(f, base, -PI / 2.0, h * 0.42, 9.0 * f.s, 5, 7);
}

fn pumpkin(p: &Painter, c: Pos2, r: f32, face: u8, glow: f32) {
    blob(p, c, r * 2.6, al(rgb(255, 140, 40), 0.28 * glow));
    let dark = rgb(196, 86, 18);
    let mid = rgb(236, 118, 28);
    for dx in [-0.48f32, 0.48] {
        ellipse(p, c + vec2(dx * r, 0.0), r * 0.62, r * 0.84, 0.0, dark);
    }
    ellipse(p, c + vec2(-0.2 * r, 0.0), r * 0.5, r * 0.9, 0.0, mix(dark, mid, 0.6));
    ellipse(p, c + vec2(0.2 * r, 0.0), r * 0.5, r * 0.9, 0.0, mix(dark, mid, 0.6));
    ellipse(p, c, r * 0.42, r * 0.92, 0.0, mid);
    fill(
        p,
        vec![
            c + vec2(-0.08, -0.82) * r,
            c + vec2(0.1, -0.82) * r,
            c + vec2(0.22, -1.12) * r,
            c + vec2(0.06, -1.14) * r,
        ],
        rgb(85, 105, 40),
    );
    let lit = mix(rgb(110, 35, 5), rgb(255, 222, 100), glow);
    let pt = |x: f32, y: f32| c + vec2(x, y) * r;
    match face {
        // Kind.
        0 => {
            tri(p, pt(-0.42, -0.05), pt(-0.12, -0.05), pt(-0.27, -0.36), lit);
            tri(p, pt(0.12, -0.05), pt(0.42, -0.05), pt(0.27, -0.36), lit);
        }
        // Angry.
        _ => {
            tri(p, pt(-0.46, -0.34), pt(-0.1, -0.12), pt(-0.4, -0.02), lit);
            tri(p, pt(0.46, -0.34), pt(0.1, -0.12), pt(0.4, -0.02), lit);
        }
    }
    tri(p, pt(-0.08, 0.1), pt(0.08, 0.1), pt(0.0, -0.04), lit);
    // The grin, teeth left in.
    let mouth: Vec<Pos2> = (0..=16)
        .map(|i| {
            let a = i as f32 / 16.0 * PI;
            pt(0.0, 0.2) + vec2(a.cos() * 0.56, a.sin() * 0.36) * r
        })
        .collect();
    fill(p, mouth, lit);
    tri(p, pt(-0.3, 0.19), pt(-0.16, 0.19), pt(-0.23, 0.34), mid);
    tri(p, pt(0.1, 0.19), pt(0.26, 0.19), pt(0.18, 0.34), mid);
    tri(p, pt(-0.1, 0.57), pt(0.06, 0.57), pt(-0.02, 0.42), mid);
    if face == 2 {
        tri(p, pt(-0.5, 0.21), pt(-0.38, 0.19), pt(-0.45, 0.3), mid);
        tri(p, pt(0.38, 0.19), pt(0.5, 0.21), pt(0.45, 0.3), mid);
    }
}

fn witch_hat(p: &Painter, base: Pos2, w: f32, tilt: f32) {
    let q = |x: f32, y: f32| base + rot(vec2(x, y) * w, tilt);
    let hat = rgb(42, 22, 58);
    ellipse(p, base, w * 0.62, w * 0.11, tilt, hat);
    tri(p, q(-0.3, -0.02), q(0.3, -0.02), q(0.06, -0.72), hat);
    tri(p, q(0.0, -0.66), q(0.12, -0.7), q(0.34, -0.58), hat);
    fill(
        p,
        vec![q(-0.29, -0.03), q(0.29, -0.03), q(0.25, -0.15), q(-0.25, -0.15)],
        rgb(140, 65, 185),
    );
    let gold = rgb(240, 200, 80);
    p.add(Shape::closed_line(
        vec![q(-0.07, -0.04), q(0.07, -0.04), q(0.07, -0.14), q(-0.07, -0.14)],
        Stroke::new(2.5 * w / 92.0, gold),
    ));
}

fn bats(f: &F) {
    let span = f.r.width() + 300.0 * f.s;
    for i in 0..(3 + f.n as u32) {
        let v = (50.0 + 60.0 * hash(i, 60)) * f.s;
        let x = f.r.left() - 150.0 * f.s + (hash(i, 61) * span + f.t * v) % span;
        let y = f.y(0.08 + 0.3 * hash(i, 62)) + (f.t * (1.0 + hash(i, 63)) + i as f32).sin() * 22.0 * f.s;
        let flap = if f.moving { (f.t * (9.0 + 4.0 * hash(i, 64)) + i as f32).sin() } else { 0.4 };
        bat(f.p, pos2(x, y), (18.0 + 14.0 * hash(i, 65)) * f.s, flap);
    }
}

fn bat(p: &Painter, c: Pos2, k: f32, flap: f32) {
    let col = rgb(58, 34, 78);
    let q = |x: f32, y: f32| c + vec2(x, y) * k;
    for side in [-1.0f32, 1.0] {
        let tip_y = -0.55 * flap;
        let sh = q(side * 0.12, -0.08);
        let tip = q(side * 1.1, tip_y - 0.15);
        tri(p, sh, tip, q(side * 0.78, 0.18 + tip_y * 0.3), col);
        tri(p, sh, q(side * 0.78, 0.18 + tip_y * 0.3), q(side * 0.45, 0.32 + tip_y * 0.2), col);
        tri(p, sh, q(side * 0.45, 0.32 + tip_y * 0.2), q(side * 0.15, 0.25), col);
        tri(p, q(side * 0.04, -0.42), q(side * 0.2, -0.32), q(side * 0.16, -0.58), col);
    }
    ellipse(p, q(0.0, 0.0), 0.18 * k, 0.3 * k, 0.0, col);
    p.circle_filled(q(0.0, -0.32), 0.16 * k, col);
    for dx in [-0.06f32, 0.06] {
        p.circle_filled(q(dx, -0.34), 0.035 * k, rgb(255, 80, 60));
    }
}

fn cobweb(f: &F, corner: Pos2, size: f32) {
    let c = al(rgb(220, 220, 235), 0.32);
    let rays = 7;
    let dir = |i: usize| {
        let a = PI / 2.0 + i as f32 / (rays - 1) as f32 * PI / 2.0;
        vec2(a.cos(), a.sin())
    };
    for i in 0..rays {
        line(f.p, vec![corner, corner + dir(i) * size], 1.0, c);
    }
    for ring in 1..7 {
        let rr = size * ring as f32 / 6.6;
        for i in 0..rays - 1 {
            let (a, b) = (corner + dir(i) * rr, corner + dir(i + 1) * rr);
            let mid = a + (b - a) * 0.5;
            let pulled = corner + (mid - corner) * 0.9;
            line(f.p, vec![a, pulled, b], 1.0, c);
        }
    }
}

fn spider(f: &F, x: f32) {
    let s = f.s;
    let drop = 130.0 * s + if f.moving { (f.t * 0.6).sin() * 40.0 * s } else { 0.0 };
    let body = pos2(x, f.r.top() + drop);
    line(f.p, vec![pos2(x, f.r.top()), body], 1.0, al(rgb(220, 220, 235), 0.5));
    let col = rgb(20, 12, 22);
    let wig = if f.moving { (f.t * 4.0).sin() * 0.15 } else { 0.0 };
    for side in [-1.0f32, 1.0] {
        for k in 0..4 {
            let a = -0.7 + k as f32 * 0.45 + wig * if k % 2 == 0 { 1.0 } else { -1.0 };
            let knee = body + vec2(side * (11.0 + 2.0 * k as f32), -6.0 + a * 12.0) * s;
            let foot = knee + vec2(side * 6.0, 9.0 + a * 4.0) * s;
            line(f.p, vec![body, knee, foot], 1.6 * s, col);
        }
    }
    ellipse(f.p, body + vec2(0.0, 4.0 * s), 8.0 * s, 10.0 * s, 0.0, col);
    f.p.circle_filled(body + vec2(0.0, -7.0 * s), 5.5 * s, col);
    for dx in [-2.0f32, 2.0] {
        f.p.circle_filled(body + vec2(dx, -8.0) * s, 1.1 * s, rgb(255, 90, 60));
    }
}

fn leaves(f: &F) {
    let palette = [rgb(230, 120, 30), rgb(200, 70, 30), rgb(160, 90, 40), rgb(235, 180, 50)];
    for (at, i, size, turn) in falling(f, 10 * f.n, (25.0, 50.0), 50.0, false) {
        let k = (5.0 + 5.0 * size) * f.s;
        let c = al(palette[i as usize % palette.len()], 0.75);
        ellipse(f.p, at, k, k * 0.45, turn, c);
        line(f.p, vec![at + rot(vec2(k, 0.0), turn), at + rot(vec2(k * 1.5, 0.0), turn)], 1.0, c);
    }
}

// ---------------------------------------------------------------- Valentine's Day

fn valentine(f: &F) {
    let (p, s) = (f.p, f.s);
    if f.on(Layer::Back) {
        for i in 0..6u32 {
            blob(p, pos2(f.x(hash(i, 70)), f.y(0.2 + 0.7 * hash(i, 71))), (120.0 + 120.0 * hash(i, 72)) * s, al(rgb(255, 80, 140), 0.08));
        }
    }
    if f.on(Layer::Fly) {
        for (at, i, size, _) in falling(f, 12 * f.n, (20.0, 40.0), 30.0, true) {
            let fade = ((at.y - f.r.top()) / f.r.height()).clamp(0.0, 1.0);
            let col = [rgb(255, 90, 140), rgb(255, 170, 200), rgb(230, 40, 80)][i as usize % 3];
            heart(p, at, (10.0 + 14.0 * size) * s, al(col, 0.7 * fade));
        }
    }
    if f.on(Layer::Top) {
        valentine_string(f);
    }
    if !f.on(Layer::Scene) {
        return;
    }
    // Two bunches of heart balloons, at either end, the left one smaller.
    for (x, n, seed, k) in [(0.1, 3u32, 0u32, 0.72f32), (0.84, 5, 10, 1.0)] {
        let s = s * k;
        let anchor = pos2(f.fr(x), f.gy);
        for j in 0..n {
            let i = seed + j;
            let spread = (j as f32 - (n - 1) as f32 / 2.0) * 34.0 * s;
            let sw = if f.moving { (f.t * 0.9 + i as f32).sin() * 8.0 * s } else { 0.0 };
            let c = pos2(anchor.x + spread * 1.2 + sw, anchor.y - (170.0 + 60.0 * hash(i, 73)) * s);
            let mid = pos2(anchor.x + spread * 0.5, anchor.y - 70.0 * s);
            line(p, vec![anchor, mid, c + vec2(0.0, 30.0 * s)], 1.2, al(rgb(255, 220, 230), 0.6));
            let col = [rgb(235, 45, 85), rgb(255, 110, 160), rgb(210, 30, 60), rgb(255, 160, 190)][i as usize % 4];
            heart(p, c, 60.0 * s, col);
            ellipse(p, c + vec2(-13.0, -12.0) * s, 6.0 * s, 3.5 * s, -0.6, al(Color32::WHITE, 0.45));
        }
    }
}

/// Hearts on a string along the top.
fn valentine_string(f: &F) {
    let (p, s) = (f.p, f.s);
    let palette = [rgb(230, 40, 80), rgb(255, 130, 170), rgb(255, 235, 240)];
    let string = al(rgb(255, 200, 215), 0.55);
    for (at, i, pts) in along_top(f, 3, 34.0 * s, 54.0 * s, 0.0) {
        if !pts.is_empty() {
            line(p, pts, 1.4 * s, string);
        }
        let sw = if f.moving { (f.t * 1.2 + i as f32 * 0.7).sin() * 3.0 * s } else { 0.0 };
        line(p, vec![at, at + vec2(sw, 12.0 * s)], 1.0, string);
        heart(p, at + vec2(sw, 20.0 * s), 24.0 * s, palette[i % palette.len()]);
    }
}

// ---------------------------------------------------------------- Women's Day

fn womens_day(f: &F) {
    let (p, s) = (f.p, f.s);
    if f.on(Layer::Top) {
        mimosa(f);
    }
    if f.on(Layer::Fly) {
        for (at, i, size, turn) in falling(f, 12 * f.n, (14.0, 32.0), 40.0, false) {
            let k = (4.0 + 4.0 * size) * s;
            let col = [rgb(255, 160, 190), rgb(250, 120, 160), rgb(255, 220, 230)][i as usize % 3];
            ellipse(p, at, k, k * 0.55, turn, al(col, 0.7));
        }
    }
    if !f.on(Layer::Scene) {
        return;
    }
    let palette = [
        rgb(235, 55, 85),
        rgb(250, 125, 165),
        rgb(250, 205, 65),
        rgb(170, 95, 215),
        rgb(245, 240, 235),
    ];
    // A meadow: a far hill speckled with flowers, the near grass with
    // little ones all along, tulips standing where there's room.
    let w = f.r.width();
    let far = |x: f32| f.gy - 32.0 * s - 14.0 * s * (x / w * TAU * 1.1 + 1.3).sin();
    ground(f, far, al(rgb(80, 125, 65), 0.35));
    let mut x = f.r.left();
    let mut i = 0u32;
    while x < f.r.right() {
        let y = far(x) + (4.0 + 22.0 * hash(i, 160)) * s;
        p.circle_filled(pos2(x, y), (1.6 + 1.6 * hash(i, 161)) * s, al(palette[i as usize % palette.len()], 0.75));
        x += (7.0 + 10.0 * hash(i, 162)) * s;
        i += 1;
    }
    let near = |x: f32| f.gy - 5.0 * s * (x * 0.01 / s).sin();
    ground(f, near, al(rgb(45, 95, 40), 0.75));
    let mut x = f.r.left();
    let mut i = 0u32;
    while x < f.r.right() {
        let h = (10.0 + 18.0 * hash(i, 163)) * s;
        let sw = if f.moving { (f.t * 1.1 + x * 0.02).sin() * 2.5 * s } else { 0.0 };
        let base = near(x) + 3.0 * s;
        let col = mix(rgb(65, 135, 55), rgb(125, 195, 85), hash(i, 164));
        tri(p, pos2(x - 2.4 * s, base), pos2(x + 2.4 * s, base), pos2(x + sw + (hash(i, 165) - 0.5) * 8.0 * s, base - h), col);
        x += (5.0 + 4.0 * hash(i, 166)) * s;
        i += 1;
    }
    let mut x = f.r.left() + 20.0 * s;
    let mut i = 0u32;
    while x < f.r.right() {
        let h = (14.0 + 26.0 * hash(i, 167)) * s;
        let sw = if f.moving { (f.t * 0.9 + i as f32).sin() * 2.0 * s } else { 0.0 };
        let base = pos2(x, near(x) + 4.0 * s);
        let head = base + vec2(sw, -h);
        line(p, vec![base, head], 1.6 * s, rgb(70, 140, 60));
        let col = [rgb(255, 255, 255), rgb(255, 200, 220), rgb(200, 170, 255), rgb(255, 230, 120)][i as usize % 4];
        daisy(p, head, (5.0 + 3.0 * hash(i, 168)) * s, col);
        x += (26.0 + 40.0 * hash(i, 169)) * s;
        i += 1;
    }
    for (x, n, seed) in [(0.2, 5u32, 7u32), (0.5, 1, 40), (0.78, 7, 20), (0.98, 1, 41)] {
        for j in 0..n {
            let i = seed + j;
            let bx = f.fr(x) + (j as f32 - (n - 1) as f32 / 2.0) * 34.0 * s;
            let h = (110.0 + 90.0 * hash(i, 80)) * s;
            let sw = if f.moving { (f.t * 0.8 + i as f32).sin() * 4.0 * s } else { 0.0 };
            // Leaves all one way within a bed: never crossing a neighbour's.
            let side = if x < 0.5 { -1.0 } else { 1.0 };
            tulip(p, pos2(bx, f.gy + 4.0 * s), h, sw, palette[i as usize % palette.len()], s, hash(i, 81), side);
        }
    }
}

/// A little flower: petals round a yellow middle.
fn daisy(p: &Painter, c: Pos2, r: f32, col: Color32) {
    for k in 0..6 {
        let a = k as f32 / 6.0 * TAU;
        ellipse(p, c + vec2(a.cos(), a.sin()) * r * 0.62, r * 0.5, r * 0.26, a, col);
    }
    p.circle_filled(c, r * 0.34, rgb(250, 200, 50));
}

#[allow(clippy::too_many_arguments)]
fn tulip(p: &Painter, base: Pos2, h: f32, sw: f32, col: Color32, s: f32, lean: f32, side: f32) {
    let green = rgb(70, 145, 70);
    let top = base + vec2(sw + (lean - 0.5) * 12.0 * s, -h);
    let mid = base + vec2((lean - 0.5) * 4.0 * s, -h * 0.5);
    // One leaf from the foot of the stem, leaning out.
    let leaf_h = h * 0.2;
    let a = side * 0.22;
    ellipse(p, base + rot(vec2(0.0, -leaf_h), a) + vec2(side * 4.0 * s, 0.0), 4.5 * s, leaf_h, a, mix(green, Color32::BLACK, 0.12));
    line(p, vec![base, mid, top], 3.0 * s, green);
    // The cup, its petals rising from within it.
    let c = top + vec2(0.0, -11.0 * s);
    let q = |x: f32, y: f32| c + vec2(x, y) * s;
    let (rx, ry) = (11.0, 14.0);
    ellipse(p, c, rx * s, ry * s, 0.0, mix(col, Color32::BLACK, 0.2));
    let side_c = mix(col, Color32::BLACK, 0.08);
    tri(p, q(-rx, 0.0), q(2.0, 3.0), q(-9.5, -23.0), side_c);
    tri(p, q(rx, 0.0), q(-2.0, 3.0), q(9.5, -23.0), side_c);
    tri(p, q(-6.5, -2.0), q(6.5, -2.0), q(0.0, -25.0), col);
    ellipse(p, q(-4.0, -2.0), 2.2 * s, 7.0 * s, 0.1, al(Color32::WHITE, 0.25));
}

fn mimosa(f: &F) {
    let (p, s) = (f.p, f.s);
    let start = pos2(f.r.right() + 10.0 * s, f.r.top() + 30.0 * s);
    let sway = if f.moving { (f.t * 0.6).sin() * 4.0 * s } else { 0.0 };
    let branch = |k: f32| start + vec2(-340.0 * k, 150.0 * k - 60.0 * k * k) * s + vec2(sway * k, 0.0);
    let stem: Vec<Pos2> = (0..=20).map(|i| branch(i as f32 / 20.0)).collect();
    line(p, stem, 3.0 * s, rgb(95, 110, 55));
    for i in 0..9u32 {
        let k = 0.12 + i as f32 * 0.1;
        let at = branch(k);
        let dir = rot(vec2(-1.0, 0.0), if i % 2 == 0 { -0.9 } else { 0.9 } + (hash(i, 90) - 0.5) * 0.5);
        let end = at + dir * (40.0 + 30.0 * hash(i, 91)) * s;
        // Feathery leaves.
        let leaf_end = at + rot(dir, if i % 2 == 0 { 1.2 } else { -1.2 }) * 55.0 * s;
        line(p, vec![at, leaf_end], 1.4 * s, al(rgb(110, 150, 75), 0.85));
        for j in 1..9 {
            let q = at + (leaf_end - at) * (j as f32 / 9.0);
            let n = rot((leaf_end - at).normalized(), PI / 2.0) * 6.0 * s;
            line(p, vec![q - n, q + n], 1.0, al(rgb(120, 165, 80), 0.7));
        }
        line(p, vec![at, end], 1.6 * s, rgb(100, 115, 60));
        // Fluffy yellow balls.
        for j in 0..7u32 {
            let q = at + (end - at) * (0.3 + 0.7 * hash(i * 10 + j, 92)) + vec2(hash(i * 10 + j, 93) - 0.5, hash(i * 10 + j, 94) - 0.5) * 18.0 * s;
            let r = (4.5 + 2.5 * hash(i * 10 + j, 95)) * s;
            p.circle_filled(q, r, rgb(240, 200, 30));
            p.circle_filled(q + vec2(-r * 0.25, -r * 0.25), r * 0.6, rgb(255, 230, 90));
        }
    }
}

// ---------------------------------------------------------------- Easter

const EASTER: [Color32; 6] = [
    Color32::from_rgb(240, 90, 90),
    Color32::from_rgb(90, 160, 240),
    Color32::from_rgb(250, 200, 70),
    Color32::from_rgb(160, 110, 220),
    Color32::from_rgb(100, 200, 140),
    Color32::from_rgb(250, 140, 190),
];

fn easter(f: &F) {
    let (p, s) = (f.p, f.s);
    let palette = EASTER;
    if f.on(Layer::Top) {
        easter_top(f);
    }
    if f.on(Layer::Fly) {
        for (at, i, size, turn) in falling(f, 8 * f.n, (12.0, 28.0), 40.0, false) {
            let k = (4.0 + 4.0 * size) * s;
            ellipse(p, at, k, k * 0.55, turn, al(palette[i as usize % palette.len()], 0.55));
        }
    }
    if !f.on(Layer::Scene) {
        return;
    }
    ground(f, |x| f.gy - 6.0 * s * (x * 0.009 / s).sin(), al(rgb(60, 120, 50), 0.75));
    // Grass blades.
    let mut x = f.r.left();
    let mut i = 0u32;
    while x < f.r.right() {
        let h = (12.0 + 22.0 * hash(i, 100)) * s;
        let sw = if f.moving { (f.t * 1.1 + x * 0.02).sin() * 3.0 * s } else { 0.0 };
        let base = f.gy - 6.0 * s * (x * 0.009 / s).sin() + 2.0 * s;
        let col = mix(rgb(70, 140, 55), rgb(130, 200, 90), hash(i, 101));
        tri(p, pos2(x - 2.5 * s, base), pos2(x + 2.5 * s, base), pos2(x + sw + (hash(i, 102) - 0.5) * 8.0 * s, base - h), col);
        x += (5.0 + 4.0 * hash(i, 103)) * s;
        i += 1;
    }
    for (j, (x, ry, tilt)) in [(0.14, 30.0, -0.2), (0.19, 24.0, 0.15), (0.23, 28.0, 0.3), (-0.3, 32.0, -0.1), (-0.45, 26.0, 0.25), (-0.92, 30.0, -0.25)]
        .into_iter()
        .enumerate()
    {
        let j = j as u32;
        let x = if x < 0.0 { f.fr(-x) } else { f.x(x) };
        let c = pos2(x, f.gy - ry * 0.7 * s);
        egg(p, c, ry * 0.74 * s, ry * s, tilt, palette[j as usize % palette.len()], palette[(j as usize + 2) % palette.len()], j % 4);
    }
    chick(f, pos2(f.fr(0.7), f.gy - 4.0 * s));
}

fn easter_top(f: &F) {
    let (p, s) = (f.p, f.s);
    let palette = EASTER;
    // Pussy willow twigs at the top right, bunting along the top.
    for (k, ang) in [(0u32, 2.1f32), (1, 2.35), (2, 1.85)] {
        willow(f, pos2(f.r.right() - (20.0 + 40.0 * k as f32) * s, f.r.top()), ang, (180.0 + 60.0 * k as f32) * s, k);
    }
    let string = al(rgb(240, 230, 210), 0.5);
    for (at, i, pts) in along_top(f, 3, 28.0 * s, 44.0 * s, 0.0) {
        if at.x > f.r.right() - 180.0 * s {
            continue;
        }
        if !pts.is_empty() {
            line(p, pts, 1.3 * s, string);
        }
        let sw = if f.moving { (f.t * 1.2 + i as f32).sin() * 3.0 * s } else { 0.0 };
        tri(p, at + vec2(-14.0 * s, 0.0), at + vec2(14.0 * s, 0.0), at + vec2(sw, 34.0 * s), al(palette[i % palette.len()], 0.9));
    }
}

/// Half the width of an egg at `y` (from its middle), or none outside.
fn egg_half(rx: f32, ry: f32, y: f32) -> f32 {
    let sn = (y / ry).clamp(-1.0, 1.0);
    let w = rx * (1.0 - sn * sn).sqrt();
    if sn < 0.0 { w * (1.0 + 0.18 * sn) } else { w }
}

fn egg_band(c: Pos2, rx: f32, ry: f32, tilt: f32, y0: f32, y1: f32) -> Vec<Pos2> {
    let n = 8;
    let mut pts = Vec::new();
    for i in 0..=n {
        let y = y0 + (y1 - y0) * i as f32 / n as f32;
        pts.push(c + rot(vec2(egg_half(rx, ry, y), y), tilt));
    }
    for i in (0..=n).rev() {
        let y = y0 + (y1 - y0) * i as f32 / n as f32;
        pts.push(c + rot(vec2(-egg_half(rx, ry, y), y), tilt));
    }
    pts
}

#[allow(clippy::too_many_arguments)]
fn egg(p: &Painter, c: Pos2, rx: f32, ry: f32, tilt: f32, base: Color32, deco: Color32, pattern: u32) {
    fill(p, egg_band(c, rx, ry, tilt, -ry, ry), base);
    let q = |x: f32, y: f32| c + rot(vec2(x, y), tilt);
    match pattern {
        0 => {
            for (a, b) in [(-0.45, -0.3), (0.1, 0.28)] {
                fill(p, egg_band(c, rx, ry, tilt, a * ry, b * ry), deco);
            }
        }
        1 => {
            fill(p, egg_band(c, rx, ry, tilt, -0.15 * ry, 0.2 * ry), deco);
            let n = 6;
            for i in 0..n {
                let x0 = -rx + 2.0 * rx * i as f32 / n as f32;
                let x1 = x0 + 2.0 * rx / n as f32;
                tri(p, q(x0, -0.15 * ry), q(x1, -0.15 * ry), q((x0 + x1) / 2.0, 0.02 * ry), base);
            }
        }
        2 => {
            for i in 0..9u32 {
                let y = (hash(i, 110) * 1.5 - 0.7) * ry;
                let x = (hash(i, 111) * 2.0 - 1.0) * egg_half(rx, ry, y) * 0.7;
                p.circle_filled(q(x, y), rx * 0.12, deco);
            }
        }
        _ => {
            fill(p, egg_band(c, rx, ry, tilt, -0.05 * ry, 0.12 * ry), deco);
            for y in [-0.45f32, 0.45] {
                for x in [-0.4f32, 0.0, 0.4] {
                    p.circle_filled(q(x * egg_half(rx, ry, y * ry), y * ry), rx * 0.1, Color32::WHITE);
                }
            }
        }
    }
    ellipse(p, q(-rx * 0.38, -ry * 0.4), rx * 0.14, ry * 0.24, tilt + 0.3, al(Color32::WHITE, 0.35));
}

fn chick(f: &F, base: Pos2) {
    let (p, s) = (f.p, f.s);
    let yellow = rgb(255, 215, 70);
    let bob = if f.moving { (f.t * 2.2).sin().max(0.0) * 4.0 * s } else { 0.0 };
    let body = base + vec2(0.0, -22.0 * s - bob);
    p.circle_filled(body, 17.0 * s, yellow);
    let head = body + vec2(10.0 * s, -18.0 * s);
    p.circle_filled(head, 11.0 * s, yellow);
    ellipse(p, body + vec2(-5.0 * s, 2.0 * s), 9.0 * s, 6.0 * s, -0.4, mix(yellow, rgb(230, 160, 40), 0.5));
    tri(p, head + vec2(9.0, -2.0) * s, head + vec2(9.0, 4.0) * s, head + vec2(17.0, 1.0) * s, rgb(240, 130, 40));
    p.circle_filled(head + vec2(4.0, -3.0) * s, 1.8 * s, rgb(30, 30, 30));
    // In half a shell.
    let shell = rgb(245, 240, 230);
    let c = base + vec2(0.0, -10.0 * s);
    fill(p, egg_band(c, 22.0 * s, 26.0 * s, 0.0, 0.0, 26.0 * s), shell);
    for i in 0..6 {
        let x0 = -22.0 + i as f32 * 44.0 / 6.0;
        tri(p, c + vec2(x0, 1.0) * s, c + vec2(x0 + 44.0 / 6.0, 1.0) * s, c + vec2(x0 + 22.0 / 6.0, -7.0) * s, shell);
    }
}

fn willow(f: &F, from: Pos2, ang: f32, len: f32, seed: u32) {
    let (p, s) = (f.p, f.s);
    let sway = if f.moving { (f.t * 0.5 + seed as f32).sin() * 0.03 } else { 0.0 };
    let dir = vec2((ang + sway).cos(), (ang + sway).sin());
    let bend = rot(dir, PI / 2.0) * 0.15;
    let at = |k: f32| from + (dir * k + bend * k * k) * len;
    let pts: Vec<Pos2> = (0..=16).map(|i| at(i as f32 / 16.0)).collect();
    line(p, pts, 2.2 * s, rgb(120, 70, 50));
    for i in 0..9u32 {
        let k = 0.15 + i as f32 * 0.095;
        let q = at(k);
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let out = rot(dir, side * 0.6);
        let c = q + out * 6.0 * s;
        ellipse(p, c, 7.0 * s, 4.5 * s, out.angle(), rgb(225, 222, 230));
        ellipse(p, q + out * 1.5 * s, 3.0 * s, 2.0 * s, out.angle(), rgb(150, 85, 60));
    }
}

// ---------------------------------------------------------------- Cosmonautics Day

fn space(f: &F) {
    let (p, s) = (f.p, f.s);
    match f.layer {
        Layer::Back => {}
        Layer::Scene => return planet(f),
        Layer::Top => return,
        Layer::Fly => {
            shooting_stars(f);
            return rocket(f);
        }
    }
    for (i, c) in [(0u32, rgb(110, 80, 220)), (1, rgb(60, 120, 230)), (2, rgb(200, 80, 200))] {
        blob(p, pos2(f.x(0.2 + 0.3 * i as f32), f.y(0.25 + 0.25 * hash(i, 120))), 320.0 * s, al(c, 0.1));
    }
    for i in 0..140u32 {
        let at = pos2(f.x(hash(i, 121)), f.y(hash(i, 122) * 0.92));
        let tw = if f.moving && i % 2 == 0 {
            0.3 + 0.7 * (((f.t * (1.0 + 2.0 * hash(i, 123)) + hash(i, 124) * 20.0).sin() + 1.0) / 2.0)
        } else {
            0.8
        };
        let r = (0.6 + 1.4 * hash(i, 125)) * s;
        p.circle_filled(at, r, al(rgb(235, 240, 255), 0.75 * tw));
        if hash(i, 126) > 0.93 {
            let k = r * 5.0 * tw;
            let c = al(rgb(235, 240, 255), 0.5 * tw);
            line(p, vec![at - vec2(k, 0.0), at + vec2(k, 0.0)], 1.0, c);
            line(p, vec![at - vec2(0.0, k), at + vec2(0.0, k)], 1.0, c);
        }
    }
    // A small moon.
    let moon = pos2(f.x(0.3), f.y(0.14));
    blob(p, moon, 60.0 * s, al(rgb(200, 210, 255), 0.15));
    p.circle_filled(moon, 22.0 * s, rgb(210, 214, 230));
    p.circle_filled(moon + vec2(-6.0, -4.0) * s, 5.0 * s, rgb(185, 190, 210));
    p.circle_filled(moon + vec2(8.0, 7.0) * s, 3.5 * s, rgb(185, 190, 210));
}

/// A ringed planet with a satellite round it.
fn planet(f: &F) {
    let (p, s) = (f.p, f.s);
    let c = pos2(f.fr(0.8), f.y(0.7));
    let r = 84.0 * s;
    let ring = |from: f32, to: f32| -> Vec<Pos2> {
        (0..=24)
            .map(|i| {
                let a = from + (to - from) * i as f32 / 24.0;
                c + rot(vec2(a.cos() * r * 1.8, a.sin() * r * 0.42), -0.25)
            })
            .collect()
    };
    let ring_c = al(rgb(230, 200, 255), 0.75);
    let orbit = if f.moving { f.t * 0.35 } else { 2.2 };
    let sat = c + vec2(orbit.cos() * r * 1.6, orbit.sin() * r * 0.75);
    if orbit.sin() < 0.0 {
        satellite(p, sat, s);
    }
    line(p, ring(PI, TAU), 6.0 * s, ring_c);
    blob(p, c, r * 1.8, al(rgb(140, 100, 255), 0.2));
    p.circle_filled(c, r, rgb(105, 75, 195));
    p.circle_filled(c + vec2(-r * 0.12, -r * 0.12), r * 0.86, rgb(135, 105, 225));
    for (dy, h) in [(-0.35, 0.1), (0.05, 0.14), (0.4, 0.08)] {
        let y = dy * r;
        let half = (r * r * 0.74 - y * y).max(0.0).sqrt();
        ellipse(p, c + vec2(-r * 0.1, y), half, h * r, 0.0, al(rgb(170, 140, 245), 0.6));
    }
    line(p, ring(0.0, PI), 6.0 * s, ring_c);
    if orbit.sin() >= 0.0 {
        satellite(p, sat, s);
    }
}

fn satellite(p: &Painter, c: Pos2, s: f32) {
    let panel = rgb(70, 110, 200);
    for dx in [-1.0f32, 1.0] {
        p.rect_filled(Rect::from_center_size(c + vec2(dx * 16.0 * s, 0.0), vec2(18.0, 8.0) * s), 1.0, panel);
        line(p, vec![c + vec2(dx * 7.0 * s, 0.0), c + vec2(dx * 4.0 * s, 0.0)], 1.5 * s, rgb(200, 200, 210));
    }
    p.circle_filled(c, 5.5 * s, rgb(215, 215, 225));
    line(p, vec![c, c + vec2(4.0, -11.0) * s], 1.2 * s, rgb(215, 215, 225));
}

fn rocket(f: &F) {
    let (p, s) = (f.p, f.s);
    let u = if f.moving { (f.t / 26.0 + 0.45).fract() } else { 0.45 };
    let from = pos2(f.r.left() - 120.0 * s, f.y(0.78));
    let to = pos2(f.r.right() + 120.0 * s, f.y(0.08));
    let at = |u: f32| from + (to - from) * u + vec2(0.0, -80.0 * s * 4.0 * u * (1.0 - u));
    let c = at(u);
    let dir = at(u + 0.002) - c;
    let ang = dir.y.atan2(dir.x);
    // Smoke left behind.
    for k in 1..14 {
        let back = u - k as f32 * 0.008;
        if back < 0.0 {
            break;
        }
        let a = 1.0 - k as f32 / 14.0;
        p.circle_filled(at(back), (3.0 + 5.0 * (1.0 - a)) * s, al(rgb(220, 220, 235), 0.25 * a));
    }
    let q = |x: f32, y: f32| c + rot(vec2(x, y) * s, ang);
    let flick = if f.moving { (f.t * 30.0).sin() * 5.0 } else { 0.0 };
    tri(p, q(-28.0, -8.0), q(-28.0, 8.0), q(-56.0 - flick, 0.0), rgb(255, 140, 40));
    tri(p, q(-28.0, -5.0), q(-28.0, 5.0), q(-44.0 - flick * 0.6, 0.0), rgb(255, 230, 120));
    blob(p, q(-34.0, 0.0), 30.0 * s, al(rgb(255, 160, 60), 0.35));
    let red = rgb(220, 50, 60);
    tri(p, q(-28.0, -11.0), q(-12.0, -11.0), q(-36.0, -26.0), red);
    tri(p, q(-28.0, 11.0), q(-12.0, 11.0), q(-36.0, 26.0), red);
    fill(
        p,
        vec![q(-30.0, -12.0), q(16.0, -12.0), q(32.0, -6.0), q(42.0, 0.0), q(32.0, 6.0), q(16.0, 12.0), q(-30.0, 12.0)],
        rgb(235, 238, 245),
    );
    fill(p, vec![q(22.0, -9.0), q(32.0, -6.0), q(42.0, 0.0), q(32.0, 6.0), q(22.0, 9.0)], red);
    fill(p, vec![q(-30.0, -12.0), q(16.0, -12.0), q(16.0, -6.0), q(-30.0, -6.0)], al(rgb(150, 160, 190), 0.35));
    p.circle_filled(q(4.0, 0.0), 6.5 * s, rgb(200, 205, 215));
    p.circle_filled(q(4.0, 0.0), 4.6 * s, rgb(70, 140, 230));
    p.circle_filled(q(2.6, -1.5), 1.5 * s, al(Color32::WHITE, 0.7));
}

fn shooting_stars(f: &F) {
    if !f.moving {
        return;
    }
    for i in 0..(f.n as u32 + 1) {
        let period = 5.0 + 6.0 * hash(i, 130);
        let cycle = ((f.t + hash(i, 131) * period) / period).floor() as u32;
        let k = ((f.t + hash(i, 131) * period) % period) / 0.9;
        if k > 1.0 {
            continue;
        }
        let seed = i * 1000 + cycle;
        let start = pos2(f.x(0.1 + 0.8 * hash(seed, 132)), f.y(0.05 + 0.35 * hash(seed, 133)));
        let dir = rot(vec2(1.0, 0.0), 0.35 + 0.3 * hash(seed, 134));
        let head = start + dir * 260.0 * f.s * k;
        let tail = head - dir * 90.0 * f.s;
        let a = (1.0 - k) * 0.9;
        line(f.p, vec![tail, head], 1.6 * f.s, al(rgb(235, 240, 255), a));
        f.p.circle_filled(head, 2.0 * f.s, al(Color32::WHITE, a));
    }
}

// ---------------------------------------------------------------- buttons

static NOW: AtomicU8 = AtomicU8::new(0);

/// What buttons are dressed for this frame.
pub fn set_now(h: Option<Festive>) {
    let v = match h {
        Some(Festive::NewYear) => 1,
        Some(Festive::Valentine) => 2,
        Some(Festive::WomensDay) => 3,
        Some(Festive::Easter) => 4,
        Some(Festive::Cosmonautics) => 5,
        Some(Festive::Halloween) => 6,
        _ => 0,
    };
    NOW.store(v, Ordering::Relaxed);
}

/// A button dressed for the holiday: a snow cap, a cobweb in the corner,
/// a heart, a sprig of mimosa, an egg or a sparkle.
pub fn adorn(p: &Painter, r: Rect) {
    let h = r.height();
    let corner = r.right_top();
    let k = (h * 0.52).clamp(12.0, 26.0);
    match NOW.load(Ordering::Relaxed) {
        1 => {
            let rad = (h / 2.0).min(14.0);
            let (x0, x1) = (r.left() + rad * 0.55, r.right() - rad * 0.55);
            let y = r.top();
            let white = rgb(246, 249, 255);
            let shade = al(rgb(170, 190, 235), 0.6);
            // A drift: lumps piled on a band, with icicles hanging.
            let n = ((x1 - x0) / 11.0).max(2.0) as u32;
            let seed = (r.left() * 7.0 + r.top() * 13.0) as u32;
            let lumps: Vec<(f32, f32)> = (0..n)
                .map(|i| {
                    let cx = x0 + (x1 - x0) * (i as f32 + 0.5) / n as f32;
                    (cx, 5.0 + 3.0 * hash(seed + i, 140))
                })
                .collect();
            for &(cx, rr) in &lumps {
                p.circle_filled(pos2(cx, y + 1.5), rr, shade);
            }
            p.rect_filled(Rect::from_min_max(pos2(x0, y - 3.0), pos2(x1, y + 5.0)), 4.0, shade);
            for (u, len) in [(0.18, 9.0), (0.43, 5.0), (0.76, 7.0)] {
                let x = x0 + (x1 - x0) * u;
                tri(p, pos2(x - 2.6, y + 3.0), pos2(x + 2.6, y + 3.0), pos2(x, y + 3.0 + len), al(rgb(220, 235, 255), 0.95));
            }
            p.rect_filled(Rect::from_min_max(pos2(x0, y - 3.5), pos2(x1, y + 3.5)), 4.0, white);
            for &(cx, rr) in &lumps {
                p.circle_filled(pos2(cx, y - 1.0), rr, white);
            }
        }
        2 => {
            let c = corner + vec2(-3.0, 3.0);
            heart(p, c, k + 3.0, Color32::WHITE);
            heart(p, c, k, rgb(235, 50, 95));
        }
        3 => {
            let at = corner + vec2(-2.0, 2.0);
            let green = rgb(110, 155, 75);
            for a in [2.2f32, 2.75] {
                let end = at + vec2(a.cos(), a.sin()) * k * 1.3;
                line(p, vec![at, end], 1.6, rgb(60, 95, 40));
                for j in 1..6 {
                    let q = at + (end - at) * (j as f32 / 6.0);
                    let n = rot((end - at).normalized(), PI / 2.0) * 3.5;
                    line(p, vec![q - n, q + n], 1.2, green);
                }
            }
            for i in 0..5u32 {
                let q = at + vec2(-hash(i, 150) * k * 0.9, hash(i, 151) * k * 0.6) + vec2(-2.0, 0.0);
                let rr = 3.0 + 1.6 * hash(i, 152);
                p.circle_filled(q, rr + 0.8, rgb(150, 105, 10));
                p.circle_filled(q, rr, rgb(240, 200, 30));
                p.circle_filled(q + vec2(-0.6, -0.6), rr * 0.55, rgb(255, 232, 100));
            }
        }
        4 => {
            let c = corner + vec2(-k * 0.35, k * 0.2);
            let (rx, ry) = (k * 0.36, k * 0.48);
            fill(p, egg_band(c, rx + 1.2, ry + 1.2, 0.4, -ry - 1.2, ry + 1.2), Color32::WHITE);
            fill(p, egg_band(c, rx, ry, 0.4, -ry, ry), EASTER[3]);
            fill(p, egg_band(c, rx, ry, 0.4, -0.12 * ry, 0.18 * ry), EASTER[2]);
        }
        5 => {
            let c = corner + vec2(-3.0, 2.0);
            let gold = rgb(255, 240, 190);
            let pts: Vec<Pos2> = (0..8)
                .map(|i| {
                    let a = i as f32 * PI / 4.0;
                    c + vec2(a.cos(), a.sin()) * if i % 2 == 0 { k * 0.6 } else { k * 0.14 }
                })
                .collect();
            blob(p, c, k, al(gold, 0.35));
            fan(p, c, &pts, gold);
            p.circle_filled(c + vec2(-k * 0.7, k * 0.5), 1.5, gold);
        }
        6 => {
            let size = (h * 0.8).clamp(16.0, 30.0);
            let c = al(rgb(235, 235, 245), 0.6);
            let dir = |i: u32| {
                let a = PI / 2.0 + i as f32 / 3.0 * PI / 2.0;
                vec2(a.cos(), a.sin())
            };
            let o = corner + vec2(-1.0, 1.0);
            for i in 0..4 {
                line(p, vec![o, o + dir(i) * size], 1.0, c);
            }
            for ring in 1..4 {
                let rr = size * ring as f32 / 3.4;
                for i in 0..3 {
                    let (a, b) = (o + dir(i) * rr, o + dir(i + 1) * rr);
                    line(p, vec![a, o + ((a + (b - a) * 0.5) - o) * 0.88, b], 1.0, c);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(date(days(2026, 12, 2)), (2026, 12, 2));
        assert_eq!(date(days(2028, 2, 29)), (2028, 2, 29));
        // Easter 2027: western March 28, orthodox May 2.
        assert_eq!(date(easter_west(2027)), (2027, 3, 28));
        assert_eq!(date(easter_east(2027)), (2027, 5, 2));
        assert_eq!(date(easter_east(2026)), (2026, 4, 12));
        let at = |y, m, d| on(days(y, m, d));
        assert_eq!(at(2026, 12, 31), Some(Festive::NewYear));
        assert_eq!(at(2027, 1, 13), Some(Festive::NewYear));
        assert_eq!(at(2027, 2, 14), Some(Festive::Valentine));
        assert_eq!(at(2027, 3, 8), Some(Festive::WomensDay));
        assert_eq!(at(2027, 4, 12), Some(Festive::Cosmonautics));
        assert_eq!(at(2027, 4, 30), Some(Festive::Easter));
        assert_eq!(at(2027, 3, 25), Some(Festive::Easter));
        assert_eq!(at(2026, 10, 31), Some(Festive::Halloween));
        assert_eq!(at(2026, 7, 1), None);
        assert_eq!(at(2026, 12, 2), None);
    }
}
