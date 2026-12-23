//! The clock of everything that moves only for its looks: the glow's
//! breath, the snow, the shine of rare achievements. Left alone for a
//! while, or with the system saving power, it slows to a stop, and with it
//! the drawing: thirty frames a second for nothing cost a handheld more
//! than a watt.

use std::time::{Duration, Instant};

/// Left alone this long, it rests.
const REST: Duration = Duration::from_secs(20);
/// How often the system is asked whether it saves power.
const ASK: Duration = Duration::from_secs(2);
/// Seconds from full speed to a stop, and back.
const STOP: f32 = 1.2;
const START: f32 = 0.3;

pub struct Calm {
    /// Seconds, for the looks.
    pub time: f64,
    /// 0 still, 1 full speed.
    pace: f32,
    saving: bool,
    asked: Option<Instant>,
}

impl Default for Calm {
    fn default() -> Self {
        Calm {
            time: 0.0,
            pace: 1.0,
            saving: false,
            asked: None,
        }
    }
}

impl Calm {
    /// A frame went by; `idle`: since the last input, `None` = never rest.
    pub fn tick(&mut self, dt: f32, idle: Option<Duration>) {
        if idle.is_some() && self.asked.is_none_or(|t| t.elapsed() > ASK) {
            self.asked = Some(Instant::now());
            self.saving = saving();
        }
        self.step(dt, idle.is_some_and(|i| i > REST || self.saving));
    }

    fn step(&mut self, dt: f32, rest: bool) {
        self.pace = if rest {
            (self.pace - dt / STOP).max(0.0)
        } else {
            (self.pace + dt / START).min(1.0)
        };
        // Softly at both ends.
        let p = self.pace as f64;
        self.time += dt as f64 * p * p * (3.0 - 2.0 * p);
    }

    /// How awake it is: 0 at rest. What must not freeze half way fades by it.
    pub fn awake(&self) -> f32 {
        self.pace
    }

    /// Is there anything to draw again for?
    pub fn moving(&self) -> bool {
        self.pace > 0.0
    }
}

/// The "power saver" of power-profiles-daemon (and TLP on a battery) sets
/// the processor's own preference, which can be read from inside Flatpak too.
fn saving() -> bool {
    std::fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")
        .is_ok_and(|s| s.trim() == "power")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rests_and_wakes() {
        let mut c = Calm::default();
        for _ in 0..30 {
            c.step(0.033, false);
        }
        assert!((c.time - 0.99).abs() < 0.01 && c.moving());
        for _ in 0..40 {
            c.step(0.033, true);
        }
        assert!(!c.moving());
        let at = c.time;
        c.step(0.033, true);
        assert_eq!(c.time, at);
        c.step(0.033, false);
        assert!(c.moving() && c.time > at);
    }

    #[test]
    fn never_rests_when_told_so() {
        let mut c = Calm::default();
        c.saving = true;
        for _ in 0..100 {
            c.tick(0.033, None);
        }
        assert!(c.moving());
        for _ in 0..100 {
            c.tick(0.033, Some(Duration::from_secs(60)));
        }
        assert!(!c.moving());
    }
}
