# Freeframe

Window customization for Windows 11: transparency, border and title colors, corners,
Alt-drag, snapping, tiling, saved layouts, hotkeys and screen corners.

## Build

    cd src-tauri
    cargo build --release

The program is `src-tauri/target/release/freeframe.exe`. Needs Rust 1.96+, the Visual
Studio C++ build tools and WebView2.

## Safety

- Unless you switch on "Deeper glass", no code is loaded into other programs. Their memory
  is never read, and games are never touched.
- It does use a low-level mouse hook and global hotkeys. Both are removed while a
  known game or a fullscreen app is running.
- This lowers anti-cheat risk but cannot guarantee it. Not verified with any anti-cheat
  vendor. Quit from the tray before playing if in doubt.
- Window changes are undone on quit, and on next start after a crash.

Settings live in `%APPDATA%\Freeframe`.

## Scrolling columns

A tiling arrangement where windows keep a readable width in a row that scrolls sideways,
in the spirit of niri. `Ctrl+Alt+Shift+S` turns it on. Columns out of view are parked off
screen and come back when you pause, quit or switch it off, and after a crash.

The edges of the neighbouring columns stay in view: click one to go there, or hold the move
modifier and Shift and turn the wheel.

## Control panel and dashboard

`Ctrl+Alt+Shift+Q` opens volume, music, a timer, shortcuts and power buttons.
`Ctrl+Alt+Shift+D` opens calendar, weather and computer load. Every shortcut can be changed or reset on the Hotkeys page.

## Wallpaper

The Wallpaper page is a switcher with live preview: 24 built-in GPU scenes, your own
files, favourites, Wallhaven (safe-for-work only) and the Steam Workshop. Web pages,
Shadertoy-style shaders and widgets are supported too.

Still pictures can be given movement with the switcher's "Movement" button: a slow zoom,
following the mouse, pulsing with the music, and rain, snow or fireflies on top.

### Wallpaper Engine (optional, needs to be owned on Steam)

- Downloaded video and picture items are played by Freeframe. Scene and web items are
  handed to Wallpaper Engine, which Freeframe starts if needed. Gestures move windows
  instantly unless you turn that off.
- Workshop search uses your own Steam Web API key (guide inside the app). It is stored
  only on your PC, encrypted with Windows DPAPI, never exported, and sent only to
  api.steampowered.com.
- Downloading subscribes through the Steam library in your Wallpaper Engine folder, in a
  short-lived helper process. Nothing from Valve is shipped with Freeframe.

### Resource use

The wallpaper pauses when covered and unloads after 20 seconds. The settings window is
destroyed when closed. Presets: Battery saver, Balanced, Best looking.

## Taskbar, widgets and animations

- Taskbar transparency and hiding, plus Windows' own taskbar and Start switches. Neither needs injection.
- Clickable music, weather (Open-Meteo) and calendar widgets on the desktop.
- A different wallpaper per screen or by time of day.
- Optional fade, rise or drop when windows open.

## Picture in picture

`Ctrl+Alt+Shift+P` (or a gesture you choose) keeps a small live copy of a window on top.
Drag to move, wheel to resize, Ctrl+wheel to fade, Shift+drag to crop, click to go to
the window, right-click to close. Protected video shows black in a copy; use the
browser's own picture-in-picture for that.

## Sounds

Optional soft sounds (Paper, Glass or Wood, or your own WAV files) for snapping,
maximizing, minimizing, closing and switching desktops. Off by default, and silent in
games and fullscreen apps.

## Top bar

A pill (now playing, music controls, timer, volume) and a status island with a calendar. Desktop only by default, or always on top with maximized windows
kept below it. It steps aside for fullscreen apps and games. No injection.

## Look

Lavender, warm paper or liquid glass, light or dark, with colors taken from your wallpaper if you like.
With glass, the taskbar is blurred and other apps' windows are slightly see-through.
Glass is drawn plain on battery.

## Window switcher

An optional replacement for Alt+Tab with large live previews. Arrows or Tab to move, let go
of Alt to switch, Esc to cancel. It can also be opened from a gesture or hotkey.

## Sharing a look

Settings can save your colors and style as one `.fftheme` file. A theme holds only look
settings: no programs, scripts, shortcuts or file paths are read from it.

## Deeper glass

Off by default. With Liquid glass on, this also gives glass to the Start menu, quick
settings, the Settings app and Calculator.

**Warning:** it works by loading a small module into those four Windows programs. The chance
of an anti-cheat ban is believed to be very small, but it is never zero. Use it at your own
risk. It never loads into games, and it is removed from Start and quick settings while a game
runs. Windows updates can break it.

## Windows accent color

Optional: the Windows accent color follows the wallpaper. Your own color is saved first and
put back when you switch this off or quit.

## Install

Download `Freeframe_x.y.z_x64-setup.exe` from the Releases page. The installer is not code
signed, so Windows SmartScreen will warn: choose "More info", then "Run anyway". When a newer
release exists, Freeframe shows an install button. Pressing it downloads the installer from
this repository, checks it against the SHA-256 GitHub publishes, and installs it. Nothing
is downloaded without that press.

## Build

    cd src-tauri
    cargo build --release                 # the program
    npx @tauri-apps/cli build             # the installer

To publish a release, raise the version in `Cargo.toml` and `tauri.conf.json`, then push a
tag such as `v0.3.0`.

## License

MIT, see [LICENSE](LICENSE).
