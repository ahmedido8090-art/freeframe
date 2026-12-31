# Patch notes

Each section below is published as the notes of the matching release.

## 0.5.5

### Fixed
- A window title bar, with minimize, maximize and close buttons, could be drawn over the top
  bar, for example after restarting the PC.

## 0.5.4

### Added
- Scrolling columns: the edges of the columns to the left and right stay in view, and clicking
  one brings it in. Can be switched off on the Tiling page.
- Scrolling columns: hold Alt (your move key) and Shift and scroll to move along the row.

### Fixed
- Picking a program on the taskbar did not bring it into view if it had a dialog open.
- Clicking the taskbar or the desktop no longer re-arranges the windows.
- Closing a column next to the one you are using no longer shifts yours more than it has to.
- Minimizing or maximizing a window no longer loses its place in the row, and closing the
  focused one goes to its neighbour instead of the start.

## 0.5.3

### Fixed
- "Start with Windows" now starts Freeframe as soon as you sign in. Before, it waited behind
  your other startup programs, sometimes for minutes. It now uses a scheduled task, so it no
  longer appears under Startup apps in Task Manager.
- A late startup launch no longer opens the window of a Freeframe that is already running.

## 0.5.2

### Added
- Movement for still pictures, including Wallhaven ones: slow zoom and drift, following the
  mouse, pulsing with the music, and rain, snow or fireflies on top. Choose it with the
  "Movement" button in the wallpaper switcher.

### Removed
- Synced lyrics in the top bar, along with their shortcut and panel button, because of a
  memory leak. Freeframe no longer sends song names to lrclib.net.

### Fixed
- Freeframe could pile up thousands of stuck threads and slow the PC, including the mouse
  and gestures. It now asks Windows what is playing over a single connection.

## 0.5.1

### Fixed
- Gestures could stop working after a few uses, following a moment of slow mouse movement.
  The mouse hook no longer sends key presses while Windows is waiting for its answer, and
  Freeframe now installs the hook again if Windows drops it.
- With two scrolling columns side by side, resizing one pushed the other off the screen.
  The other now takes the remaining space.
- Dragging a window's own border onto its neighbour no longer swaps the two.

### Improved
- While you resize one of two columns, the other follows the mouse live.

### Added
- Crashes, hangs and mouse hook trouble are recorded in `%APPDATA%\Freeframe\hook.log`.
  It holds program names and window types, not window titles, and stays on your PC.

## 0.5.0

- Redesigned interface with a new "Dark lavender" look, a grouped sidebar and Ctrl+K search.
  "Warm paper" and "Liquid glass" are still there.
- Start page with four gesture cards; themes moved to Looks.
- Scrolling columns tiling: windows keep their width and the row scrolls.
- Control panel and dashboard windows, each with its own shortcut.
- Synced lyrics in the top bar (off by default; sends title and artist to lrclib.net).
- Every hotkey has a reset button, plus "Reset all".
- The wallpaper is no longer unloaded when a full-screen or maximized window covers it.

## 0.4.0

- Top bar.
- Liquid glass style.
- Picture-in-picture for any window.
- Sounds for window actions.
- Window switcher with live previews in place of Alt+Tab.
- First-run walkthrough and shareable theme files.
- Windows accent colour that follows the wallpaper.
- Optional "Deeper glass" for the Start menu, quick settings, Settings and Calculator.

## 0.3.2

- Install updates from inside the app, checked against the published SHA-256.
- Wallpaper Engine is started if needed and confirmed to be drawing; the wallpaper switch
  stays on while it plays.
- Gestures place windows without any animation (can be turned off).

## 0.3.1

- Swipes act as soon as they cross the set distance, without waiting for the button release.
- The mouse hook has its own high-priority thread.

## 0.3.0

First release.

- Window transparency, border and title colours, and corners.
- Alt-drag, snapping, tiling, saved layouts, hotkeys and screen corners.
- Wallpaper switcher with built-in animated scenes, your own files, Wallhaven, the Steam
  Workshop and optional Wallpaper Engine support.
- Taskbar transparency and hiding.
- Music, weather and calendar widgets.
- A different wallpaper per screen or by time of day.
