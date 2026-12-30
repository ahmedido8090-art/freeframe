# Interface redesign

## Layout spec

| Token | Values |
|---|---|
| Spacing | 4, 8, 12, 16, 24, 32 px; page padding 32/40 |
| Radius | 6 (controls, nav), 10 (widgets), 14 (cards, palette) |
| Type | 26/600 page title, 15/600 card title, 13.5 body, 12–12.5 helper, 11 caps group label and badge |
| Sidebar | 224 px |

Surfaces are told apart by tone. A 1 px low-contrast line appears only between rows.

| Tier | Token | Dark | Light | Used for |
|---|---|---|---|---|
| Recessed | `--side` | `#101015` | `#e9e8f0` | sidebar |
| Canvas | `--paper` | `#17171e` | `#f5f5f9` | page |
| Raised | `--sheet` | `#1f1f28` | `#ffffff` | cards, palette |
| Control | `--over` | `#282833` | `#efeef6` | buttons, inputs |

The accent (`--accent`, lavender `#a99bf5`) marks only selection, "on" states, links, the
primary action and focus. Warm paper and Liquid glass are token overrides of the same layout.

## Structure

The stack stays Tauri 2 with plain JavaScript; no framework was added.

- **State** is one `Config` in Rust. The page edits its copy and calls `set_config`; Rust saves it,
  tells the engine and, for changes made outside the page, emits `config` back.
- **Window hooks** live on the engine thread and are reached only through `Command` and `Event`.
  The interface never touches another program's window.
- **Pages** are functions returning DOM nodes (`PAGES`), grouped by `NAV`. Search builds its index
  from the same pages, so a new setting is searchable without extra work.
- **New windows** (`panel`, `dash`) exist only while open (`overlay.rs`).
- **Scrolling columns:** layout is the pure function `geometry::ribbon`; parking and recovery of
  off-screen windows is `ribbon.rs`.

## Migration checklist

Phase 1, visual
- [x] Lavender tokens, tonal elevation, no double borders
- [x] Settings saved by 0.4.0 move to the new look once; Liquid glass is kept

Phase 2, navigation
- [x] Four sidebar groups, Ctrl+K search over pages, settings and actions
- [x] Status footer with a dot and one button

Phase 3, start page and features
- [x] Four cards with Active/Off, switch and Try it; other gestures folded away
- [x] Themes moved to Looks as presets
- [x] Scrolling columns, hotkey reset buttons, control panel, dashboard, lyrics in the top bar

Phase 4, to check by hand before release
- [ ] Scrolling columns with real apps: focus, move, resize, Alt+Tab to a hidden column
- [ ] The same with two monitors and different scaling
- [ ] Quit, pause and end the process from Task Manager: every window comes back
- [ ] Panel and dashboard open from their hotkeys and close on click-away
- [ ] Lyrics in the top bar with Spotify and a browser
