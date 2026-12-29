//! Applies appearance settings to windows and remembers how to undo them.

use crate::config::{self, Look};
use crate::win;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::{WS_EX_LAYERED, WS_EX_TOPMOST};

const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

#[derive(Serialize, Deserialize, Clone, Default)]
struct Original {
    pid: u32,
    /// we added WS_EX_LAYERED
    added_layered: bool,
    /// alpha a window that was already layered had before us
    alpha: Option<u8>,
    made_topmost: bool,
    dwm: bool,
}

/// What was last sent to a window, so unchanged windows are not touched again.
#[derive(Default, Clone, PartialEq)]
struct Applied {
    alpha: Option<u8>,
    border: u32,
    look: Look,
}

#[derive(Default)]
pub struct Looks {
    originals: HashMap<isize, Original>,
    applied: HashMap<isize, Applied>,
    dirty: bool,
}

/// "#rrggbb" -> COLORREF (0x00bbggrr)
pub fn colorref(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some((v & 0x00ff00) | (v >> 16) | ((v & 0xff) << 16))
}

impl Looks {
    pub fn apply(&mut self, id: isize, look: &Look, focused: bool, rainbow: Option<u32>) {
        let h = win::hwnd(id);
        let alpha = if focused { look.opacity } else { look.inactive_opacity.or(look.opacity) };
        // never let a window become invisible
        let alpha = alpha.map(|a| a.max(40)).filter(|&a| a < 255);
        let border_text = if focused || look.inactive_border.is_empty() { &look.border } else { &look.inactive_border };
        let border = rainbow.filter(|_| focused).or_else(|| colorref(border_text)).unwrap_or(COLOR_DEFAULT);
        let next = Applied { alpha, border, look: look.clone() };
        let prev = self.applied.get(&id).cloned();
        if prev.as_ref() == Some(&next) {
            return;
        }
        let wants_anything = alpha.is_some() || border != COLOR_DEFAULT || *look != Look::default();
        if prev.is_none() && !wants_anything {
            return;
        }
        let orig = self.originals.entry(id).or_insert_with(|| {
            self.dirty = true;
            Original { pid: win::pid(h), ..Default::default() }
        });

        // opacity
        match alpha {
            Some(a) => {
                if win::ex_style(h) & WS_EX_LAYERED.0 == 0 {
                    win::set_ex_style(h, win::ex_style(h) | WS_EX_LAYERED.0);
                    orig.added_layered = true;
                    self.dirty = true;
                }
                if !orig.added_layered && orig.alpha.is_none() {
                    orig.alpha = win::alpha(h);
                    self.dirty = true;
                }
                // a layered window without a readable alpha draws itself; leave it alone
                if orig.added_layered || orig.alpha.is_some() {
                    win::set_alpha(h, a);
                }
            }
            None => restore_alpha(id, orig),
        }

        let topmost_now = win::ex_style(h) & WS_EX_TOPMOST.0 != 0;
        if look.topmost && !topmost_now {
            win::set_topmost(h, true);
            orig.made_topmost = true;
            self.dirty = true;
        } else if !look.topmost && orig.made_topmost {
            win::set_topmost(h, false);
            orig.made_topmost = false;
            self.dirty = true;
        }

        let old = prev.as_ref().map(|p| &p.look);
        let changed = |f: fn(&Look) -> &String| old.map_or(!f(look).is_empty(), |o| f(o) != f(look));
        if prev.as_ref().map_or(border != COLOR_DEFAULT, |p| p.border != border) {
            win::dwm_set(h, DWMWA_BORDER_COLOR, border);
            orig.dwm = true;
        }
        if changed(|l| &l.caption) {
            win::dwm_set(h, DWMWA_CAPTION_COLOR, colorref(&look.caption).unwrap_or(COLOR_DEFAULT));
            orig.dwm = true;
        }
        if changed(|l| &l.caption_text) {
            win::dwm_set(h, DWMWA_TEXT_COLOR, colorref(&look.caption_text).unwrap_or(COLOR_DEFAULT));
            orig.dwm = true;
        }
        if changed(|l| &l.corners) {
            let v = match look.corners.as_str() {
                "square" => 1,
                "round" => 2,
                "small" => 3,
                _ => 0,
            };
            win::dwm_set(h, DWMWA_WINDOW_CORNER_PREFERENCE, v);
            orig.dwm = true;
        }
        if changed(|l| &l.backdrop) {
            let v = match look.backdrop.as_str() {
                "none" => 1,
                "mica" => 2,
                "acrylic" => 3,
                "tabbed" => 4,
                _ => 0,
            };
            win::dwm_set(h, DWMWA_SYSTEMBACKDROP_TYPE, v);
            orig.dwm = true;
        }
        if old.map_or(look.dark_title, |o| o.dark_title != look.dark_title) {
            win::dwm_set(h, DWMWA_USE_IMMERSIVE_DARK_MODE, look.dark_title as u32);
            orig.dwm = true;
        }
        self.applied.insert(id, next);
    }

    pub fn restore(&mut self, id: isize) {
        self.applied.remove(&id);
        if let Some(mut o) = self.originals.remove(&id) {
            undo(id, &mut o);
            self.dirty = true;
        }
    }

    pub fn restore_all(&mut self) {
        for id in self.originals.keys().copied().collect::<Vec<_>>() {
            self.restore(id);
        }
        self.flush();
    }

    /// Drop windows that no longer exist and save the undo journal if it changed.
    pub fn flush(&mut self) {
        let before = self.originals.len();
        self.originals.retain(|&id, o| win::pid(win::hwnd(id)) == o.pid);
        let originals = &self.originals;
        self.applied.retain(|id, _| originals.contains_key(id));
        if self.dirty || before != self.originals.len() {
            if let Ok(t) = serde_json::to_string(&self.originals) {
                let _ = config::write_atomic("undo.json", &t);
            }
            self.dirty = false;
        }
    }

    /// Undo whatever a previous run left behind (crash, forced shutdown).
    pub fn recover() {
        let path = config::dir().join("undo.json");
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        if let Ok(map) = serde_json::from_str::<HashMap<isize, Original>>(&text) {
            for (id, mut o) in map {
                // window handles get reused, so require the same owner
                if win::pid(win::hwnd(id)) == o.pid {
                    undo(id, &mut o);
                }
            }
        }
        let _ = std::fs::remove_file(path);
    }
}

fn restore_alpha(id: isize, o: &mut Original) {
    let h = win::hwnd(id);
    if o.added_layered {
        win::set_alpha(h, 255);
        win::set_ex_style(h, win::ex_style(h) & !WS_EX_LAYERED.0);
        o.added_layered = false;
    } else if let Some(a) = o.alpha.take() {
        win::set_alpha(h, a);
    }
}

fn undo(id: isize, o: &mut Original) {
    let h = win::hwnd(id);
    restore_alpha(id, o);
    if o.made_topmost {
        win::set_topmost(h, false);
    }
    if o.dwm {
        for a in [DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR] {
            win::dwm_set(h, a, COLOR_DEFAULT);
        }
        for a in [DWMWA_WINDOW_CORNER_PREFERENCE, DWMWA_SYSTEMBACKDROP_TYPE] {
            win::dwm_set(h, a, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn colors() {
        assert_eq!(super::colorref("#ff8000"), Some(0x0080ff));
        assert_eq!(super::colorref(""), None);
        assert_eq!(super::colorref("#fff"), None);
    }
}
