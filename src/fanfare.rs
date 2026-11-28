//! The sound of an achievement, by how rare it is: little bell tunes made
//! here (no files to ship), from two soft notes for a common one to a
//! fanfare for a legendary one or a platinum cup.

use std::f32::consts::TAU;
use std::num::{NonZeroU16, NonZeroU32};

use crate::shine::Rarity;

const RATE: u32 = 44_100;

/// One struck note: when (s), its pitch (Hz), how long it rings and how
/// loud.
struct Note(f32, f32, f32, f32);

const C5: f32 = 523.25;
const E5: f32 = 659.25;
const G5: f32 = 783.99;
const A5: f32 = 880.0;
const B5: f32 = 987.77;
const C6: f32 = 1046.5;
const D6: f32 = 1174.66;
const E6: f32 = 1318.51;
const G6: f32 = 1567.98;
const C7: f32 = 2093.0;

fn tune(r: Rarity, platinum: bool) -> Vec<Note> {
    let mut n = match r {
        _ if platinum => vec![],
        Rarity::Common => vec![Note(0.0, G5, 0.5, 0.7), Note(0.11, C6, 0.8, 0.8)],
        Rarity::Rare => vec![
            Note(0.0, E5, 0.5, 0.7),
            Note(0.10, A5, 0.6, 0.75),
            Note(0.20, E6, 1.1, 0.8),
        ],
        Rarity::VeryRare => vec![
            Note(0.0, E5, 0.6, 0.65),
            Note(0.09, G5, 0.6, 0.7),
            Note(0.18, B5, 0.7, 0.75),
            Note(0.27, E6, 1.4, 0.85),
            Note(0.42, G6, 1.0, 0.25),
        ],
        Rarity::Legendary => vec![],
    };
    if n.is_empty() {
        // The fanfare: a run up, the chord held, a glitter on top.
        n = vec![
            Note(0.0, C5, 0.5, 0.6),
            Note(0.09, E5, 0.5, 0.65),
            Note(0.18, G5, 0.5, 0.7),
            Note(0.30, C6, 1.9, 0.85),
            Note(0.31, E6, 1.8, 0.5),
            Note(0.32, G5, 1.8, 0.45),
            Note(0.33, C5, 1.8, 0.45),
            Note(0.55, D6, 0.5, 0.2),
            Note(0.65, G6, 0.6, 0.22),
            Note(0.76, C7, 0.9, 0.2),
        ];
        if platinum {
            n.extend([
                Note(0.95, G5, 1.8, 0.55),
                Note(0.96, C6, 1.8, 0.6),
                Note(0.97, E6, 1.8, 0.6),
                Note(0.98, G6, 1.8, 0.4),
            ]);
        }
    }
    n
}

/// The tune as mono samples, peaking at `level`.
fn samples(r: Rarity, platinum: bool, level: f32) -> Vec<f32> {
    let notes = tune(r, platinum);
    let end = notes.iter().map(|n| n.0 + n.2).fold(0.0, f32::max) + 0.35;
    let mut out = vec![0.0f32; (end * RATE as f32) as usize];
    for Note(at, hz, ring, amp) in notes {
        let from = (at * RATE as f32) as usize;
        let len = (ring * RATE as f32) as usize;
        for i in 0..len.min(out.len().saturating_sub(from)) {
            let t = i as f32 / RATE as f32;
            // A bell: a quick strike, the higher partials dying first.
            let strike = (t / 0.004).min(1.0);
            let tail = ((ring - t) / 0.05).clamp(0.0, 1.0);
            let part = |k: f32, a: f32, fade: f32| a * (TAU * hz * k * t).sin() * (-t * fade).exp();
            let s = part(1.0, 1.0, 4.0 / ring)
                + part(2.0, 0.28, 7.0 / ring)
                + part(3.01, 0.12, 11.0 / ring)
                + part(4.2, 0.06, 16.0 / ring);
            out[from + i] += s * strike * tail * amp;
        }
    }
    // A short echo for some room.
    let delay = (0.13 * RATE as f32) as usize;
    for i in delay..out.len() {
        out[i] += out[i - delay] * 0.22;
    }
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        // The common one stays modest beside the rare ones.
        let level = if r == Rarity::Common && !platinum {
            level * 0.7
        } else {
            level
        };
        for s in &mut out {
            *s *= level / peak;
        }
    }
    out
}

/// Play it and wait till it's done (call on a thread of its own).
/// `volume` in percent.
pub fn play(r: Rarity, platinum: bool, volume: u32) {
    if volume == 0 || std::env::var_os("LENTA_DRY_RUN").is_some() {
        return;
    }
    let data = samples(r, platinum, 0.6 * volume.min(100) as f32 / 100.0);
    let secs = data.len() as f32 / RATE as f32;
    let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() else {
        return;
    };
    sink.log_on_drop(false);
    let (Some(ch), Some(rate)) = (NonZeroU16::new(1), NonZeroU32::new(RATE)) else {
        return;
    };
    sink.mixer()
        .add(rodio::buffer::SamplesBuffer::new(ch, rate, data));
    std::thread::sleep(std::time::Duration::from_secs_f32(secs + 0.2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rarer_sounds_longer_and_never_clips() {
        let len = |r, p| {
            let s = samples(r, p, 0.6);
            assert!(s.iter().all(|x| x.abs() <= 0.601));
            s.len()
        };
        assert!(len(Rarity::Common, false) < len(Rarity::Rare, false));
        assert!(len(Rarity::Rare, false) < len(Rarity::VeryRare, false));
        assert!(len(Rarity::VeryRare, false) < len(Rarity::Legendary, false));
        assert!(len(Rarity::Legendary, false) < len(Rarity::Common, true));
    }
}
