# Freeframe

Window customization for Windows 11: transparency, border and title colors, corners,
Alt-drag, snapping, tiling, saved layouts, hotkeys and screen corners.

## Build

    cd src-tauri
    cargo build --release

The program is `src-tauri/target/release/freeframe.exe`. Needs Rust 1.96+, the Visual
Studio C++ build tools and WebView2.

## Safety

- No code is injected into other processes and their memory is never read.
- It does use a low-level mouse hook and global hotkeys. Both are removed while a
  known game or a fullscreen app is running.
- This lowers anti-cheat risk but cannot guarantee it. Not verified with any anti-cheat
  vendor. Quit from the tray before playing if in doubt.
- Window changes are undone on quit, and on next start after a crash.

Settings live in `%APPDATA%\Freeframe`.

## Wallpaper

The Wallpaper page is a switcher with live preview: 24 built-in GPU scenes, your own
files, favourites, Wallhaven (safe-for-work only) and the Steam Workshop. Web pages,
Shadertoy-style shaders and widgets are supported too.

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

- Taskbar transparency and hiding, plus Windows' own taskbar and Start switches. Nothing is
  injected. For deeper restyling the app links to Windhawk, which you install yourself; close
  it before playing games with anti-cheat.
- Clickable music, weather (Open-Meteo) and calendar widgets on the desktop.
- A different wallpaper per screen or by time of day.
- Optional fade, rise or drop when windows open.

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
