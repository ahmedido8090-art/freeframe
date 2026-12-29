//! Placing our own window behind the desktop icons. This re-parents a window we
//! own; no code is loaded into Explorer.

use crate::geometry::Rect;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE};
use windows::Win32::UI::WindowsAndMessaging::*;

fn progman() -> Option<HWND> {
    unsafe { FindWindowW(w!("Progman"), None) }.ok()
}

fn child(parent: HWND, class: windows::core::PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(Some(parent), None, class, None) }.ok()
}

/// The top-level window that currently hosts the desktop icons, and the icon view.
fn icon_view() -> Option<(HWND, HWND)> {
    if let Some(p) = progman() {
        if let Some(v) = child(p, w!("SHELLDLL_DefView")) {
            return Some((p, v));
        }
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if let Some(v) = child(h, w!("SHELLDLL_DefView")) {
            unsafe { *(l.0 as *mut Option<(HWND, HWND)>) = Some((h, v)) };
            return false.into();
        }
        true.into()
    }
    let mut found: Option<(HWND, HWND)> = None;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Puts `h` between the Windows wallpaper and the desktop icons, covering `screen`.
pub fn attach(h: HWND, screen: Rect) -> bool {
    let Some(pm) = progman() else { return false };
    unsafe {
        // asks Explorer to create the WorkerW layer used on older builds
        let _ = SendMessageTimeoutW(pm, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
    }
    // Windows 11 24H2 and later keep the icons and wallpaper as children of Progman
    let layered_desktop =
        unsafe { GetWindowLongPtrW(pm, GWL_EXSTYLE) } as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
    let (parent, above) = if layered_desktop {
        let Some(view) = child(pm, w!("SHELLDLL_DefView")) else { return false };
        (pm, Some(view))
    } else {
        let Some((host, _)) = icon_view() else { return false };
        let worker = unsafe { FindWindowExW(None, Some(host), w!("WorkerW"), None) };
        let Ok(worker) = worker else { return false };
        (worker, None)
    };
    unsafe {
        SetWindowLongPtrW(h, GWL_STYLE, (WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN).0 as isize);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        if SetParent(h, Some(parent)).is_err() {
            return false;
        }
        let mut origin = RECT::default();
        let _ = GetWindowRect(parent, &mut origin);
        SetWindowPos(h, above, screen.x - origin.left, screen.y - origin.top, screen.w, screen.h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED)
        .is_ok()
    }
}

/// Keeps `h` under the desktop icons; showing a window can raise it above them.
pub fn keep_below_icons(h: HWND) {
    let Some(pm) = progman() else { return };
    let Some(view) = child(pm, w!("SHELLDLL_DefView")) else { return };
    if unsafe { GetParent(h) }.ok() != Some(pm) {
        return; // older layout: the icons are in a different window altogether
    }
    let mut above = unsafe { GetWindow(h, GW_HWNDPREV) };
    while let Ok(a) = above {
        if a == view {
            return; // already below
        }
        above = unsafe { GetWindow(a, GW_HWNDPREV) };
    }
    unsafe {
        let _ = SetWindowPos(h, Some(view), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

/// False once Explorer has restarted and taken our parent window with it.
pub fn attached(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() && !GetAncestor(h, GA_PARENT).is_invalid() && GetAncestor(h, GA_ROOT) != h }
}

pub fn repaint() {
    if let Some(p) = progman() {
        unsafe {
            let _ = RedrawWindow(Some(p), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }
}

/// Shows or hides the desktop icons for this session only.
pub fn show_icons(show: bool) {
    let Some((_, view)) = icon_view() else { return };
    let Some(list) = child(view, w!("SysListView32")) else { return };
    unsafe {
        if IsWindowVisible(list).as_bool() != show {
            let _ = ShowWindowAsync(list, if show { SW_SHOWNA } else { SW_HIDE });
        }
    }
}
