//! Parked windows must always come back. Uses an invisible window of its own,
//! so nothing on the desktop is touched.

use freeframe::geometry::Rect;
use freeframe::ribbon::{self, Ribbon};
use freeframe::win;
use windows::core::w;
use windows::Win32::UI::WindowsAndMessaging::*;

/// set_rect is asynchronous, so let the message queue run.
fn settle() {
    let mut m = MSG::default();
    for _ in 0..20 {
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn parked_windows_come_back_after_unparking_and_after_a_crash() {
    // the list of parked windows goes to a throwaway folder, not the real one
    let folder = std::env::temp_dir().join(format!("freeframe-ribbon-{}", std::process::id()));
    std::env::set_var("APPDATA", &folder);
    let h = unsafe {
        CreateWindowExW(Default::default(), w!("STATIC"), w!("ribbon test"), WS_OVERLAPPEDWINDOW, 100, 100, 600, 400, None, None, None, None)
    }
    .unwrap();
    let id = win::id(h);
    let on_screen = || {
        let r = win::window_rect(h);
        let (area, _) = win::work_area(win::monitor_at(0, 0));
        r.x >= area.x && r.right() <= area.right()
    };

    let mut row = Ribbon::default();
    row.park(id, Rect::new(100, 100, 600, 400));
    settle();
    assert!(win::window_rect(h).right() <= -20000, "parked off every screen");
    row.unpark_all();
    settle();
    assert!(on_screen(), "{:?}", win::window_rect(h));

    row.park(id, Rect::new(100, 100, 600, 400));
    settle();
    drop(row); // as if the program had died here
    ribbon::recover();
    settle();
    assert!(on_screen(), "{:?}", win::window_rect(h));

    unsafe {
        let _ = DestroyWindow(h);
    }
    let _ = std::fs::remove_dir_all(folder);
}
