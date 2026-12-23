# lenta

A gamepad-first game launcher for Linux, written in Rust with egui.

- **Home** — a ribbon of game cards: vertical covers or wide Steam-style
  capsules, running horizontally or vertically in either direction. After
  the last card comes the first again (or not, as set). Card size,
  gap, zoom of the selected card, dimming of the others, 3D tilt (towards the
  middle or all one way), rounding, reflection and glow are all settings, with
  a live preview. The accent is your own colour, a gradient, or taken from the
  selected card's art. The selected game's art fills the background and
  slowly drifts there (how fast, down to not at all: Settings → Background).
  Turning the ribbon has depth (the art lags behind the cards), the chosen
  card flies to its place on the game's page and back, and a game starts
  behind its own art and logo until its window is up (B hides that). Embers,
  dust, fog or fireflies hang in the air, by the art's colours or as chosen.
  A light runs over the chosen card, and it leans after the right stick or
  the mouse. Each can be turned off.
  What moves only for its looks (the art, the glow, snow, a rare achievement's shine)
  comes to rest after 20 seconds untouched, and at once while the system
  saves power; nothing is drawn then.
- **Screensaver** — left alone for five minutes (2, 10, 20 or never) Lenta
  shows the games' art and screenshots in turn over the whole screen, with the
  clock. Not on a battery, nor while a game runs.
- **First start** — a short introduction: what was found, the buttons, how the
  ribbon should look, what else there is. Settings → General shows it again.
- **Settings** — in tabs (General, Look, Background, Sound, Games,
  Achievements, Saves and hub), each setting explained beside the list.
- **Holiday decorations** — around New Year, Valentine's Day, Women's Day
  (8 March), Cosmonautics Day, Easter (both dates) and Halloween the launcher
  dresses up on its own: a garland, bunting or a cobweb along the top, a scene
  along the bottom (fir trees, a snowman and presents; pumpkin lanterns and a
  witch's hat; tulips and mimosa; painted eggs; a ringed planet and a rocket),
  falling snow, leaves, petals or rising hearts, and the holiday's colours as
  the accent. All drawn in code. Keep one on, turn them off, or make them
  still in the settings.
- **Scale** — fitted to the screen's real size: bigger on a handheld, a
  small laptop or a TV, as it is on a monitor. Settings → General fix it by
  hand (Ctrl + / − / 0 too). The on-screen keyboard can be switched off
  there, for the system's own one.
- **Touch** — a finger scrolls every list, with a glide after a flick. Held
  on a card it opens the game's menu, or (in the library) lifts the card to
  drop it on a collection.
- **Game page** — Play, the Steam store description and details (developer,
  publisher, genres, release date, Metacritic), achievements with unlock
  dates, screenshots, play time and last launch.
- **Library** — a tab per launcher (Steam, Heroic, Lutris, Hydra, your own
  Windows programs) with shelves on
  the left: all, installed, favourites, collections, third-party,
  soundtracks. The last tab, **My collections**, holds the launcher's own
  collections across all launchers: plain ones (games put in by hand) and
  dynamic ones (every game that fits a rule: launcher, installed,
  favourite, third-party, played last, time played, words in the name).
  Drag a game card onto the panel that comes up on the left, or press Y
  (right click) on a game for its menu and tick a collection. Names are
  typed on Polka's on-screen keyboard (or a real one). Kept in
  `~/.local/share/lenta/collections.json`.
- **System apps** — the system's `.desktop` programs, grouped by category.

## Sources

| Source | Games | Art | Play time | Extra |
|---|---|---|---|---|
| Steam (native, Flatpak) | installed apps from every library, non-Steam shortcuts | `appcache/librarycache`, custom `userdata/*/config/grid`, store CDN | `localconfig.vdf` | achievements from `appcache/stats` (local, no API key), store page via `appdetails` |
| Heroic (native, Flatpak) | Epic, GOG, Amazon, side-loaded, installed per legendary/gogdl/nile's own lists; owned ones not installed too (Play opens Heroic's install) | library caches | `store/timestamp.json` | see below |
| Lutris (native, Flatpak) | installed games from `pga.db` | covers, banners, icons | `pga.db` | see below |
| Hydra | its library from `hydra-db` (LevelDB, read from a copy while Hydra runs); installed when it knows the program; Play on one being downloaded opens Hydra to resume it there (resumed from outside, Hydra 4.4's torrent service loses it), greyed out with nothing downloaded | Steam's store art | its own count | started through Hydra (`hydralauncher://run?…`), its prefix and Proton |

Games from Heroic, Lutris, Hydra and non-Steam shortcuts are matched to Steam's
store: by the app id a Steam emulator's files carry (`steam_appid.txt`,
`steam_emu.ini`, save folders) or else by title. The match brings the store
description and screenshots, and fills missing art. When the game's Wine
prefix holds a Steam emulator's achievement save (CODEX, RUNE, EMPRESS,
Goldberg/GSE, OnlineFix, RLD!…), the Achievements tab shows the full list
from Steam (`IPlayerService/GetGameAchievements`, no key) with the ones in
the save marked as earned, and how many Steam players have each. While such
a game runs, every achievement it earns pops up as a desktop notification
(`notify-send`) with its name, description and icon. Own programs look for
the app id above `Binaries/Win64`-like folders too, take one typed in their
settings (Steam ID) when the files name none, and show the list unearned
until the emulator writes its first save; the id also goes to umu as
`GAMEID=umu-<id>` for that game's protonfixes.

Goldberg/GSE keeps only the achievements its `steam_settings/achievements.json`
lists, and some releases ship without it: every unlock is then dropped. The
Achievements tab says so, and the game's menu has **Turn on achievement
saving**, which writes that list from Steam's (names in English and Russian,
hidden ones, icons in `achievement_images`) — the way GSE's own
`generate_emu_config` does. Nothing in the game is replaced.

While playing, each achievement shows on Lenta's own banner over the game (a
wlr-layer-shell overlay surface, top middle, clicks pass through) with its
icon, name, the game's tally and grade; where the desktop has no layer-shell
(GNOME, gamescope) it's a desktop notification instead. Both can be turned
off in Settings → Achievements, where the banner's place (six spots along the
top and bottom) and size (80–150%) are chosen and a sample can be shown.

Grades by how many of a game's achievements are earned: bronze from 25%,
silver from 50%, gold from 75%, a platinum cup for all of them. They're shown
on the cards and the Achievements tab (with how many more the next grade
takes); installed games are counted in the background and kept in
`~/.cache/lenta/trophies.json`.

What's earned shines by how rare it is (the share of Steam players who have
it): rare up to 20 %, very rare under 5 %, legendary under 1 % — on the
Achievements tab and the banner, drawn as a frame, a glow (default) or a
light running round. The tab's header moves in the grade's metal: waves, a
metal glint or an aurora (default). Both are chosen in Settings →
Achievements.

The moment of getting one is played out on the banner — the icon pops up,
the count turns over, the bar fills, a new grade is stamped on — with a
bell tune that grows with the rarity (made by Lenta itself; its volume, or
silence, is in Settings → Achievements; **Show** there goes through the
rarities, one each press). After a game that earned something, Lenta shows
the session's summary: time played, what was earned (the rarest first) and
how far the grade moved; it can be turned off.

**Awards** in the side panel is the hall of them all: platinum, gold, silver
and bronze counted, the games by how far they are, and the rarest
achievements you have across every game.

**Hub** (Settings) is a folder where your devices meet: on an external drive,
in Syncthing or a cloud folder. Each person has a profile in it. Play time,
the diary and achievements of games that aren't Steam's are summed over the
devices; each device writes only its own files there, so nothing conflicts,
and with the folder away what was read last is shown.

**Saves** of the same games go through the hub too: given to it after a
session, and a newer one from another device put in place before a start.
Played on two devices apart, Lenta asks which to go on with; the others stay
as copies, and the game's menu goes back to any of them (each device keeps its
last five). Every profile has saves of its own. Where a game keeps them comes
from the [Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest)
(MIT, from PCGamingWiki's data, fetched when first needed) and the Steam
emulators' folders; for others Lenta asks once, showing what changed while the
game ran. What is replaced is first in the hub, and also in
`~/.local/share/lenta/saves-before`.

**Copies of saves** are also made on the device itself, no hub needed: when a
game starts and closes and every so many minutes while it runs (Settings, or
each game's own), if something changed. The game's menu → Saves makes one by
hand and goes back to any; what is there now is copied first, and earned
achievements stay. The last 20 are kept (as set), one a day for a week before
them, and those marked to be kept. They are in
`~/.local/share/lenta/saves-copies`. Not for Steam's games.

**Set up as on another device**: for own programs the hub also keeps how each
is run — its Proton, winetricks libraries, arguments, variables — with the
files that takes: winetricks' downloads, the Protons in use (packed, about
0.5 GB each; can be turned off in Settings) and umu's runtime. Adding the same
game on another device, Lenta offers to set it up the same way, without a
network if all of it is in the hub. A prefix can also be put there whole, from
the game's settings, and unpacked from Settings → Games → Prefixes.

**Whole games** can be copied or moved to the hub and from it (own programs:
the game's menu, the Own tab's *From the hub*). A game goes as a plain folder,
and copying it again takes only what changed; one that lives inside its prefix
goes with all of it. Moving deletes the original only after a check. A game
moved away stays in the list: Play offers to bring it back, on another device
it is set up by its recipe.

**Lutris's and Hydra's games** can be made Lenta's own (the game's menu, also
on the way to moving one): the same files, prefix, Proton, arguments and
variables, where they are, with the time, diary, covers and collections. The
launcher keeps the game in its library as not installed.

**Events** keeps what happened. The **diary** lists every session Lenta saw:
when, how long, what was earned in it and the grade it reached. **Figures**
sum a day, a week, a month or all time: hours, sessions, achievements,
grades, the time by day and by game. **News** are the developers' own
announcements and patch notes from Steam for the games played lately (in
your language where they wrote one), read inside Lenta or opened in the
browser. Sessions are counted while Lenta is running and kept in
`~/.local/share/lenta/journal.json`; they are also where the play time of
Lenta's own games comes from.

Short sessions (under an hour) of a game less than an hour apart are shown
as one entry, with each one's span and everything earned in them; the
figures still count every launch.

A game's page has its own **Events** tab: its sessions, with the
achievements earned in each, and its news in one feed; X shows everything,
only sessions, news or updates.

### Steam account and client (optional)

- **Collections** from the Steam client's own files show as library
  filters; games in "Hidden" stay out of the ribbon.
- **Compatibility tool** per game (Steam's Protons and those in
  `compatibilitytools.d`) on the game page's Compatibility tab. Steam
  rewrites `config.vdf` when it quits, so a change made while it runs waits
  until it closes, or until "Restart Steam to apply". The old file is kept
  as `config.vdf.lenta-backup`.
- **Sign in** (Settings → Games) by scanning a QR code with the
  Steam app, the same sign-in the client uses. Only the refresh token is
  kept, in `~/.local/share/lenta/steam.json` (mode 0600). With it the
  library also lists owned games that aren't installed (Play installs
  them) and play time counted on every device.

### Versions (rollback, from steam-downgrader)

A Steam game's page has a Versions tab: the builds this machine knows
(branches, the client's update log, installs seen, depotcache manifests
rebuilt by date), with version numbers from Steam's patch notes. An old
build is downloaded in the background over Steam's own protocol (a CM
session over WebSocket with the account's sign-in, depot keys, manifests
and chunks from the CDN, decrypted and checked), taking unchanged files and
chunks from the install so a delta costs little. Rolling back closes Steam,
moves the files in (only files the depot lists are removed, so saves stay)
and locks the game: the appmanifest shows the latest build and is
read-only, so Steam leaves the game alone; new builds are followed at each
start. State and downloads are shared with
[steam-downgrader](https://github.com/sendement/steam-downgrader)
(`~/.local/share/steam-downgrader`), so either tool sees the other's locks.

Builds this machine never had come from SteamDB: "Not in the list?
Versions from SteamDB" at the end of the list opens the depot's manifests
page (or the game's patch notes) in the browser; the table copied there is
pasted back (Ctrl+V, or Paste, which reads the clipboard with `wl-paste`,
`xclip` or `xsel`) and its manifests and builds join the list for good.

### Installing, moving, uninstalling

Y (right click) on a game: **Move to another library…** and
**Uninstall…**; Play on a Steam game that isn't installed asks which
library first. Settings → Games → **Steam libraries** lists them with their free
space: A on one moves all its games elsewhere, A on a drive without one
makes a library there (`<drive>/SteamLibrary`).

- **Install** writes the game's appmanifest ("update required") into the
  library chosen; Steam, started in the tray, downloads it by itself and
  the progress shows on the game's button.
- **Move** takes the game, its Proton prefix, shader cache and Workshop
  items: renamed on the same drive, copied (in the kernel, with progress,
  cancellable from the game's menu) to another one while Steam keeps
  running; Steam is closed only for the switch-over and started again. A
  game locked by steam-downgrader stays read-only. exFAT/FAT drives take
  native games only (no links or modes there for Proton prefixes).
- **Uninstall** (Steam) removes the game, shader cache and Workshop items;
  the Proton prefix stays, saves live in it. Heroic (Epic, GOG, Amazon) and
  Lutris games are uninstalled as those launchers do it — the folder they
  installed into deleted, their lists changed (Heroic is closed first);
  games added to them by hand are only taken off their lists. A Hydra
  game loses the folder it was installed into and Hydra's download of it,
  unless the folder holds other games or is a shared one (`~/Games`);
  Hydra is closed for it (its base is copied to `hydra-db.lenta-backup`
  first), the game marked not installed, and Hydra started again in the
  tray. Prefixes stay.
- From the terminal: `lenta --move APPID FOLDER`.

### Shader cache

A game's menu → More… → **Shader cache** sets how much the graphics driver keeps of
compiled shaders (4–50 GB; NVIDIA's own limit is 1 GB, which big games
outgrow and stutter again): `__GL_SHADER_DISK_CACHE_SIZE` for NVIDIA,
`MESA_SHADER_CACHE_MAX_SIZE` for Mesa. Steam games get it through the launch
script (written to Steam's launch options while it's closed, yours kept),
own programs in their environment.

### Own programs (Wine, Proton)

The Library's **Own** tab holds Windows programs and games of your own,
each in a Wine prefix made here (`~/Games/Lenta/Prefixes` by default,
`prefix_root` in the settings file). **Add** picks a file — in Lenta's own
browser (places, folders, only `.exe`/`.msi`/`.bat` unless Y shows all) or
the system's window (Settings → Games → Choose files in the system's window) —
and asks what it is, the likelier first by its name:

- **an installer**: run in a prefix (a new one, named, or one made
  before), then what it installed is found — the programs its new
  shortcuts point at, else its new programs (uninstallers, setups and
  redistributables left out). One is added at once; several are offered
  to choose from, with "Choose by hand…" in the prefix's drive C.
- **the program itself**: added as it is, run in the prefix chosen.

A prefix runs with a Proton (yours in `compatibilitytools.d`, the
system's, Steam's own) through `umu-run` — with the umu id of the game's
Steam match, so protonfixes apply — or with umu's own UMU-Proton, or the
system's Wine (last in the list). **Prefixes** (that tile, or Settings)
lists them: libraries through winetricks at one press (Visual C++ and
DirectX basics, older Visual C++, DirectX 10/11 and XInput, PhysX, .NET
4.8, core fonts, or verbs typed),
a program installed there, another file run once (a patch), winecfg,
Proton or Wine changed, its folder, deleting it (to the trash). Any
game with a prefix has **Libraries (winetricks)…** in its menu too:
Steam's through `protontricks` (into its Proton prefix), Heroic's with the
Proton or Wine set for it there, Lutris's with the system Wine, Hydra's
with umu's Proton; sets already in a prefix (its `winetricks.log`) are
ticked. A
program's menu has **Settings…**: its name, program, arguments, prefix.
Uninstalling one deletes the folder it was installed into inside the
prefix (never Windows' own folders, nor one holding another program) and
takes it off the list; the prefix stays.

### DLL mods (UE4SS, ReShade, OptiScaler…)

Mods that come as a DLL beside the game — UE4SS (`dwmapi`), ReShade
(`dxgi`, `d3d11`…), OptiScaler, Special K, ASI Loader, BepInEx
(`winhttp`), MelonLoader, dgVoodoo — don't load under Wine by themselves:
Wine takes its own DLL of that name. Lenta finds them (beside the program,
in the install folder, in an Unreal game's `Binaries/Win64`):

- **own programs**: let load at every start (`WINEDLLOVERRIDES`, joined
  to one set in the program's **Environment**);
- **any other game** (Steam, Heroic, Lutris, Hydra): a game's menu has
  **DLL mods…** when there are some — what's there, and "Let them load",
  which writes native-first loading for them into the game's prefix, for
  the game's own programs only (`Software\Wine\AppDefaults\<exe>\DllOverrides`
  in `user.reg`, a copy kept as `user.reg.lenta-backup`), so no launch
  options are needed and it holds whoever starts the game. Not while Wine
  runs in that prefix (it would write its registry over).

### Mods (a module)

The **Mods** module (shipped with lenta, `modules/mods`) is a mod manager
on a game's page, made for the pad, without Electron:

- **Add a mod** from an archive (zip, 7z, rar): the newest in Downloads
  or any file. Where it goes is worked out from what's
  inside — an Unreal game's paks to `Content/Paks/~mods` (`LogicMods` for
  Blueprint mods), UE4SS's Lua and C++ mods to `ue4ss/Mods/<name>` (turned on
  with `enabled.txt`), UE4SS itself beside the program, BepInEx plugins to
  `BepInEx/plugins`, an archive laid out like the game as it is; an archive
  with variants in folders asks which. Unpacking runs on its own with its
  progress on the page.
- Mods are kept in the module's folder and **linked** into the game (hard
  links; copies across drives): on, off and away at once; the game's own
  files a mod replaces are kept and come back; files two mods share are
  marked. Mods found in the game put there by hand (UE4SS mods, paks) can be
  turned on and off too.

### Proton

The Proton page lists the compatibility tools installed (Steam's, custom,
the system's packages) and how many games use each; installs the newest
GE-Proton and Proton-CachyOS builds from their GitHub releases into
`compatibilitytools.d` (checked against the release's SHA-512) and removes
custom ones; Valve's own are installed and removed through Steam. A game's
Compatibility tab also clears its shader caches (Steam's, DXVK/vkd3d, the
drivers') and resets its prefix, moving the old one to the trash.

### Interface sounds

Moving, opening, the side menu, switches and sliders make sounds: Steam's
own set from the client's `steamui/sounds`, or a Decky AudioLoader pack
(the Sound packs page in the side panel shows the installed packs and
DeckThemes' store as cards, most downloaded first; A installs and uses one). Packs keep AudioLoader's layout and
`pack.json` (`ignore`, `mappings`); AudioLoader's own `~/homebrew/sounds`
are picked up too.

### Theme music

With "Theme music on a game's page" on (Settings → Sound), a game's page
plays its theme on a loop, fading in and out; it stops when the page
closes or a game takes the focus. The idea comes from
[NonSteamLaunchers](https://github.com/moraroy/NonSteamLaunchers-On-Steam-Deck):
the track is found on YouTube through an Invidious instance ("<game> Game
Theme Music", `LENTA_INVIDIOUS` picks another instance), its audio fetched
through the instance and kept in `~/.cache/lenta/music`.

Downloads (store pages, art, achievement icons) are kept in `~/.cache/lenta`.
Settings live in `~/.config/lenta/config.toml`.

### Launch options

A game's page has a Launch tab with its launch options, kept in step with
Steam's and Lutris's: whoever changed them last wins. A change made in Steam
or Lutris is taken in; one made in lenta is written there. Lutris reads its
game file at every start, so that's immediate. Steam holds launch options in
memory while it runs, so lenta writes them while it's closed, and until then
starts the game with lenta's options through a small script at the front of
the game's Steam options (once; Steam has to be restarted for that the first
time). A copy of Steam's file is kept as `localconfig.vdf.lenta-backup`.

### Modules

Other programs can add to lenta: a section of their own (a package with
system settings, say), or a tab on every game's page (per-game settings for
a frame generation layer). A module is a folder with `module.json` and a
program in any language that answers with its pages as JSON; lenta draws
them, so they work with the pad. Packages put modules in
`/usr/share/lenta/modules`, your own go in `~/.local/share/lenta/modules`;
removing a package takes its section away. In **Modules** each can be turned
off and shown as a section or only there. See [docs/modules.md](docs/modules.md)
and the examples: `examples/modules/system` (Wi-Fi, Bluetooth and About, with
a side panel of its own), `examples/modules/mangohud` (common settings in
Modules, each game's own on its page, applied to the game's start),
`examples/modules/framegen` (frame generation for a game: HaqEngine, MAKO or
lsfg-vk), `examples/modules/upscalers` (OptiScaler with FSR 4 or XeSS in place
of a game's DLSS, frame generation by ANR or HelixSR) and
`examples/modules/demo` (every kind of item and a game tab).

## Controls

| Pad | Keyboard | |
|---|---|---|
| D-pad / left stick | arrows | move |
| A / ✕ | Enter | open, press |
| X / □ | Space | play at once |
| B / ○ | Esc | back |
| LB / RB | Q / E | previous / next section |
| LT / RT | PgUp / PgDn | filter, game page tabs (also a sideways two-finger swipe) |
| View | Tab | side panel |
| Menu | F2 | settings |
| | F11 | full screen |

The pad is ignored while another window (a game) has focus. Power off,
restart and log out are at the bottom of the side panel (asked first).

## Installing

**Flatpak**, from Lenta's own repository (updates come with
`flatpak update` or Discover):

    flatpak install --user https://sendement.github.io/lenta/lenta.flatpakref

The Flatpak sees your whole home and drives (Steam libraries live
anywhere), keeps its settings in the same `~/.config/lenta` and
`~/.local/share/lenta` as a native install, and starts games, launchers and
modules on the host through `flatpak-spawn`.

**Arch Linux**: `packaging/arch/PKGBUILD`, or the `.pkg.tar.zst` attached to
each release:

    sudo pacman -U lenta-*-x86_64.pkg.tar.zst

## Building

    cargo build --release
    ./target/release/lenta              # the launcher
    ./target/release/lenta --list       # what the sources found, in the terminal
    ./target/release/lenta --diagnose   # folders, games, processes seen (Flatpak too)

Screenshots of every screen, offscreen, on this machine's games:

    LENTA_SHOT_DIR=/tmp/shots cargo test shots -- --ignored

## License

MIT
