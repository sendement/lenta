//! Settings, kept in ~/.config/lenta/config.toml.

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Portrait,
    Landscape,
}

/// Where the achievement banner stands on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BannerPos {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// How rare achievements are framed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RarityStyle {
    Rim,
    Glow,
    Comet,
}

/// Holiday decorations: by the calendar, none, or one kept on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Festive {
    Auto,
    Off,
    NewYear,
    Valentine,
    WomensDay,
    Easter,
    Cosmonautics,
    Halloween,
}

/// How fast the art behind drifts, 0..1; it was one of three words once.
fn bg_move<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Old {
        Now(f32),
        Word(String),
    }
    Ok(match Old::deserialize(d)? {
        Old::Now(v) if v.is_finite() => v.clamp(0.0, 1.0),
        Old::Word(w) if w == "Off" => 0.0,
        Old::Word(w) if w == "Faster" => 0.5,
        _ => 0.35,
    })
}

/// What hangs in the air before the game's art.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mood {
    Off,
    /// By the art's colours; none while a holiday has its own.
    Auto,
    Embers,
    Dust,
    Fog,
    Fireflies,
}

/// The moving background of a game's grade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GradeStyle {
    Flow,
    Metal,
    Aurora,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    Center,
    Start,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TiltMode {
    /// Side cards turn towards the selected one.
    Flow,
    /// Every card but the selected turns the same way.
    Fan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentMode {
    Custom,
    Gradient,
    Card,
    CardGradient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    Recent,
    Name,
    Playtime,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub lang: Lang,
    pub fullscreen: bool,
    pub sidebar_pinned: bool,
    pub orientation: Orientation,
    /// Right to left / bottom to top.
    pub reverse: bool,
    /// After the last card, the first again.
    pub looped: bool,
    pub anchor: Anchor,
    pub sort: Sort,
    /// Cards on Home (the ribbon).
    pub shape: Shape,
    /// Cards in the Library's grid.
    pub lib_shape: Shape,
    /// Card height (portrait) or width (landscape), in points.
    pub card_size: f32,
    pub spacing: f32,
    pub selected_scale: f32,
    /// 0 — off, up to 0.85.
    pub dim: f32,
    /// Degrees.
    pub tilt: f32,
    pub tilt_mode: TiltMode,
    pub rounding: f32,
    pub reflection: bool,
    pub titles: bool,
    pub accent_mode: AccentMode,
    pub color1: [u8; 3],
    pub color2: [u8; 3],
    /// 0 — none.
    pub glow: f32,
    pub bg_hero: bool,
    pub bg_dim: f32,
    pub bg_tint: bool,
    #[serde(deserialize_with = "bg_move")]
    pub bg_move: f32,
    /// The art lags behind the ribbon, cards fly to their pages.
    pub depth: bool,
    pub mood: Mood,
    /// The chosen card shines and leans after the right stick, the mouse.
    pub card_life: bool,
    /// Minutes left alone before the games' art fills the screen (0: never).
    pub saver: u32,
    /// A screen of its own while a game starts.
    pub splash: bool,
    pub speed: f32,
    pub steam: bool,
    pub heroic: bool,
    pub lutris: bool,
    pub hydra: bool,
    /// Own programs (in prefixes made by Lenta).
    pub own: bool,
    /// Where new prefixes go (empty: ~/Games/Lenta/Prefixes).
    pub prefix_root: String,
    /// Pick files in the system's window (the portal) instead of Lenta's.
    pub file_portal: bool,
    /// Modules' tabs on a game's page gathered into one (two or more).
    pub group_mod_tabs: bool,
    /// The Protons games use are kept in the hub too.
    pub hub_protons: bool,
    /// Minutes between the copies of the saves while a game runs; 0: none.
    pub saves_every: u32,
    pub saves_keep: u32,
    /// A medal or cup on cards by how many achievements are earned.
    pub trophy_badges: bool,
    /// Tell achievements earned while playing.
    pub ach_notify: bool,
    /// Lenta's own banner over the game (else the desktop's notification).
    pub ach_banner: bool,
    pub banner_pos: BannerPos,
    /// The banner's size, percent.
    pub banner_size: u32,
    /// The achievement sound's volume, percent (0: silent).
    pub ach_volume: u32,
    /// After a game: what was earned while it ran.
    pub ach_recap: bool,
    pub rarity_style: RarityStyle,
    pub grade_style: GradeStyle,
    /// How big the interface is, percent of the system's scale; 0: by the
    /// screen's real size.
    pub ui_scale: u32,
    /// The launcher's own keyboard on the screen; off: a system's one (or
    /// a real one) types.
    pub osk: bool,
    pub festive: Festive,
    /// How much of a holiday moves: 0 nothing, 1 some, 2 lots.
    pub festive_fx: u32,
    /// The holiday's colours as the accent.
    pub festive_colors: bool,
    /// What moves for its looks stops when nothing is touched for a while,
    /// and while the system saves power.
    pub rest: bool,
    /// With a Steam account: the owned games that aren't installed, in
    /// the library.
    pub show_uninstalled: bool,
    /// Play a game's theme music while its page is open.
    pub theme_music: bool,
    /// Interface sounds, from Steam's set or a pack.
    pub ui_sounds: bool,
    /// The pack's name ("" = Steam's own sounds).
    pub sound_pack: String,
    pub sound_volume: f32,
    /// …and for the card chosen on the ribbon, after a moment.
    pub theme_music_ribbon: bool,
    pub music_volume: f32,
    /// Modules turned off or shown otherwise than they ask (by id).
    pub modules: std::collections::BTreeMap<String, ModCfg>,
}

/// The user's word on a module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModCfg {
    pub on: bool,
    /// A section in the side panel (true), only in Modules (false); none:
    /// as the module asks.
    pub section: Option<bool>,
}

impl Default for ModCfg {
    fn default() -> Self {
        ModCfg {
            on: true,
            section: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            lang: Lang::Auto,
            fullscreen: false,
            sidebar_pinned: false,
            orientation: Orientation::Horizontal,
            reverse: false,
            looped: true,
            anchor: Anchor::Center,
            sort: Sort::Recent,
            shape: Shape::Portrait,
            lib_shape: Shape::Portrait,
            card_size: 300.0,
            spacing: 28.0,
            selected_scale: 1.25,
            dim: 0.45,
            tilt: 30.0,
            tilt_mode: TiltMode::Flow,
            rounding: 14.0,
            reflection: true,
            titles: true,
            accent_mode: AccentMode::Card,
            color1: [0x4c, 0x9a, 0xff],
            color2: [0xc0, 0x4c, 0xff],
            glow: 1.0,
            bg_hero: true,
            bg_dim: 0.55,
            bg_tint: true,
            bg_move: 0.35,
            depth: true,
            splash: true,
            mood: Mood::Auto,
            card_life: true,
            saver: 5,
            speed: 1.0,
            steam: true,
            heroic: true,
            lutris: true,
            hydra: true,
            own: true,
            prefix_root: String::new(),
            file_portal: false,
            group_mod_tabs: true,
            hub_protons: true,
            saves_every: 15,
            saves_keep: 20,
            trophy_badges: true,
            ach_notify: true,
            ach_banner: true,
            banner_pos: BannerPos::Top,
            banner_size: 100,
            ach_volume: 60,
            ach_recap: true,
            rarity_style: RarityStyle::Glow,
            grade_style: GradeStyle::Aurora,
            ui_scale: 0,
            osk: true,
            festive: Festive::Auto,
            festive_fx: 1,
            festive_colors: true,
            rest: true,
            show_uninstalled: true,
            theme_music: false,
            ui_sounds: true,
            sound_pack: String::new(),
            sound_volume: 0.5,
            theme_music_ribbon: true,
            music_volume: 0.35,
            modules: Default::default(),
        }
    }
}

fn path() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("LENTA_CONFIG") {
        return Some(p.into());
    }
    Some(dirs::config_dir()?.join("lenta/config.toml"))
}

impl Config {
    /// Nothing was ever set or kept here.
    pub fn first_start() -> bool {
        path().is_some_and(|p| !p.exists())
    }

    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = toml::to_string_pretty(self) {
            let tmp = p.with_extension("toml.tmp");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drift_of_old_and_new() {
        let of = |t: &str| toml::from_str::<Config>(t).unwrap().bg_move;
        assert_eq!(of("bg_move = \"Off\""), 0.0);
        assert_eq!(of("bg_move = \"Slow\""), 0.35);
        assert_eq!(of("bg_move = \"Faster\""), 0.5);
        assert_eq!(of("bg_move = 0.8"), 0.8);
        assert_eq!(of("bg_move = 1"), 1.0);
        assert_eq!(of("speed = 1.0"), 0.35);
    }
}
