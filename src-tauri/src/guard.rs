//! Decides when Freeframe must get out of the way of games and anti-cheat.

use crate::config::Guard;
use crate::win;
use std::collections::HashMap;

/// Processes that mean a protected game is running. Anti-cheat services that
/// run all day (such as Vanguard's vgc.exe) are deliberately not listed.
const GAME_PROCESSES: &[&str] = &[
    "valorant-win64-shipping.exe",
    "league of legends.exe",
    "fortniteclient-win64-shipping.exe",
    "r5apex.exe",
    "r5apex_dx12.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "cs2.exe",
    "rainbowsix.exe",
    "tslgame.exe",
    "rustclient.exe",
    "eldenring.exe",
    "destiny2.exe",
    "cod.exe",
    "bf6.exe",
    "gta5.exe",
    "gta5_enhanced.exe",
    "robloxplayerbeta.exe",
    "escapefromtarkov.exe",
];

const GAME_FOLDERS: &[&str] = &["\\steamapps\\common\\", "\\riot games\\", "\\epic games\\", "\\xboxgames\\"];

/// Launchers and tools that live in game folders but are not games.
const NOT_GAMES: &[&str] = &["riotclientux.exe", "riot client.exe", "riotclientservices.exe", "epicgameslauncher.exe", "wallpaper32.exe", "wallpaper64.exe"];

pub fn is_game_name(exe: &str, extra: &[String]) -> bool {
    GAME_PROCESSES.contains(&exe) || extra.iter().any(|g| g.trim().eq_ignore_ascii_case(exe))
}

pub fn is_game_path(path: &str) -> bool {
    let name = path.rsplit('\\').next().unwrap_or("");
    !NOT_GAMES.contains(&name) && GAME_FOLDERS.iter().any(|f| path.contains(f))
}

/// Why we should be paused right now, if at all.
pub fn pause_reason(cfg: &Guard, procs: &HashMap<u32, String>) -> Option<String> {
    if let Some(name) = procs.values().find(|n| is_game_name(n, &cfg.games)) {
        return Some(format!("{name} is running"));
    }
    let fg = win::foreground();
    if fg.0.is_null() {
        return None;
    }
    let pid = win::pid(fg);
    // our own full-screen wallpaper switcher is not a game
    if pid == std::process::id() {
        return None;
    }
    if let Some(path) = win::process_path(pid) {
        if is_game_path(&path) {
            return Some(format!("game in front: {}", path.rsplit('\\').next().unwrap_or("")));
        }
    }
    (cfg.fullscreen && win::is_fullscreen(fg)).then(|| "fullscreen app in front".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_games() {
        assert!(is_game_name("valorant-win64-shipping.exe", &[]));
        assert!(is_game_name("mygame.exe", &["MyGame.exe".into()]));
        assert!(!is_game_name("vgc.exe", &[]));
        assert!(is_game_path(r"d:\steam\steamapps\common\hades\hades.exe"));
        assert!(!is_game_path(r"c:\riot games\riot client\riotclientservices.exe"));
        assert!(!is_game_path(r"c:\windows\notepad.exe"));
    }
}
