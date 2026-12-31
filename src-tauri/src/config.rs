use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

/// Appearance of one window. `None` / empty string means "leave it as Windows has it".
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Look {
    pub opacity: Option<u8>,
    pub inactive_opacity: Option<u8>,
    pub border: String,
    pub inactive_border: String,
    pub caption: String,
    pub caption_text: String,
    /// "", "square", "round", "small"
    pub corners: String,
    /// "", "mica", "acrylic", "tabbed", "none"
    pub backdrop: String,
    pub dark_title: bool,
    pub topmost: bool,
}

impl Look {
    /// Settings present in `over` win over the ones in `self`.
    pub fn merged(&self, over: &Look) -> Look {
        let s = |a: &String, b: &String| if b.is_empty() { a.clone() } else { b.clone() };
        Look {
            opacity: over.opacity.or(self.opacity),
            inactive_opacity: over.inactive_opacity.or(self.inactive_opacity),
            border: s(&self.border, &over.border),
            inactive_border: s(&self.inactive_border, &over.inactive_border),
            caption: s(&self.caption, &over.caption),
            caption_text: s(&self.caption_text, &over.caption_text),
            corners: s(&self.corners, &over.corners),
            backdrop: s(&self.backdrop, &over.backdrop),
            dark_title: self.dark_title || over.dark_title,
            topmost: self.topmost || over.topmost,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Rule {
    /// Executable name, e.g. "notepad.exe"
    pub exe: String,
    /// Never touch this app at all
    pub ignore: bool,
    /// Never moved by auto tiling
    pub float: bool,
    pub look: Look,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Movement {
    pub enabled: bool,
    /// "alt", "win", "ctrl+alt"
    pub modifier: String,
    pub drag: bool,
    pub resize: bool,
    pub wheel_opacity: bool,
    pub middle_click: String,
    pub magnet: bool,
    pub magnet_distance: i32,
    pub edge_snap: bool,
    pub throw_windows: bool,
    pub friction: u8,
    pub animate: bool,
    pub animation_ms: u32,
    pub gap: i32,
}

impl Default for Movement {
    fn default() -> Self {
        Movement {
            enabled: true,
            modifier: "alt".into(),
            drag: true,
            resize: true,
            wheel_opacity: true,
            middle_click: "topmost".into(),
            magnet: true,
            magnet_distance: 14,
            edge_snap: true,
            throw_windows: false,
            friction: 50,
            animate: true,
            animation_ms: 160,
            gap: 8,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Hotkey {
    pub action: String,
    /// e.g. "ctrl+alt+left"; empty disables
    pub keys: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Corners {
    pub enabled: bool,
    pub delay_ms: u32,
    pub top_left: String,
    pub top_right: String,
    pub bottom_left: String,
    pub bottom_right: String,
}

impl Default for Corners {
    fn default() -> Self {
        Corners {
            enabled: false,
            delay_ms: 300,
            top_left: String::new(),
            top_right: String::new(),
            bottom_left: String::new(),
            bottom_right: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Guard {
    /// Pause while a fullscreen app is in front
    pub fullscreen: bool,
    /// Extra executable names that pause Freeframe while running
    pub games: Vec<String>,
}

impl Default for Guard {
    fn default() -> Self {
        Guard { fullscreen: true, games: vec![] }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct SavedWindow {
    pub exe: String,
    pub class: String,
    pub rect: [i32; 4],
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Layout {
    pub name: String,
    pub windows: Vec<SavedWindow>,
}

/// What the extra mouse gestures do. Every value is an action name; "" = nothing.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Gestures {
    /// "opacity", "volume", "desktops", "monitor", "focus" or ""
    pub wheel: String,
    pub double_click: String,
    /// which button draws swipes: "middle", "side1", "side2" or ""
    pub swipe_button: String,
    pub swipe_distance: i32,
    pub swipe_up: String,
    pub swipe_down: String,
    pub swipe_left: String,
    pub swipe_right: String,
    pub side1: String,
    pub side2: String,
    pub shake: String,
    /// no glide and no Windows transition for what a gesture does
    pub instant: bool,
}

impl Default for Gestures {
    fn default() -> Self {
        Gestures {
            instant: true,
            wheel: "opacity".into(),
            double_click: "maximize".into(),
            swipe_button: "middle".into(),
            swipe_distance: 60,
            swipe_up: "maximize".into(),
            swipe_down: "minimize".into(),
            swipe_left: "snap_left".into(),
            swipe_right: "snap_right".into(),
            side1: String::new(),
            side2: String::new(),
            shake: "minimize_others".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Tiling {
    pub auto: bool,
    /// "scroll", "dwindle", "main", "columns", "rows", "grid"
    pub kind: String,
    /// width of a new scrolling column, percent of the screen
    pub column_width: u8,
    /// leave the edges of the neighbouring columns in view
    pub peek: bool,
}

impl Default for Tiling {
    fn default() -> Self {
        Tiling { auto: false, kind: "dwindle".into(), column_width: 50, peek: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Widget {
    /// "clock", "date", "greeting", "stats", "media", "visualizer", "text"
    pub kind: String,
    /// 0..8, left to right then top to bottom
    pub place: u8,
    pub size: u8,
    pub text: String,
}

/// Movement added to a still picture.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Motion {
    /// slow zoom and drift
    pub zoom: bool,
    /// shifts against the mouse
    pub depth: bool,
    /// breathes with the music
    pub pulse: bool,
    /// "", "rain", "snow" or "fireflies"
    pub overlay: String,
    /// percent
    pub strength: u8,
}

impl Default for Motion {
    fn default() -> Self {
        Motion { zoom: false, depth: false, pulse: false, overlay: String::new(), strength: 50 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Wallpaper {
    pub enabled: bool,
    /// a built-in scene id, or "image", "video", "web", "shader"
    pub scene: String,
    /// the user's file for the last four kinds
    pub file: String,
    pub colors: [String; 3],
    pub speed: u8,
    pub intensity: u8,
    pub dim: u8,
    pub motion: Motion,
    pub fps: u8,
    /// render resolution in percent
    pub scale: u8,
    pub mouse: bool,
    pub audio: bool,
    pub pause_covered: bool,
    pub pause_battery: bool,
    /// destroy the wallpaper while it has been paused for a while
    pub unload_hidden: bool,
    /// Wallpaper Engine is showing something we asked it to
    pub handed_off: bool,
    /// built-in scenes to rotate through
    pub playlist: Vec<String>,
    pub playlist_minutes: u32,
    pub widgets: Vec<Widget>,
    /// widgets drawn as glass panels
    pub panels: bool,
    /// the user's own picture and video folder
    pub folder: String,
    pub favourites: Vec<String>,
    pub screens: Vec<Pick>,
    pub schedule_on: bool,
    pub schedule: Vec<Pick>,
}

impl Default for Wallpaper {
    fn default() -> Self {
        Wallpaper {
            enabled: false,
            scene: "aurora".into(),
            file: String::new(),
            colors: ["#8b7bff".into(), "#3fd6ff".into(), "#0a0c1a".into()],
            speed: 50,
            intensity: 60,
            dim: 0,
            motion: Motion::default(),
            fps: 24,
            scale: 60,
            mouse: true,
            audio: false,
            pause_covered: true,
            pause_battery: true,
            unload_hidden: false,
            handed_off: false,
            playlist: vec![],
            playlist_minutes: 0,
            widgets: vec![],
            panels: true,
            folder: String::new(),
            favourites: vec![],
            screens: vec![],
            schedule_on: false,
            schedule: vec![],
        }
    }
}

/// A wallpaper pinned to one screen or to a time of day.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Pick {
    /// screen number for per-screen picks
    pub screen: u8,
    /// minutes after midnight for time-of-day picks
    pub start: u16,
    pub scene: String,
    pub file: String,
}

impl Wallpaper {
    /// The settings one screen should show at a given minute of the day. A pick
    /// for the screen wins over the schedule, which wins over the main choice.
    pub fn resolve(&self, screen: u8, minute: u16) -> Wallpaper {
        let scheduled = || {
            let latest = |all: &mut dyn Iterator<Item = &Pick>| all.max_by_key(|p| p.start).cloned();
            // before the first slot of the day, last night's slot still applies
            latest(&mut self.schedule.iter().filter(|p| p.start <= minute)).or_else(|| latest(&mut self.schedule.iter()))
        };
        let pick = self
            .screens
            .iter()
            .find(|p| p.screen == screen)
            .cloned()
            .or_else(|| self.schedule_on.then(scheduled).flatten());
        let mut out = self.clone();
        if let Some(p) = pick {
            out.scene = p.scene;
            out.file = p.file;
        }
        out
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Animations {
    /// "", "fade", "rise" or "drop"
    pub open: String,
    pub duration_ms: u32,
    /// fade out windows closed through Freeframe
    pub close: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Event {
    /// "2026-12-31"
    pub date: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Card {
    pub on: bool,
    pub x: i32,
    pub y: i32,
    pub city: String,
    pub lat: f64,
    pub lon: f64,
    pub fahrenheit: bool,
    pub events: Vec<Event>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct TopBar {
    pub on: bool,
    /// above every window, with maximized windows kept below it
    pub always: bool,
    pub height: u32,
    /// percent
    pub opacity: u32,
    /// show processor and memory use
    pub stats: bool,
}

impl Default for TopBar {
    fn default() -> Self {
        TopBar { on: false, always: false, height: 36, opacity: 92, stats: true }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Sounds {
    pub on: bool,
    /// "paper", "glass" or "wood"
    pub pack: String,
    pub volume: u32,
    pub snap: bool,
    pub maximize: bool,
    pub minimize: bool,
    pub close: bool,
    pub swipe: bool,
    /// the user's own WAV files, by action
    pub files: std::collections::HashMap<String, String>,
}

impl Sounds {
    pub fn wants(&self, kind: &str) -> bool {
        match kind {
            "snap" => self.snap,
            "maximize" => self.maximize,
            "minimize" => self.minimize,
            "close" => self.close,
            "swipe" => self.swipe,
            _ => false,
        }
    }
}

impl Default for Sounds {
    fn default() -> Self {
        Sounds { on: false, pack: "paper".into(), volume: 50, snap: true, maximize: true, minimize: true,
            close: true, swipe: true, files: Default::default() }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Cards {
    pub music: Card,
    pub weather: Card,
    pub calendar: Card,
}

impl Default for Cards {
    fn default() -> Self {
        let at = |x, y| Card { x, y, ..Default::default() };
        Cards { music: at(980, 60), weather: at(980, 220), calendar: at(980, 420) }
    }
}

impl Cards {
    pub fn get(&self, kind: &str) -> &Card {
        match kind {
            "music" => &self.music,
            "weather" => &self.weather,
            _ => &self.calendar,
        }
    }
    pub fn get_mut(&mut self, kind: &str) -> &mut Card {
        match kind {
            "music" => &mut self.music,
            "weather" => &mut self.weather,
            _ => &mut self.calendar,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub looks_enabled: bool,
    pub look: Look,
    pub rainbow: bool,
    pub rainbow_speed: u8,
    pub rules: Vec<Rule>,
    pub movement: Movement,
    pub hotkeys: Vec<Hotkey>,
    pub corners: Corners,
    pub guard: Guard,
    /// "eco", "balanced", "smooth"
    pub performance: String,
    pub layouts: Vec<Layout>,
    pub gestures: Gestures,
    pub tiling: Tiling,
    pub wallpaper: Wallpaper,
    /// pulse the focused border
    pub breathe: bool,
    /// take border colors from the wallpaper
    pub match_wallpaper: bool,
    pub hide_icons: bool,
    pub taskbar: crate::taskbar::Taskbar,
    pub animations: Animations,
    pub cards: Cards,
    pub top_bar: TopBar,
    pub sounds: Sounds,
    /// replace Alt+Tab with our window switcher
    pub switcher: bool,
    /// percent; how solid other apps' windows are while the style is glass
    pub glass_solid: u8,
    /// the first-run walkthrough has been seen or skipped
    pub welcomed: bool,
    /// set the Windows accent color from the wallpaper
    pub windows_accent: bool,
    /// glass inside the Start menu, quick settings, Settings and Calculator
    pub deep_glass: bool,
    /// percent of tint in that glass
    pub deep_tint: u8,
    /// "auto", "light" or "dark"
    pub app_theme: String,
    /// "paper" or "glass"
    pub app_style: String,
    /// which generation of the interface these settings were last seen by
    #[serde(default)]
    pub ui_version: u32,
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        let hk = |action: &str, keys: &str| Hotkey { action: action.into(), keys: keys.into() };
        Config {
            looks_enabled: true,
            look: Look::default(),
            rainbow: false,
            rainbow_speed: 4,
            rules: vec![],
            movement: Movement::default(),
            hotkeys: vec![
                hk("palette", "ctrl+alt+space"),
                hk("wallpaper_picker", "ctrl+alt+shift+w"),
                hk("snap_left", "ctrl+alt+left"),
                hk("snap_right", "ctrl+alt+right"),
                hk("maximize", "ctrl+alt+up"),
                hk("center", "ctrl+alt+down"),
                hk("tile_columns", "ctrl+alt+shift+c"),
                hk("tile_grid", "ctrl+alt+shift+g"),
                hk("tile_main", "ctrl+alt+shift+m"),
                hk("topmost", "ctrl+alt+shift+t"),
                hk("pip", "ctrl+alt+shift+p"),
                hk("next_monitor", "ctrl+alt+shift+n"),
                hk("restore_all", "ctrl+alt+shift+r"),
                hk("scroll_tiling", "ctrl+alt+shift+s"),
                hk("auto_tile", "ctrl+alt+shift+a"),
                hk("focus_left", "ctrl+alt+pageup"),
                hk("focus_right", "ctrl+alt+pagedown"),
                hk("swap_left", "ctrl+alt+shift+left"),
                hk("swap_right", "ctrl+alt+shift+right"),
                hk("column_width", "ctrl+alt+shift+enter"),
                hk("control_panel", "ctrl+alt+shift+q"),
                hk("dashboard", "ctrl+alt+shift+d"),
                hk("wallpaper_next", "ctrl+alt+shift+v"),
                hk("wallpaper_toggle", "ctrl+alt+shift+b"),
            ],
            corners: Corners::default(),
            guard: Guard::default(),
            performance: "balanced".into(),
            layouts: vec![],
            gestures: Gestures::default(),
            tiling: Tiling::default(),
            wallpaper: Wallpaper::default(),
            breathe: false,
            match_wallpaper: false,
            hide_icons: false,
            taskbar: Default::default(),
            animations: Animations { open: String::new(), duration_ms: 180, close: false },
            cards: Cards::default(),
            top_bar: TopBar::default(),
            sounds: Sounds::default(),
            switcher: false,
            glass_solid: 92,
            welcomed: false,
            windows_accent: false,
            deep_glass: false,
            deep_tint: 30,
            app_theme: "dark".into(),
            app_style: "lavender".into(),
            ui_version: 2,
            check_updates: true,
        }
    }
}

impl Config {
    /// Imported files must not be able to make a gesture start a program.
    pub fn strip_programs(&mut self) {
        // only the person at this computer switches on loading into other programs
        self.deep_glass = false;
        // a file path in someone else's settings could point anywhere
        self.sounds.files.clear();
        let drop = |a: &mut String| {
            if a.starts_with("run:") {
                a.clear();
            }
        };
        let g = &mut self.gestures;
        for a in [&mut g.double_click, &mut g.swipe_up, &mut g.swipe_down, &mut g.swipe_left,
            &mut g.swipe_right, &mut g.side1, &mut g.side2, &mut g.shake, &mut self.movement.middle_click]
        {
            drop(a);
        }
        let c = &mut self.corners;
        for a in [&mut c.top_left, &mut c.top_right, &mut c.bottom_left, &mut c.bottom_right] {
            drop(a);
        }
        self.hotkeys.retain(|h| !h.action.starts_with("run:"));
        for p in self.wallpaper.screens.iter_mut().chain(&mut self.wallpaper.schedule) {
            if p.scene == "web" {
                p.scene = "aurora".into();
                p.file.clear();
            }
        }
        // a web wallpaper runs script, so the user has to pick it themselves
        if self.wallpaper.scene == "web" {
            self.wallpaper.scene = "aurora".into();
            self.wallpaper.file.clear();
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let d = base.join("Freeframe");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn load() -> Config {
    let path = dir().join("config.json");
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map(upgrade).unwrap_or_else(|_| {
            // keep the unreadable file so the user's settings are not lost
            let _ = fs::copy(&path, dir().join("config.broken.json"));
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

/// Gives settings from an older version the shortcuts added since.
fn upgrade(mut c: Config) -> Config {
    if c.ui_version < 1 {
        // the redesign's look replaces Warm paper once; Liquid glass is kept
        if c.app_style == "paper" {
            c.app_style = "lavender".into();
            c.app_theme = "dark".into();
        }
        c.ui_version = 1;
    }
    if c.ui_version < 2 {
        // unloading a covered wallpaper showed the Windows one on the way back
        c.wallpaper.unload_hidden = false;
        c.ui_version = 2;
    }
    // lyrics are gone; don't keep holding their shortcut
    c.hotkeys.retain(|h| h.action != "lyrics");
    for new in Config::default().hotkeys {
        if !c.hotkeys.iter().any(|h| h.action == new.action || h.keys == new.keys) {
            c.hotkeys.push(new);
        }
    }
    c
}

pub fn write_atomic(name: &str, text: &str) -> std::io::Result<()> {
    let tmp = dir().join(format!("{name}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(tmp, dir().join(name))
}

pub fn save(c: &Config) -> Result<(), String> {
    let text = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    write_atomic("config.json", &text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_overrides_only_what_it_sets() {
        let base = Look { opacity: Some(200), border: "#ff0000".into(), ..Default::default() };
        let rule = Look { border: "#00ff00".into(), topmost: true, ..Default::default() };
        let m = base.merged(&rule);
        assert_eq!(m.opacity, Some(200));
        assert_eq!(m.border, "#00ff00");
        assert!(m.topmost);
    }

    #[test]
    fn picks_wallpaper_by_screen_then_time() {
        let pick = |screen, start, scene: &str| Pick { screen, start, scene: scene.into(), file: String::new() };
        let mut w = Wallpaper { scene: "main".into(), schedule_on: true, ..Default::default() };
        w.schedule = vec![pick(0, 8 * 60, "day"), pick(0, 20 * 60, "night")];
        assert_eq!(w.resolve(0, 9 * 60).scene, "day");
        assert_eq!(w.resolve(0, 23 * 60).scene, "night");
        assert_eq!(w.resolve(0, 60).scene, "night", "carries over midnight");
        w.screens = vec![pick(1, 0, "side")];
        assert_eq!(w.resolve(1, 9 * 60).scene, "side");
        w.schedule_on = false;
        assert_eq!(w.resolve(0, 9 * 60).scene, "main");
    }

    #[test]
    fn partial_json_fills_defaults() {
        let c: Config = serde_json::from_str(r#"{"rainbow":true}"#).unwrap();
        assert!(c.rainbow);
        assert_eq!(c.movement.modifier, "alt");
        assert!(!c.hotkeys.is_empty());
    }
}
