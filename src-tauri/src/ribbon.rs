//! Scrolling columns: windows keep a readable width in a row that is wider than
//! the screen. Columns scrolled out of view are parked far off every screen, so
//! the list of parked windows is written down and they can always be brought back.

use crate::geometry::Rect;
use crate::{config, win};
use std::collections::{HashMap, HashSet};

/// Parked windows sit left of this; no monitor arrangement reaches that far.
const PARK: i32 = -20000;
const FILE: &str = "parked.json";
/// The column widths the hotkey steps through, in percent of the screen.
pub const STEPS: [u8; 4] = [33, 50, 67, 100];

#[derive(Default)]
pub struct Ribbon {
    /// width of each column, percent of the screen
    pub widths: HashMap<isize, u8>,
    /// which monitor's row a window belongs to; a parked window is on none
    pub home: HashMap<isize, isize>,
    pub offsets: HashMap<isize, i32>,
    /// the column last focused on each monitor
    pub focus: HashMap<isize, isize>,
    /// each monitor's row as last laid out, and where its focused column was
    pub rows: HashMap<isize, Vec<isize>>,
    pub spot: HashMap<isize, (isize, i32)>,
    parked: HashSet<isize>,
}

pub fn next_step(width: u8) -> u8 {
    STEPS.iter().copied().find(|&s| s > width).unwrap_or(STEPS[0])
}

impl Ribbon {
    pub fn is_parked(&self, id: isize) -> bool {
        self.parked.contains(&id)
    }

    fn write(&self) {
        let ids: Vec<isize> = self.parked.iter().copied().collect();
        if let Ok(text) = serde_json::to_string(&ids) {
            let _ = config::write_atomic(FILE, &text);
        }
    }

    pub fn park(&mut self, id: isize, size: Rect) {
        // written down first, so a crash between the two cannot lose the window
        if self.parked.insert(id) {
            self.write();
        }
        win::set_rect(win::hwnd(id), Rect::new(PARK - size.w, size.y, size.w, size.h));
    }

    pub fn shown(&mut self, id: isize) {
        if self.parked.remove(&id) {
            self.write();
        }
    }

    /// Brings every parked window back onto its screen.
    pub fn unpark_all(&mut self) {
        if self.parked.is_empty() {
            return;
        }
        let monitors = win::monitors();
        for &id in &self.parked {
            let monitor = self.home.get(&id).copied().and_then(|h| monitors.iter().copied().find(|m| m.0 as isize == h));
            bring_back(id, monitor.unwrap_or_else(|| win::monitor_at(0, 0)));
        }
        self.parked.clear();
        self.write();
    }
}

fn bring_back(id: isize, monitor: windows::Win32::Graphics::Gdi::HMONITOR) {
    let h = win::hwnd(id);
    let (area, _) = win::work_area(monitor);
    let r = win::window_rect(h);
    let (w, ht) = (r.w.clamp(200, area.w.max(200)), r.h.clamp(150, area.h.max(150)));
    let to = Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - ht) / 2, w, ht);
    if win::minimized(h) {
        win::set_restore_rect(h, to);
    } else {
        win::set_rect(h, to);
    }
}

/// After a crash: anything still parked from last time comes back.
pub fn recover() {
    let Ok(text) = std::fs::read_to_string(config::dir().join(FILE)) else { return };
    for id in serde_json::from_str::<Vec<isize>>(&text).unwrap_or_default() {
        let h = win::hwnd(id);
        // the handle may have been reused since, so only windows still parked are moved
        if win::exists(h) && (win::minimized(h) || win::window_rect(h).x < PARK / 2) {
            bring_back(id, win::monitor_at(0, 0));
        }
    }
    let _ = std::fs::remove_file(config::dir().join(FILE));
}

#[cfg(test)]
mod tests {
    #[test]
    fn widths_step_and_wrap() {
        assert_eq!(super::next_step(33), 50);
        assert_eq!(super::next_step(45), 50);
        assert_eq!(super::next_step(100), 33);
    }
}
