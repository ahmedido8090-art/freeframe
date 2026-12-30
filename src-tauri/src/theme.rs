//! A look, shared as one file. Only the fields listed here are read, so a theme
//! from a stranger cannot carry programs, scripts, hotkeys or file paths.

use crate::config::{Animations, Cards, Config, Look, TopBar};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Theme {
    /// marks the file as a theme, and which version of the format it is
    pub freeframe_theme: u32,
    pub look: Look,
    pub app_style: String,
    pub app_theme: String,
    pub glass_solid: u8,
    pub match_wallpaper: bool,
    pub rainbow: bool,
    pub rainbow_speed: u8,
    pub breathe: bool,
    pub animations: Animations,
    pub taskbar_opacity: u8,
    pub top_bar: TopBar,
    pub cards: Cards,
    /// a built-in scene, or empty to leave the wallpaper alone
    pub scene: String,
    pub colors: [String; 3],
}

/// Scenes that are drawn by us. The other kinds point at files on one computer,
/// and "web" wallpapers run scripts.
fn built_in(scene: &str) -> bool {
    !matches!(scene, "" | "image" | "video" | "web" | "shader") && scene.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn color(s: &str) -> bool {
    crate::looks::colorref(s).is_some()
}

impl Theme {
    pub fn of(c: &Config) -> Theme {
        Theme {
            freeframe_theme: 1,
            look: c.look.clone(),
            app_style: c.app_style.clone(),
            app_theme: c.app_theme.clone(),
            glass_solid: c.glass_solid,
            match_wallpaper: c.match_wallpaper,
            rainbow: c.rainbow,
            rainbow_speed: c.rainbow_speed,
            breathe: c.breathe,
            animations: c.animations.clone(),
            taskbar_opacity: c.taskbar.opacity,
            top_bar: c.top_bar.clone(),
            cards: c.cards.clone(),
            scene: if built_in(&c.wallpaper.scene) { c.wallpaper.scene.clone() } else { String::new() },
            colors: c.wallpaper.colors.clone(),
        }
    }

    pub fn read(text: &str) -> Result<Theme, String> {
        let t: Theme = serde_json::from_str(text).map_err(|_| "This is not a Freeframe theme".to_string())?;
        if t.freeframe_theme != 1 {
            return Err("This theme was made by a newer Freeframe".into());
        }
        Ok(t)
    }

    pub fn apply(self, c: &mut Config) {
        c.look = self.look;
        // never make windows invisible or unusable
        c.look.opacity = c.look.opacity.map(|a| a.max(100));
        c.look.inactive_opacity = c.look.inactive_opacity.map(|a| a.max(100));
        c.look.topmost = false;
        if matches!(self.app_style.as_str(), "lavender" | "paper" | "glass") {
            c.app_style = self.app_style;
        }
        if matches!(self.app_theme.as_str(), "auto" | "light" | "dark") {
            c.app_theme = self.app_theme;
        }
        c.glass_solid = self.glass_solid.clamp(70, 100);
        c.match_wallpaper = self.match_wallpaper;
        c.rainbow = self.rainbow;
        c.rainbow_speed = self.rainbow_speed.clamp(1, 10);
        c.breathe = self.breathe;
        c.animations = self.animations;
        c.animations.duration_ms = c.animations.duration_ms.clamp(80, 600);
        c.taskbar.opacity = self.taskbar_opacity.clamp(20, 100);
        let lyrics = c.top_bar.lyrics;
        c.top_bar = self.top_bar;
        c.top_bar.lyrics = lyrics;
        c.top_bar.height = c.top_bar.height.clamp(24, 64);
        c.top_bar.opacity = c.top_bar.opacity.clamp(30, 100);
        c.cards = self.cards;
        if self.colors.iter().all(|s| color(s)) {
            c.wallpaper.colors = self.colors;
        }
        if built_in(&self.scene) {
            c.wallpaper.scene = self.scene;
            c.wallpaper.file.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_carries_looks_and_nothing_else() {
        let mut mine = Config::default();
        mine.gestures.double_click = "run:C:\\keep.exe".into();
        let mut theirs = Config { app_style: "glass".into(), ..Default::default() };
        theirs.gestures.double_click = "run:C:\\bad.exe".into();
        theirs.wallpaper.scene = "web".into();
        theirs.wallpaper.file = "C:\\bad.html".into();
        let text = serde_json::to_string(&Theme::of(&theirs)).unwrap();
        assert!(!text.contains("bad"), "{text}");
        Theme::read(&text).unwrap().apply(&mut mine);
        assert_eq!(mine.app_style, "glass");
        assert_eq!(mine.gestures.double_click, "run:C:\\keep.exe");
        assert!(mine.wallpaper.file.is_empty());
        assert!(Theme::read("{\"hotkeys\": []}").is_err());
    }
}
