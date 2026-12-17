//! How big the interface is drawn. By itself it follows the screen's real
//! size (a handheld is held close, a TV stands far off); the settings can
//! fix a percentage instead.

use std::path::Path;

/// The smallest screen, in points, the layout is at home on: automatic
/// scaling never leaves less.
const ROOM: (f32, f32) = (1280.0, 720.0);
/// The least a scale chosen by hand may leave: below it the side panel's
/// icons run into each other.
const LEAST: (f32, f32) = (1120.0, 630.0);

/// The choices in the settings, percent of the system's scale; 0: automatic.
pub const STEPS: [u32; 12] = [0, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

/// Points an inch should hold on a screen with this diagonal (inches), by
/// how far away such screens are looked at.
fn per_inch(diag: f32) -> f32 {
    const AT: [(f32, f32); 10] = [
        (7.0, 190.0),
        (10.0, 160.0),
        (14.0, 128.0),
        (16.0, 120.0),
        (24.0, 108.0),
        (36.0, 108.0),
        (43.0, 80.0),
        (50.0, 32.0),
        (65.0, 27.0),
        (100.0, 18.0),
    ];
    if diag <= AT[0].0 {
        return AT[0].1;
    }
    for w in AT.windows(2) {
        let ((d0, p0), (d1, p1)) = (w[0], w[1]);
        if diag <= d1 {
            return p0 + (p1 - p0) * (diag - d0) / (d1 - d0);
        }
    }
    AT[AT.len() - 1].1
}

/// The screen the window is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Its size in pixels.
    pub px: (f32, f32),
    /// Its diagonal in inches, when it tells.
    pub diag: Option<f32>,
}

/// How many times one size fits into another.
fn fits(px: (f32, f32), room: (f32, f32)) -> f32 {
    (px.0 / room.0).min(px.1 / room.1)
}

/// The zoom over the system's own scale (`native`), for a window of `win`
/// pixels on `screen`, with the settings' `percent` (0: automatic).
pub fn zoom(percent: u32, native: f32, screen: Option<&Screen>, win: (f32, f32)) -> f32 {
    let native = native.max(0.1);
    if win.0 < 1.0 || win.1 < 1.0 {
        return 1.0;
    }
    if percent > 0 {
        let most = (fits(win, LEAST) / native).max(1.0);
        return (percent as f32 / 100.0).min(most);
    }
    let Some(s) = screen else { return 1.0 };
    // A portrait panel (a handheld's, turned) counts as it is looked at.
    let wide = (s.px.0.max(s.px.1), s.px.0.min(s.px.1));
    let wish = s.diag.map_or(native, |d| {
        wide.0.hypot(wide.1) / d / per_inch(d)
    });
    // Never smaller than the system asks for, unless that leaves no room.
    let mut ppp = wish.max(native).min(fits(wide, ROOM)).max(0.6);
    // A window smaller than the screen: enlarged only as far as it fits.
    if ppp > native {
        ppp = ppp.min(fits(win, ROOM).max(native));
    }
    // In steps, so resizing a window doesn't redo the fonts all the time.
    ((ppp / native * 20.0 + 0.01).floor() / 20.0).max(0.3)
}

/// The next choice in the settings, up or down, without going round.
pub fn step(percent: u32, up: bool) -> u32 {
    // Automatic: from the system's own.
    let cur = if percent == 0 { 100 } else { percent };
    let mut all = STEPS.iter().copied().filter(|s| *s > 0);
    if up {
        all.find(|s| *s > cur).unwrap_or(300)
    } else {
        all.rev().find(|s| *s < cur).unwrap_or(75)
    }
}

/// The diagonal (inches) in a screen's EDID.
fn edid_diag(e: &[u8]) -> Option<f32> {
    if e.len() < 128 || e[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let inches = |w_mm: f32, h_mm: f32| {
        let d = w_mm.hypot(h_mm) / 25.4;
        (w_mm > 0.0 && h_mm > 0.0 && (4.0..=200.0).contains(&d)).then_some(d)
    };
    // The whole centimetres first said, the first timing's millimetres.
    let cm = inches(e[21] as f32 * 10.0, e[22] as f32 * 10.0);
    let t = &e[54..72];
    let mm = if t[0] == 0 && t[1] == 0 {
        None
    } else {
        inches(
            (t[12] as u32 | (t[14] as u32 >> 4) << 8) as f32,
            (t[13] as u32 | (t[14] as u32 & 15) << 8) as f32,
        )
    };
    match (cm, mm) {
        // Some screens put an aspect ratio or nonsense in the timing.
        (Some(c), Some(m)) if (m / c - 1.0).abs() > 0.15 => Some(c),
        (c, m) => m.or(c),
    }
}

/// The diagonal of the screen on this connector ("DP-1"). A name the
/// kernel doesn't know (gamescope's): the only connected screen's.
pub fn diagonal(name: Option<&str>) -> Option<f32> {
    diagonal_in(Path::new("/sys/class/drm"), name)
}

fn diagonal_in(drm: &Path, name: Option<&str>) -> Option<f32> {
    let mut all = Vec::new();
    for d in std::fs::read_dir(drm).ok()?.flatten() {
        let file = d.file_name().to_string_lossy().into_owned();
        // card1-DP-1
        let Some((_, port)) = file.split_once('-') else {
            continue;
        };
        let on = std::fs::read_to_string(d.path().join("status"))
            .is_ok_and(|s| s.trim() == "connected");
        if on {
            let diag = std::fs::read(d.path().join("edid"))
                .ok()
                .and_then(|e| edid_diag(&e));
            all.push((port.to_string(), diag));
        }
    }
    if let Some((_, d)) = all.iter().find(|(p, _)| Some(p.as_str()) == name) {
        return *d;
    }
    match all.as_slice() {
        [(_, d)] => *d,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(px: (f32, f32), diag: f32, native: f32) -> f32 {
        let s = Screen { px, diag: Some(diag) };
        zoom(0, native, Some(&s), px)
    }

    #[test]
    fn by_the_screen() {
        // An ultrawide and a plain monitor: as they are.
        assert_eq!(auto((3440.0, 1440.0), 34.7, 1.0), 1.0);
        assert_eq!(auto((1920.0, 1080.0), 24.0, 1.0), 1.0);
        // A 7" handheld: as big as the layout allows, whatever the
        // system's scale; turned panels too.
        assert_eq!(auto((1920.0, 1080.0), 7.0, 1.0), 1.5);
        assert_eq!(auto((1080.0, 1920.0), 7.0, 1.0), 1.0); // window is portrait
        assert_eq!(auto((1920.0, 1080.0), 7.0, 2.0), 0.75);
        assert_eq!(auto((1280.0, 800.0), 7.0, 1.0), 1.0);
        // A 16" laptop, and a TV across the room.
        let l = auto((2560.0, 1600.0), 16.0, 1.0);
        assert!((1.4..=1.7).contains(&l), "{l}");
        assert_eq!(auto((2560.0, 1600.0), 16.0, 1.6), 1.0);
        let tv = auto((3840.0, 2160.0), 55.0, 1.0);
        assert!(tv >= 2.5, "{tv}");
        // Nothing known about the screen: the system's scale.
        assert_eq!(zoom(0, 1.25, None, (1920.0, 1080.0)), 1.0);
        // A small window on a TV isn't blown up past its room.
        let s = Screen { px: (3840.0, 2160.0), diag: Some(55.0) };
        assert_eq!(zoom(0, 1.0, Some(&s), (1280.0, 720.0)), 1.0);
    }

    #[test]
    fn by_hand() {
        assert_eq!(zoom(150, 1.0, None, (1920.0, 1080.0)), 1.5);
        // Never so big the layout breaks.
        let z = zoom(300, 1.0, None, (1280.0, 800.0));
        assert!((1.14..1.15).contains(&z), "{z}");
        assert_eq!(zoom(300, 1.0, None, (800.0, 500.0)), 1.0);
        assert_eq!((step(0, true), step(100, false), step(300, true)), (110, 90, 300));
    }

    #[test]
    fn edid() {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        assert_eq!(edid_diag(&e), None); // a projector: no size
        (e[21], e[22]) = (81, 35);
        let cm = edid_diag(&e).unwrap();
        assert!((34.0..35.5).contains(&cm), "{cm}");
        // 810×350 mm in the timing; then an aspect ratio there.
        e[54] = 1;
        (e[66], e[67], e[68]) = (42, 94, 0x31);
        assert!((34.0..35.5).contains(&edid_diag(&e).unwrap()));
        (e[66], e[67], e[68]) = (160, 90, 0);
        assert_eq!(edid_diag(&e), Some(cm));
        assert_eq!(edid_diag(&e[..60]), None);
    }
}
