//! What hangs in the air before a game's art, in the art's own colours:
//! embers, dust, fog or fireflies. By the colours themselves unless one is
//! chosen: fire is warm, fog is cold.

use std::f32::consts::TAU;

use egui::{Color32, Painter, Rect, Vec2, pos2, vec2};

use super::card::lerp;
use super::festive::hash;
use crate::config::Mood;

/// The one for art of this colour.
pub fn of(color: Color32) -> Mood {
    let (h, s, _) = crate::images::hsv(color);
    match h * 360.0 {
        _ if s < 0.18 => Mood::Dust,
        h if !(50.0..330.0).contains(&h) => Mood::Embers,
        h if h < 170.0 => Mood::Fireflies,
        h if h < 275.0 => Mood::Fog,
        _ => Mood::Dust,
    }
}

/// Draw it over `r` at `t` seconds, `a` of it there; `push`: how far the
/// art lags, in screens (what is nearer moves more). `front`: those that
/// pass before the cards and the shade under the words, else the others.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &Painter, r: Rect, mood: Mood, color: Color32, t: f64, a: f32, push: Vec2, front: bool) {
    if a <= 0.01 {
        return;
    }
    let s = r.height() / 900.0;
    let t = t as f32;
    // Bright enough to be seen on the darkened art.
    let (h, sat, _) = crate::images::hsv(color);
    let light = crate::images::from_hsv(h, sat.min(0.75), 1.0);
    // The `i`th's place on its way, 0…1 across and along, wrapped.
    let across = |i: u32, x: f32, near: f32| {
        let x = (hash(i, 4) + x - push.x * near).rem_euclid(1.0);
        r.left() + (x * 1.1 - 0.05) * r.width()
    };
    let along = |i: u32, y: f32, near: f32| {
        let y = (hash(i, 3) + y - push.y * near).rem_euclid(1.0);
        (y, r.top() + (y * 1.1 - 0.05) * r.height())
    };
    // Added to what is behind, as light is.
    let glow = |c: Color32, a: f32| {
        let c = c.gamma_multiply(a.clamp(0.0, 1.0));
        Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), 0)
    };
    // Of the fog more: it lies low, where the words are.
    let share = if mood == Mood::Fog { 0.56 } else { 0.4 };
    let here = |i: &u32| (hash(*i, 9) < share) == front;
    match mood {
        Mood::Off | Mood::Auto => {}
        Mood::Embers => {
            let hot = lerp(light, Color32::from_rgb(255, 150, 60), 0.75);
            for i in (0..64).filter(here) {
                let near = 0.6 + hash(i, 2);
                let sway = (t * (0.5 + hash(i, 5)) + i as f32).sin() * 0.012;
                let (y, py) = along(i, -t * (0.018 + 0.035 * hash(i, 1)), near);
                let at = pos2(across(i, sway + t * 0.006, near), py);
                // Born low, dying on the way up, flickering.
                let life = (y * 1.5).min(1.0) * (0.65 + 0.35 * (t * (3.0 + 4.0 * hash(i, 6)) + i as f32).sin());
                let size = (1.5 + 2.8 * hash(i, 7)) * s;
                super::home::blob(p, at, size * 5.0, glow(hot, 0.40 * life * a));
                p.circle_filled(at, size, glow(hot, life * a));
            }
        }
        Mood::Dust => {
            for i in (0..90).filter(here) {
                let near = 0.4 + 1.2 * hash(i, 2);
                let x = t * (0.003 + 0.005 * hash(i, 1)) + (t * 0.2 + i as f32).sin() * 0.01;
                let y = (t * (0.12 + 0.1 * hash(i, 5)) + i as f32 * 2.0).sin() * 0.02 + t * 0.0015;
                let at = pos2(across(i, x, near), along(i, y, near).1);
                let seen = 0.5 + 0.5 * (t * (0.3 + 0.4 * hash(i, 6)) + i as f32 * 1.7).sin();
                p.circle_filled(at, (1.2 + 2.6 * hash(i, 7)) * s, glow(lerp(light, Color32::WHITE, 0.4), 0.8 * seen * a));
            }
        }
        Mood::Fireflies => {
            let c = lerp(light, Color32::from_rgb(225, 255, 130), 0.55);
            for i in (0..32).filter(here) {
                let near = 0.6 + hash(i, 2);
                let (u, v) = (0.13 + 0.12 * hash(i, 1), 0.11 + 0.13 * hash(i, 5));
                let x = (t * u + i as f32).sin() * 0.05 + (t * v * 1.7).sin() * 0.02;
                let y = (t * v + i as f32 * 3.0).cos() * 0.06;
                let at = pos2(across(i, x, near), along(i, y, near).1);
                // Lit for a while, dark for a while.
                let lit = ((t * (0.5 + 0.6 * hash(i, 6)) + hash(i, 7) * TAU).sin() * 1.4).clamp(0.0, 1.0);
                let size = (2.0 + 1.8 * hash(i, 8)) * s;
                super::home::blob(p, at, size * 9.0, glow(c, 0.42 * lit * a));
                p.circle_filled(at, size, glow(c, lit * a));
            }
        }
        Mood::Fog => {
            let c = lerp(light, Color32::from_rgb(200, 212, 232), 0.6);
            for i in (0..9).filter(here) {
                let near = 0.5 + hash(i, 2);
                let way = if i % 2 == 0 { 1.0 } else { -0.7 };
                let x = across(i, way * t * (0.004 + 0.004 * hash(i, 1)), near);
                // Thin where it comes in and goes out at the sides.
                let edge = (((x - r.left()) / r.width()).clamp(0.0, 1.0) * std::f32::consts::PI).sin().max(0.0);
                let y = r.top() + r.height() * (0.55 + 0.4 * hash(i, 3) + 0.02 * (t * 0.2 + i as f32).sin());
                let size = r.width() * (0.16 + 0.14 * hash(i, 7));
                super::home::blob(p, pos2(x, y) + vec2(0.0, -push.y * near), size, c.gamma_multiply(0.26 * edge * a));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_the_colours() {
        let c = Color32::from_rgb;
        assert_eq!(of(c(220, 80, 30)), Mood::Embers);
        assert_eq!(of(c(200, 30, 60)), Mood::Embers);
        assert_eq!(of(c(60, 170, 70)), Mood::Fireflies);
        assert_eq!(of(c(60, 110, 200)), Mood::Fog);
        assert_eq!(of(c(128, 125, 130)), Mood::Dust);
    }
}
