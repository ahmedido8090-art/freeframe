//! Styles a real window created by this test (nothing else on the desktop) and
//! checks that everything is undone, both normally and after a simulated crash.

use freeframe::config::Look;
use freeframe::looks::Looks;
use freeframe::win;
use windows::core::w;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn style_restore_and_recover() {
    let temp = std::env::temp_dir().join(format!("freeframe-test-{}", std::process::id()));
    std::env::set_var("APPDATA", &temp);
    let h = unsafe {
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("freeframe test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            60, 60, 320, 200, None, None, None, None)
    }
    .unwrap();
    let id = win::id(h);
    assert!(win::is_app_window(h));
    let before = win::ex_style(h);
    let look = Look { opacity: Some(180), inactive_opacity: Some(10), topmost: true, border: "#ff0000".into(), ..Default::default() };
    let styled = |l: &mut Looks| {
        l.apply(id, &look, true, None);
        l.flush();
        assert_eq!(win::alpha(h), Some(180));
        assert_ne!(win::ex_style(h) & WS_EX_TOPMOST.0, 0);
    };

    let mut looks = Looks::default();
    styled(&mut looks);
    looks.apply(id, &look, false, None);
    assert_eq!(win::alpha(h), Some(40), "windows never become invisible");
    looks.restore_all();
    assert_eq!(win::ex_style(h), before);

    // crash: the object vanishes without restoring, the journal stays on disk
    styled(&mut Looks::default());
    Looks::recover();
    assert_eq!(win::ex_style(h), before);

    unsafe { DestroyWindow(h).unwrap() };
    let _ = std::fs::remove_dir_all(temp);
}

/// Looks only at the installed library's function names; Steam is not contacted.
#[test]
fn wallpaper_engine_library_has_what_we_need() {
    if freeframe::steam::engine_dll().is_some() {
        assert!(freeframe::steam::library_usable());
    }
}
