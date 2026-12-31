"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

let cfg, apps = [], autostart = false, status = { paused: false, reason: "", hotkey_errors: [] };
let current = "Start here", ruleExe = "", switcher, defaultKeys = {}, trying = "";
let deepProblem = "", screenList = [], switches = {}, info = ["", ""];

// ---------- actions, grouped for the pickers
const GROUPS = {
  "This window": { snap_left: "Snap to left half", snap_right: "Snap to right half", quarter_tl: "Top left quarter", quarter_tr: "Top right quarter",
    quarter_bl: "Bottom left quarter", quarter_br: "Bottom right quarter", maximize: "Maximize / restore", center: "Center", minimize: "Minimize",
    close: "Close", topmost: "Always on top", pip: "Picture in picture", video_pip: "Video pop-out (browser)", next_monitor: "Send to next monitor",
    opacity_up: "More solid", opacity_down: "More see-through" },
  "Focus and swap": { focus_left: "Focus left", focus_right: "Focus right", focus_up: "Focus up", focus_down: "Focus down",
    swap_left: "Swap left", swap_right: "Swap right", swap_up: "Swap up", swap_down: "Swap down" },
  "All windows": { tile_columns: "Tile as columns", tile_rows: "Tile as rows", tile_grid: "Tile as grid", tile_main: "Tile: main + stack",
    tile_dwindle: "Tile: dwindle", auto_tile: "Auto tiling on / off", scroll_tiling: "Scrolling columns on / off", column_width: "Change column width", minimize_others: "Minimize the others", minimize_all: "Minimize everything",
    restore_all: "Undo all looks" },
  "Windows and media": { show_desktop: "Show desktop", task_view: "Task view", desktop_prev: "Previous virtual desktop",
    desktop_next: "Next virtual desktop", screenshot: "Screenshot", lock: "Lock PC", volume_up: "Volume up", volume_down: "Volume down",
    mute: "Mute", media_play: "Play / pause", media_next: "Next track", media_prev: "Previous track" },
  "Freeframe": { switcher: "Window switcher", palette: "Command palette", wallpaper_picker: "Wallpaper switcher", wallpaper_toggle: "Wallpaper on / off", wallpaper_next: "Next wallpaper",
    control_panel: "Control panel", dashboard: "Dashboard" },
};
const ACTIONS = Object.assign({}, ...Object.values(GROUPS));
const layoutActions = () => Object.fromEntries(cfg.layouts.map(l => ["layout:" + l.name, "Layout: " + l.name]));
const allActions = () => ({ ...ACTIONS, ...layoutActions() });
const actionName = a => a.startsWith("run:") ? "Open " + a.split("\\").pop() : allActions()[a] || "Nothing";

// ---------- tiny DOM helpers (text is always set as text, never as HTML)
function el(tag, props = {}, ...kids) {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids.filter(k => k !== null && k !== undefined));
  return e;
}
const card = (title, ...rows) => el("section", { className: "card" }, el("h2", { textContent: title }), ...rows);
const row = (label, hint, ...controls) =>
  el("div", { className: "row" }, el("div", { className: "label" }, label, hint ? el("small", { textContent: hint }) : null), ...controls);
const button = (text, onclick, className = "") => el("button", { textContent: text, onclick, className });
const header = (title, lead) => el("div", {}, el("h1", { textContent: title }), el("p", { className: "lead", textContent: lead }));

let saveTimer;
function save() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => invoke("set_config", { config: cfg }).catch(e => toast("Could not save: " + e)), 150);
}
function toast(text) {
  const t = document.getElementById("toast");
  t.textContent = text;
  t.className = "show";
  clearTimeout(t.timer);
  t.timer = setTimeout(() => (t.className = ""), 2600);
}

function toggle(obj, key, label, hint, redraw) {
  const input = el("input", { type: "checkbox", checked: obj[key] });
  input.onchange = () => { obj[key] = input.checked; save(); if (redraw) render(); };
  return row(label, hint, input);
}
function slider(obj, key, label, min, max, unit, hint) {
  const out = el("output", { textContent: obj[key] + unit });
  const input = el("input", { type: "range", min, max, value: obj[key] });
  input.oninput = () => { obj[key] = Number(input.value); out.textContent = input.value + unit; save(); };
  return row(label, hint, input, out);
}
function select(obj, key, label, options, hint, redraw) {
  const s = el("select", {}, ...Object.entries(options).map(([value, text]) => el("option", { value, textContent: text })));
  s.value = obj[key];
  s.onchange = () => { obj[key] = typeof obj[key] === "number" ? Number(s.value) : s.value; save(); if (redraw) render(); };
  return row(label, hint, s);
}
/** A picker for "what should this do", including opening a program. */
function actionPicker(obj, key, omit = []) {
  const s = el("select", {}, el("option", { value: "", textContent: "Nothing" }));
  for (const [group, list] of Object.entries({ ...GROUPS, ...(cfg.layouts.length ? { Layouts: layoutActions() } : {}) })) {
    s.append(el("optgroup", { label: group }, ...Object.entries(list).filter(([a]) => !omit.includes(a))
      .map(([value, textContent]) => el("option", { value, textContent }))));
  }
  if (obj[key].startsWith("run:")) s.append(el("option", { value: obj[key], textContent: actionName(obj[key]) }));
  s.append(el("option", { value: "__run", textContent: "Open a program or file…" }));
  s.value = obj[key];
  s.onchange = async () => {
    if (s.value === "__run") {
      const path = await invoke("pick_file", { kind: "program" });
      if (path) obj[key] = "run:" + path;
    } else obj[key] = s.value;
    save(); render();
  };
  return s;
}
function color(obj, key, label, hint) {
  const input = el("input", { type: "color", value: obj[key] || "#a4492c" });
  const state = el("output", { textContent: obj[key] ? "" : "off" });
  input.oninput = () => { obj[key] = input.value; state.textContent = ""; save(); };
  return row(label, hint, state, input, button("Default", () => { obj[key] = ""; state.textContent = "off"; save(); }));
}
/** Slider for an optional 0-255 alpha, shown as percent. 100% means untouched. */
function opacity(obj, key, label, hint) {
  const pct = obj[key] == null ? 100 : Math.round(obj[key] / 2.55);
  const out = el("output", { textContent: pct + "%" });
  const input = el("input", { type: "range", min: 20, max: 100, value: pct });
  input.oninput = () => {
    obj[key] = input.value === "100" ? null : Math.round(input.value * 2.55);
    out.textContent = input.value + "%";
    save();
  };
  return row(label, hint, input, out);
}

/** A card with a moving demo and the controls that belong to it. */
const show = (title, hint, scene, ...controls) =>
  el("section", { className: "card gesture" }, scene, el("div", {}, el("h3", { textContent: title }),
    el("p", { textContent: hint }), ...controls));

const modName = () => ({ alt: "Alt", win: "Win", "ctrl+alt": "Ctrl+Alt" })[cfg.movement.modifier];

function lookControls(look) {
  return [
    card("Transparency",
      opacity(look, "opacity", "Focused window"),
      opacity(look, "inactive_opacity", "Other windows", "Lower this to dim everything you are not using")),
    card("Colors",
      color(look, "border", "Border, focused"),
      color(look, "inactive_border", "Border, others"),
      color(look, "caption", "Title bar", "Apps that draw their own title bar ignore this"),
      color(look, "caption_text", "Title text")),
    card("Shape and material",
      select(look, "corners", "Corners", { "": "Windows default", square: "Square", round: "Round", small: "Slightly round" }),
      select(look, "backdrop", "Backdrop material", { "": "App default", mica: "Mica", acrylic: "Acrylic", tabbed: "Tabbed Mica", none: "None" },
        "Only visible in apps that leave their background see-through"),
      toggle(look, "dark_title", "Force dark title bar"),
      toggle(look, "topmost", "Keep on top")),
  ];
}

// ---------- themes: one click sets window looks and wallpaper colors together
const THEMES = {
  "Violet night": { colors: ["#8b7bff", "#3fd6ff", "#0a0c1a"], scene: "aurora", focus: 255, other: 235, caption: "#14162a" },
  "Neon city": { colors: ["#ff3d9a", "#27e0ff", "#0d0620"], scene: "synthwave", focus: 250, other: 225, caption: "#1a0b2e" },
  "Mocha": { colors: ["#cba6f7", "#89b4fa", "#1e1e2e"], scene: "flow", focus: 248, other: 230, caption: "#1e1e2e" },
  "Forest": { colors: ["#a7c957", "#5fa8a0", "#101a14"], scene: "fireflies", focus: 255, other: 235, caption: "#16241b" },
  "Ember": { colors: ["#ff7a45", "#ffc857", "#180b08"], scene: "mountains", focus: 255, other: 232, caption: "#24120d" },
  "Sakura": { colors: ["#ff9ec4", "#b9a6ff", "#1c1020"], scene: "sakura", focus: 255, other: 238, caption: "#2a1830" },
  "Terminal": { colors: ["#4dff88", "#1aa866", "#020a05"], scene: "matrix", focus: 245, other: 215, caption: "#04140a" },
  "Mono calm": { colors: ["#c9ced8", "#7b8494", "#101216"], scene: "topo", focus: 255, other: 240, caption: "#17191f" },
};
function applyTheme(t) {
  Object.assign(cfg.look, { opacity: t.focus === 255 ? null : t.focus, inactive_opacity: t.other, caption: t.caption,
    caption_text: "#f2f3fa", border: t.colors[0], inactive_border: t.caption, corners: "round", dark_title: true });
  Object.assign(cfg.wallpaper, { colors: [...t.colors], scene: t.scene });
  Object.assign(cfg, { looks_enabled: true, rainbow: false, match_wallpaper: false });
  save(); render();
}

const PALETTES = [["#8b7bff", "#3fd6ff", "#0a0c1a"], ["#ff3d9a", "#27e0ff", "#0d0620"], ["#4dff88", "#1aa866", "#020a05"],
  ["#ff7a45", "#ffc857", "#180b08"], ["#ff9ec4", "#b9a6ff", "#1c1020"], ["#5ab0ff", "#1d4ed8", "#040b1c"],
  ["#ff5964", "#ffe066", "#12060c"], ["#e8ecf4", "#7b8494", "#0c0e12"]];
/** Quality presets trade smoothness for graphics load. */
const PRESETS = { "Battery saver": { fps: 15, scale: 40 }, Balanced: { fps: 24, scale: 60 }, "Best looking": { fps: 60, scale: 100 } };

const WIDGETS = { clock: "Clock", date: "Date", greeting: "Greeting", stats: "CPU and memory", media: "Now playing",
  visualizer: "Music bars", text: "Your own text",
  vclock: "Vertical clock", todo: "To-do list", quote: "Quote of the day" };
const PLACES = ["Top left", "Top", "Top right", "Left", "Middle", "Right", "Bottom left", "Bottom", "Bottom right"];
function widgetRows() {
  const w = cfg.wallpaper;
  return Object.entries(WIDGETS).map(([kind, name], i) => {
    const mine = w.widgets.find(x => x.kind === kind);
    const on = el("input", { type: "checkbox", checked: !!mine });
    on.onchange = () => {
      w.widgets = w.widgets.filter(x => x.kind !== kind);
      if (on.checked) w.widgets.push({ kind, place: [4, 4, 1, 6, 8, 7, 3, 0, 5, 6][i], size: kind === "clock" ? 7 : 3,
        text: { text: "stay focused", todo: "Drink water; Finish the thing; Go outside" }[kind] || "" });
      save(); render();
    };
    if (!mine) return row(name, null, on);
    const place = el("select", {}, ...PLACES.map((p, n) => el("option", { value: n, textContent: p })));
    place.value = mine.place;
    place.onchange = () => { mine.place = Number(place.value); save(); };
    const size = el("input", { type: "range", min: 1, max: 12, value: mine.size, className: "short" });
    size.oninput = () => { mine.size = Number(size.value); save(); };
    const text = kind === "text" || kind === "todo"
      ? el("input", { value: mine.text, maxLength: 400, size: 16, title: kind === "todo" ? "Separate tasks with ;" : "" }) : null;
    if (text) text.oninput = () => { mine.text = text.value; save(); };
    return row(name, null, text, place, size, on);
  });
}

const sceneName = p => SCENES[p.scene]?.[0] || p.file.split("\\").pop() || p.scene;
const clock = minutes => `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;

/** Different wallpapers per screen or by time of day, taken from the current choice. */
function schedules() {
  const w = cfg.wallpaper;
  const current_ = () => ({ scene: w.scene, file: w.file });
  const perScreen = screenList.map((size, i) => {
    const mine = w.screens.find(p => p.screen === i);
    return row(`Screen ${i + 1}  (${size})`, mine ? "Always shows " + sceneName(mine) : "Follows the main choice",
      button("Keep current wallpaper here", () => {
        w.screens = [...w.screens.filter(p => p.screen !== i), { screen: i, start: 0, ...current_() }];
        save(); render();
      }),
      mine ? button("Clear", () => { w.screens = w.screens.filter(p => p.screen !== i); save(); render(); }) : null);
  });
  const time = el("input", { type: "time", value: "20:00" });
  const add = button("Add with current wallpaper", () => {
    const [h, m] = time.value.split(":").map(Number);
    if (Number.isNaN(h)) return toast("Pick a time first");
    w.schedule = [...w.schedule.filter(p => p.start !== h * 60 + m), { screen: 0, start: h * 60 + m, ...current_() }]
      .sort((a, b) => a.start - b.start);
    w.schedule_on = true;
    save(); render();
  }, "primary");
  return card("Screens and time of day",
    ...perScreen,
    toggle(w, "schedule_on", "Change with the time of day", "Pick a wallpaper in the switcher above, then add it at a time"),
    row("New time slot", null, time, add),
    ...w.schedule.map(p => row("From " + clock(p.start), sceneName(p),
      button("Remove", () => { w.schedule = w.schedule.filter(x => x !== p); save(); render(); }))),
    w.screens.length || (w.schedule_on && w.schedule.length)
      ? el("div", { className: "row warn", textContent: "A screen or time pick is active, so choosing in the switcher may not change what you see right now." }) : null);
}

// ---------- pages
const PAGES = {
  Wallpaper: () => {
    const w = cfg.wallpaper;
    const own = (kind, label) => button(label, async () => {
      const path = await invoke("pick_file", { kind });
      if (!path) return;
      Object.assign(w, { scene: kind, file: path, enabled: true });
      save(); render();
    }, w.scene === kind ? "primary" : "");
    switcher ??= createSwitcher();
    const swatches = el("div", { className: "tiles" }, ...PALETTES.map(p => {
      const b = button("", () => { w.colors = [...p]; save(); render(); }, "swatch");
      b.style.background = `linear-gradient(135deg, ${p[2]} 30%, ${p[0]}, ${p[1]})`;
      b.title = p.join(" ");
      return b;
    }));
    const colorInput = (i, label) => {
      const input = el("input", { type: "color", value: w.colors[i] });
      input.onchange = () => { w.colors[i] = input.value; save(); render(); };
      return row(label, null, input);
    };
    // on while either we or Wallpaper Engine is drawing
    const live = {
      get on() { return w.enabled || !!w.handed_off; },
      set on(v) { w.enabled = v; w.handed_off = false; },
    };
    return [
      header("Wallpaper", "Browse, preview and set. Everything below fine-tunes the one you chose."),
      switcher.element,
      card("Live wallpaper",
        toggle(live, "on", "Show live wallpaper",
          w.handed_off ? "Playing through Wallpaper Engine. Turning this off stops it" : "Unloaded completely while a game runs", true),
        row("Special kinds", w.file && ["web", "shader"].includes(w.scene) ? w.file : "Web page or Shadertoy-style shader from your PC",
          own("web", "Web page"), own("shader", "Shader"))),
      schedules(),
      card("Colors", swatches, colorInput(0, "Main"), colorInput(1, "Second"), colorInput(2, "Background")),
      card("Motion and reaction",
        slider(w, "speed", "Speed", 5, 150, "%"),
        slider(w, "intensity", "Intensity", 0, 100, "%"),
        slider(w, "dim", "Dim", 0, 80, "%"),
        toggle(w, "mouse", "Reacts to the mouse", "Glow follows the cursor, clicks on the desktop make a ripple"),
        toggle(w, "audio", "Reacts to sound", "Listens to what your PC plays. Nothing is recorded or sent")),
      card("Widgets", toggle(w, "panels", "Glass panels behind widgets"), ...widgetRows()),
      card("Performance",
        row("Preset", "Lower settings use less processor, graphics card and battery",
          ...Object.entries(PRESETS).map(([name, p]) => button(name, () => { Object.assign(w, p); save(); render(); },
            w.fps === p.fps && w.scale === p.scale ? "primary" : ""))),
        select(w, "fps", "Frame rate", { 15: "15 fps", 24: "24 fps", 30: "30 fps", 60: "60 fps" }),
        slider(w, "scale", "Render resolution", 30, 100, "%", "Lower uses much less of the graphics card"),
        toggle(w, "pause_covered", "Pause when a maximized window covers it"),
        toggle(w, "unload_hidden", "Free its memory while covered for a while", "Saves memory, but your Windows wallpaper shows for a moment when you come back"),
        toggle(w, "pause_battery", "Pause on battery")),
      card("Rotation",
        select(w, "playlist_minutes", "Change scene every", { 0: "Never", 1: "1 minute", 5: "5 minutes", 15: "15 minutes", 60: "Hour" },
          "Rotates your favourite built-in scenes, or all of them if you have none"),
        row("Next scene now", null, button("Next", () => invoke("run_action_quiet", { action: "wallpaper_next" })))),
    ];
  },

  "Start here": () => {
    const m = cfg.movement, g = cfg.gestures, k = modName();
    const gesture = (what, title, hint, scene, obj, key, go) => {
      const needs = obj === cfg.tiling || m.enabled;
      const on = !!obj[key] && needs;
      const box = el("input", { type: "checkbox", checked: !!obj[key], title: "Enable " + title });
      box.onchange = () => { obj[key] = box.checked; if (box.checked && obj !== cfg.tiling) m.enabled = true; save(); render(); };
      const tryIt = button(tried.has(what) ? "Worked ✓" : trying === what ? "Waiting for you…" : "Try it", () => {
        if (what === "tile") return invoke("run_action", { action: "tile_columns" });
        trying = what;
        tried.delete(what);
        render();
      }, trying === what && !tried.has(what) ? "primary" : "");
      tryIt.disabled = !on && what !== "tile";
      const c = el("section", { className: "card" }, scene,
        el("h3", {}, el("span", { textContent: title }), el("span", { className: "badge" + (on ? " on" : ""), textContent: on ? "Active" : "Off" })),
        el("p", { textContent: trying === what && !tried.has(what) ? "Now do it on any window." : hint }),
        el("div", { className: "foot" }, el("div", {}, tryIt, " ", button("Settings", () => go_(go), "link")), box));
      return c;
    };
    const extra = (title, hint, scene) => el("section", { className: "card" }, scene,
      el("h3", { textContent: title }), el("p", { textContent: hint }), button("Change in Gestures", () => go_("Gestures"), "link"));
    return [
      el("div", { className: "top" }, header("Start here", "Four things to learn. The rest can wait."),
        button("Customize looks →", () => go_("Looks"), "link")),
      el("div", { className: "gestures" },
        gesture("move", "Move", `Hold ${k} and drag from anywhere.`, demo("move", { key: k }), m, "drag", "Gestures"),
        gesture("resize", "Resize", `Hold ${k} and right-drag.`, demo("resize", { key: k }), m, "resize", "Gestures"),
        gesture("snap", "Snap", `Hold ${k} and drag to a screen edge.`, demo("edge", { key: k }), m, "edge_snap", "Gestures"),
        gesture("tile", "Auto tiling", "Windows arrange themselves.", demo("auto", { action: cfg.tiling.kind }), cfg.tiling, "auto", "Tiling")),
      m.enabled ? null : el("p", { className: "warn", textContent: "Mouse gestures are currently switched off." }),
      el("details", {}, el("summary", { textContent: "More gestures" }), el("div", { className: "gestures" },
        extra("Swipe", `Hold ${k}, then swipe with the ${g.swipe_button || "middle"} button.`, demo("swipe-left", { key: k, action: g.swipe_left })),
        extra("See through", `Hold ${k} and scroll.`, demo("wheel", { key: k, action: "opacity" })))),
    ];
  },

  Looks: () => [
    header("Looks", "Applied to every app window. Use App rules to treat one app differently."),
    card("Presets", el("div", { className: "tiles" }, ...Object.entries(THEMES).map(([name, t]) => {
      const b = button(name, () => { applyTheme(t); toast(name + " applied"); }, "theme");
      b.style.background = `linear-gradient(135deg, ${t.colors[2]} 35%, ${t.colors[0]}, ${t.colors[1]})`;
      return b;
    })), row("A preset styles your windows and sets the wallpaper colors", "Undo any time with Restore windows under Settings")),
    card("Master switch",
      toggle(cfg, "looks_enabled", "Style my windows", "Turning this off puts every window back"),
      toggle(cfg, "match_wallpaper", "Colors follow the wallpaper"),
      toggle(cfg, "rainbow", "Rainbow border on the focused window", "Does not animate in Eco mode"),
      toggle(cfg, "breathe", "Breathing border on the focused window"),
      slider(cfg, "rainbow_speed", "Animation speed", 1, 10, ""),
      toggle(cfg, "hide_icons", "Hide desktop icons", "They come back when Freeframe quits")),
    card("Opening and closing",
      select(cfg.animations, "open", "When a window opens", { "": "Windows default only", fade: "Fade in", rise: "Rise into place", drop: "Drop into place" },
        "Added on top of Windows' own effect. A quick flash is possible in some apps"),
      slider(cfg.animations, "duration_ms", "Length", 80, 600, " ms"),
      toggle(cfg.animations, "close", "Fade out on close", "Only for closing through a gesture, hotkey or corner; the X button keeps Windows' effect")),
    ...lookControls(cfg.look),
  ],

  Taskbar: () => {
    const t = cfg.taskbar;
    const winSwitch = (name, label, options, hint) => {
      const s = el("select", {}, ...Object.entries(options).map(([value, textContent]) => el("option", { value, textContent })));
      s.value = switches[name];
      s.onchange = () => invoke("set_taskbar_switch", { name, value: Number(s.value) })
        .then(() => (switches[name] = Number(s.value)))
        .catch(e => { s.value = switches[name]; toast("Windows did not allow that: " + e); });
      return row(label, hint, s);
    };
    const onOff = { 1: "Shown", 0: "Hidden" };
    const site = (name, text) => button(text, () => invoke("open_site", { name }));
    return [
      header("Taskbar and Start", "Change how the taskbar looks and behaves. Quitting Freeframe puts transparency and hiding back."),
      card("Taskbar",
        slider(t, "opacity", "Solidness", 20, 100, "%", "Fades the whole taskbar, icons included"),
        toggle(t, "auto_hide", "Hide until the mouse reaches the bottom"),
        toggle(t, "hidden", "Hide completely", "The Windows key still opens Start")),
      card("Windows' own options",
        el("div", { className: "row" }, el("small", { textContent: "These change the same settings as Windows Settings and stay after Freeframe quits." })),
        winSwitch("alignment", "Icon position", { 1: "Centred", 0: "Left" }),
        winSwitch("search", "Search on the taskbar", { 0: "Hidden", 1: "Icon", 2: "Box" }),
        winSwitch("task_view", "Task view button", onOff),
        winSwitch("start_layout", "Start menu layout", { 0: "Balanced", 1: "More pins", 2: "More recommendations" }, "Newer Windows builds may ignore this"),
        winSwitch("start_tips", "Tips and app suggestions in Start", { 1: "Shown", 0: "Off" }),
        winSwitch("start_recent", "Recently opened files", { 1: "Shown", 0: "Off" })),
    ];
  },

  "Top bar": () => {
    const b = cfg.top_bar;
    const where = { get mode() { return b.always ? "always" : "desktop"; }, set mode(v) { b.always = v === "always"; } };
    return [
      header("Top bar", "The pill in the middle of the top edge of your main screen, and status on the right."),
      card("Bar",
        toggle(b, "on", "Show the top bar", "It steps aside for fullscreen apps and games"),
        select(where, "mode", "Where it shows", { desktop: "Desktop only, windows cover it", always: "Always, above windows" }, "When always on, maximized windows stop below it"),
        slider(b, "height", "Height", 28, 52, " px"),
        slider(b, "opacity", "Solidness", 30, 100, "%"),
        toggle(b, "stats", "Processor and memory use")),
      card("Using it",
        row("The pill", "Hover for music controls and a timer. It also shows the volume when it changes"),
        row("Status", "Click the time for this month. Scroll to change the volume, click it to mute")),
    ];
  },

  "Desktop widgets": () => {
    const c = cfg.cards;
    const city = el("input", { placeholder: "City name", value: "" });
    const found = el("div", { className: "tiles" });
    const lookup = button("Search", async () => {
      if (!city.value.trim()) return;
      try {
        const places = await invoke("find_city", { name: city.value.trim() });
        found.replaceChildren(...places.map(p => button(p.name, () => {
          Object.assign(c.weather, { city: p.name, lat: p.lat, lon: p.lon, on: true });
          save(); render();
        })));
        if (!places.length) toast("No city found");
      } catch (e) { toast("Could not search: " + e); }
    });
    city.onkeydown = e => { if (e.key === "Enter") lookup.click(); };
    return [
      header("Desktop widgets", "Small clickable windows that sit on your desktop, behind your apps. Drag them by their title to move them."),
      card("Widgets",
        toggle(c.music, "on", "Music controls", "Previous, play and next for whatever is playing"),
        toggle(c.calendar, "on", "Calendar", "Click a day to add a note. Notes stay on this PC"),
        toggle(c.weather, "on", "Weather", c.weather.city || "Choose a city below")),
      card("Panels",
        ...[["control_panel", "Control panel", "Volume, music, timer, Wi-Fi, Bluetooth and power"],
          ["dashboard", "Dashboard", "Calendar, weather, processor, memory, disk and music"]].map(([action, name, hint]) =>
          row(name, hint + (keysOf(action) ? " · " + keysOf(action) : ""), button("Open", () => invoke("run_action_quiet", { action }))))),
      card("Weather",
        row("City", "Only the name you type, then its position, is sent to open-meteo.com", city, lookup),
        found,
        toggle(c.weather, "fahrenheit", "Use Fahrenheit")),
      el("p", { className: "lead", textContent: "Clock, system stats, to-do list and quotes are drawn on the live wallpaper; set those up on the Wallpaper page." }),
    ];
  },

  "App rules": () => {
    const picker = el("select", {}, ...apps.map(a => el("option", { value: a.exe, textContent: `${a.exe}  —  ${a.title.slice(0, 40)}` })));
    const add = button("Add rule", () => {
      if (!picker.value) return;
      if (!cfg.rules.some(r => r.exe === picker.value)) cfg.rules.push({ exe: picker.value, ignore: false, float: false, look: emptyLook() });
      ruleExe = picker.value; save(); render();
    }, "primary");
    const out = [header("App rules", "Give an app its own look, keep it out of tiling, or tell Freeframe never to touch it."),
      card("New rule", row("Open app", null, picker, add))];
    if (cfg.rules.length) {
      out.push(card("Your rules", ...cfg.rules.map(r => row(r.exe, r.ignore ? "Ignored completely" : "Custom rule",
        button(ruleExe === r.exe ? "Editing" : "Edit", () => { ruleExe = r.exe; render(); }),
        button("Remove", () => { cfg.rules = cfg.rules.filter(x => x !== r); save(); render(); })))));
    }
    const rule = cfg.rules.find(r => r.exe === ruleExe);
    if (rule) {
      out.push(card(rule.exe, toggle(rule, "ignore", "Never touch this app", null, true),
        toggle(rule, "float", "Leave out of auto tiling")));
      if (!rule.ignore) out.push(...lookControls(rule.look));
    }
    return out;
  },

  Gestures: () => {
    const m = cfg.movement, g = cfg.gestures, k = modName();
    const button_ = { middle: "Middle", side1: "Back", side2: "Forward" }[g.swipe_button] || "Middle";
    const clickOf = { middle: [m, "middle_click"], side1: [g, "side1"], side2: [g, "side2"] };
    const inline = (label, control) => el("label", { className: "inline" }, label, control);
    const check = (obj, key, label) => {
      const i = el("input", { type: "checkbox", checked: obj[key] });
      i.onchange = () => { obj[key] = i.checked; save(); };
      return inline(label, i);
    };
    const swipes = ["up", "down", "left", "right"].map(d => show(`Swipe ${d}`, actionName(g["swipe_" + d]),
      demo("swipe-" + d, { key: k, action: g["swipe_" + d], button: button_ }), actionPicker(g, "swipe_" + d)));
    const clicks = Object.entries({ middle: "Middle", side1: "Back side", side2: "Forward side" }).map(([id, name]) => {
      const [obj, key] = clickOf[id];
      return show(`${name} click`, actionName(obj[key]), demo("click", { key: k, action: obj[key], button: name }), actionPicker(obj, key));
    });
    return [
      header("Gestures", `Hold ${k} and use the mouse anywhere inside a window. Every demo shows what your current choice does.`),
      card("Basics",
        toggle(m, "enabled", "Mouse gestures"),
        select(m, "modifier", "Hold this key", { alt: "Alt", win: "Win", "ctrl+alt": "Ctrl+Alt" }, "Alt clashes with some 3D and design apps", true)),
      show("Move", "Left-drag anywhere in the window.", demo("move", { key: k }), check(m, "drag", "Enabled")),
      show("Resize", "Right-drag. The nearest corner follows the mouse.", demo("resize", { key: k }), check(m, "resize", "Enabled")),
      show("Scroll wheel", "Scroll over a window.", demo("wheel", { key: k, action: g.wheel }),
        select(g, "wheel", "Does", { "": "Nothing", opacity: "Transparency", volume: "Volume", desktops: "Switch virtual desktop",
          monitor: "Move to next monitor", focus: "Focus left / right" }, null, true)),
      show("Double click", actionName(g.double_click), demo("double", { key: k, action: g.double_click }), actionPicker(g, "double_click")),
      show("Shake", "Wiggle a window while moving it.", demo("shake", { key: k, action: g.shake }), actionPicker(g, "shake")),
      header("Swipes", "Hold the key, press the swipe button and flick in a direction. It acts as soon as you have moved far enough."),
      card("Swipe settings",
        select(g, "swipe_button", "Swipe button", { "": "Swipes off", middle: "Middle", side1: "Back side button", side2: "Forward side button" }, null, true),
        slider(g, "swipe_distance", "Distance needed", 20, 250, " px"),
        toggle(g, "instant", "Instant gestures", "Windows jump into place with no animation")),
      ...swipes,
      header("Clicks", "A press without a swipe."),
      ...clicks,
      header("Snapping and motion", "How windows behave when you let go."),
      show("Edge snapping", "Sides give halves, near corners quarters, the top fills the screen.", demo("edge", { key: k }), check(m, "edge_snap", "Enabled")),
      show("Magnetic edges", "Windows stick to each other and to the screen.", demo("magnet"), check(m, "magnet", "Enabled")),
      show("Throw", "Flick and the window keeps sliding.", demo("throw", { key: k }), check(m, "throw_windows", "Enabled")),
      card("Fine tuning",
        slider(m, "magnet_distance", "Magnet strength", 4, 50, " px"),
        slider(m, "gap", "Gap between windows", 0, 40, " px"),
        slider(m, "friction", "Throw friction", 0, 100, ""),
        toggle(m, "animate", "Glide into place", "Off in Eco mode"),
        slider(m, "animation_ms", "Glide duration", 60, 500, " ms")),
    ];
  },

  Tiling: () => {
    const name = el("input", { placeholder: "Layout name", maxLength: 40 });
    const store = button("Save current windows", async () => {
      const n = name.value.trim();
      if (!n) return toast("Give the layout a name first");
      await invoke("save_layout", { name: n });
      toast("Layout saved");
    }, "primary");
    const kinds = { scroll: "Scrolling columns", dwindle: "Dwindle", main: "Main + stack", columns: "Columns", rows: "Rows", grid: "Grid" };
    const t = cfg.tiling;
    return [
      header("Tiling", "Let windows arrange themselves, tile once, or save a layout and bring it back."),
      show("Auto tiling", "Every window gets a place. Drag one onto another to swap them.", demo("auto", { action: t.kind }),
        toggle(t, "auto", "Enabled"), select(t, "kind", "Arrangement", kinds, null, true)),
      t.kind !== "scroll" ? null : card("Scrolling columns",
        select(t, "column_width", "New column width", { 33: "One third", 50: "Half", 67: "Two thirds", 100: "Full width" },
          "Columns never get narrower as you open more windows; the row scrolls instead. Resize one to set its own width"),
        toggle(t, "peek", "Show the neighbours' edges", "A thin strip of the column on each side stays in view. Click it to go there"),
        row("Move along the row", "With the mouse, over any window", el("kbd", { textContent: `${cfg.movement.modifier} + shift + wheel` })),
        ...[["focus_left", "Focus the column to the left"], ["focus_right", "Focus the column to the right"], ["swap_left", "Move column left"],
          ["swap_right", "Move column right"], ["column_width", "Change column width"]].map(([action, label]) =>
          row(label, null, el("kbd", { textContent: keysOf(action) || "no shortcut" })))),
      el("div", { className: "howtos" }, ...Object.entries(kinds).filter(([id]) => id !== "scroll").map(([id, label]) =>
        el("section", { className: "card howto" }, demo("tile-" + id), el("h3", { textContent: label }),
          button("Tile now", () => invoke("run_action", { action: "tile_" + id }))))),
      card("Saved layouts",
        row("New", "Restores apps that are already open", name, store),
        ...cfg.layouts.map(l => row(l.name, `${l.windows.length} windows`,
          button("Apply", () => invoke("run_action", { action: "layout:" + l.name })),
          button("Delete", () => { cfg.layouts = cfg.layouts.filter(x => x !== l); save(); render(); })))),
    ];
  },

  "Pop-out and sound": () => {
    const s = cfg.sounds;
    const tried = kind => button("Try", () => invoke("try_sound", { sounds: s, kind }));
    const one = (kind, label) => {
      const own = s.files[kind];
      const box = el("input", { type: "checkbox", checked: s[kind] });
      box.onchange = () => { s[kind] = box.checked; save(); };
      return row(label, own ? "Your file: " + own.split("\\").pop() : null,
        tried(kind),
        button(own ? "Use the pack's" : "Own file", async () => {
          if (own) delete s.files[kind];
          else {
            const path = await invoke("pick_file", { kind: "sound" });
            if (!path) return;
            s.files[kind] = path;
          }
          save(); render();
        }), box);
    };
    const key = keysOf("pip");
    return [
      header("Pop-out and sound", "Keep any window in view while you work, and hear what you do."),
      card("Picture in picture",
        el("div", { className: "row" }, el("div", { className: "label" }, "Start it",
          el("small", { textContent: (key ? "Press " + key + " in a window" : "Set a key on the Hotkeys page") + ", or give it to a swipe or side button on the Gestures page. Do it again to close." }))),
        el("div", { className: "row" }, el("div", { className: "label" }, "In the small window",
          el("small", { textContent: "Drag to move. Wheel to resize. Ctrl+wheel to fade. Shift+drag to keep only part of it, double-click to undo. Click to go to the window, right-click to close." }))),
        el("div", { className: "row" }, el("div", { className: "label" }, "Protected video (Netflix and similar)",
          el("small", { textContent: "A live copy shows it black. Use the browser's own pop-out: in Chrome or Edge, right-click the video twice and pick Picture in picture. In Firefox, the Video pop-out action does it for you." }))),
        el("div", { className: "row" }, el("div", { className: "label" }, "Minimized windows",
          el("small", { textContent: "Windows stops drawing them, so the copy freezes until the window is back." })))),
      card("Sounds",
        toggle(s, "on", "Sounds", "Silent in games and whenever something fills the screen"),
        select(s, "pack", "Pack", { paper: "Paper", glass: "Glass", wood: "Wood" }),
        slider(s, "volume", "Volume", 0, 100, "%"),
        one("snap", "Snapping and tiling"), one("maximize", "Maximize and restore"), one("minimize", "Minimize"),
        one("close", "Close"), one("swipe", "Desktops and task view"),
        el("div", { className: "row" }, el("div", { className: "label" },
          el("small", { textContent: "These play for what you do through Freeframe: gestures, hotkeys, corners and drag snapping. A window's own buttons stay silent." })))),
    ];
  },

  Hotkeys: () => {
    // a combination belongs to one action: taking it leaves the other one empty
    const set = (action, keys) => {
      for (const h of cfg.hotkeys) if (keys && h.action !== action && h.keys === keys) h.keys = "";
      const mine = cfg.hotkeys.find(h => h.action === action);
      if (mine) mine.keys = keys; else cfg.hotkeys.push({ action, keys });
      save(); render();
    };
    const rows = group => Object.entries(group).map(([action, label]) => {
      const keys = keysOf(action), fallback = defaultKeys[action] || "";
      const input = el("input", { value: keys, placeholder: "Click, then press keys", readOnly: true, className: "keys" });
      input.onkeydown = e => {
        if (e.key === "Tab") return;
        e.preventDefault();
        if (e.key === "Backspace" || e.key === "Delete") return set(action, "");
        const k = e.code.startsWith("Key") ? e.code.slice(3) : e.code.startsWith("Digit") ? e.code.slice(5)
          : e.code.startsWith("Arrow") ? e.code.slice(5) : /^(F\d+|Space|Enter|PageUp|PageDown|Home|End)$/.test(e.code) ? e.code : null;
        const mods = [e.ctrlKey && "ctrl", e.altKey && "alt", e.shiftKey && "shift", e.metaKey && "win"].filter(Boolean);
        if (k && mods.length) set(action, [...mods, k.toLowerCase()].join("+"));
      };
      const reset = button("Reset", () => set(action, fallback));
      reset.disabled = keys === fallback;
      reset.title = fallback ? "Back to " + fallback : "Back to no shortcut";
      return row(label, keys && status.hotkey_errors.includes(keys) ? "Taken by Windows or another app" : null, input, reset);
    });
    return [header("Hotkeys", "Click a box and press a combination with Ctrl, Alt, Shift or Win. Backspace clears it."),
      card("All shortcuts", row("Put every shortcut back to its default", null, button("Reset all", e => {
        if (e.target.textContent === "Reset all") return (e.target.textContent = "Click again to reset all");
        cfg.hotkeys = Object.entries(defaultKeys).map(([action, keys]) => ({ action, keys }));
        save(); render();
      }))),
      ...Object.entries({ ...GROUPS, ...(cfg.layouts.length ? { Layouts: layoutActions() } : {}) }).map(([name, g]) => card(name, ...rows(g)))];
  },

  "Screen corners": () => {
    const c = cfg.corners;
    const names = { top_left: "Top left", top_right: "Top right", bottom_left: "Bottom left", bottom_right: "Bottom right" };
    return [
      header("Screen corners", "Rest the mouse in a corner to run an action."),
      card("Corners", toggle(c, "enabled", "Use screen corners"), slider(c, "delay_ms", "Wait before firing", 0, 1500, " ms")),
      ...Object.entries(names).map(([key, label], i) =>
        show(label, actionName(c[key]), demo("corner-" + i, { action: c[key], key: "" }), actionPicker(c, key, ["close"]))),
    ];
  },

  Settings: () => {
    const games = el("input", { value: cfg.guard.games.join(", "), placeholder: "mygame.exe, other.exe", size: 34 });
    games.onchange = () => { cfg.guard.games = games.value.split(",").map(s => s.trim()).filter(Boolean); save(); };
    const boot = el("input", { type: "checkbox", checked: autostart });
    boot.onchange = () => invoke("set_autostart", { on: boot.checked })
      .then(() => (autostart = boot.checked))
      .catch(e => { boot.checked = autostart; toast("Could not change startup: " + e); });
    return [
      header("Settings", "When a known game is running, Freeframe removes its mouse hook and hotkeys, stops changing windows and unloads the wallpaper."),
      card("Game protection",
        toggle(cfg.guard, "fullscreen", "Also pause for any fullscreen app"),
        row("Extra games", "Program names, separated by commas", games),
        el("div", { className: "row warn", textContent: "This lowers anti-cheat risk but cannot guarantee it. If a game objects, quit Freeframe from the tray before playing." })),
      card("Appearance",
        select(cfg, "app_style", "Style", { lavender: "Lavender", paper: "Warm paper", glass: "Liquid glass" }, "Also used by the top bar and widgets. Plain while on battery", true),
        select(cfg, "app_theme", "Light or dark", { auto: "Follow Windows", light: "Light", dark: "Dark" }, null, true),
        toggle(cfg, "match_wallpaper", "Colors follow the wallpaper", "Accent in Freeframe, the bar and widgets, and window borders", true),
        toggle(cfg, "windows_accent", "Windows accent color follows the wallpaper",
          "Start, taskbar, title bars and buttons across Windows. Your own color comes back when this is off or Freeframe quits"),
        cfg.app_style === "glass" ? slider(cfg, "glass_solid", "How solid other apps are", 70, 100, "%",
          "With glass, the taskbar is blurred and other apps let a little through. 100% leaves apps alone. Needs \"Style my windows\"") : null,
        row("Share this look", "One file with colors and style only. No programs, scripts or file paths",
          button("Save as theme", () => invoke("export_theme").then(ok => ok && toast("Theme saved")).catch(e => toast(e))),
          button("Load a theme", () => invoke("import_theme").then(ok => ok && toast("Theme applied")).catch(e => toast(e))))),
      cfg.app_style !== "glass" ? null : card("Deeper glass",
        toggle(cfg, "deep_glass", "Glass inside Windows", "Start menu, quick settings, the Settings app and Calculator", true),
        cfg.deep_glass ? slider(cfg, "deep_tint", "Tint", 0, 90, "%") : null,
        deepProblem ? el("div", { className: "row warn", textContent: deepProblem }) : null,
        el("div", { className: "row" }, el("div", { className: "label" }, el("small", {
          textContent: "Loads a small Freeframe module into those four programs only. Never games or browsers. Switching it off restarts Start and quick settings; Settings and Calculator return to normal when reopened." })))),
      card("Updates",
        row("Version " + info[0], info[1] ? "Releases come from github.com/" + info[1] : "No update source is set up in this build",
          button("Check now", () => checkUpdate(true)), button("Releases page", () => invoke("open_release"))),
        toggle(cfg, "check_updates", "Check when Freeframe opens", "Asks GitHub for the newest version number. It installs only when you press the button")),
      card("Performance",
        select(cfg, "performance", "Resource use", { eco: "Eco: fewest wake-ups, no animation", balanced: "Balanced", smooth: "Smooth: fastest updates" })),
      card("App",
        row("Walkthrough", "The first-run tour, where you can try each gesture", button("Show it again", () => welcome(0))),
        toggle(cfg, "switcher", "Window switcher on Alt+Tab", "Large live previews. Off gives you the Windows one back"),
        row("Start with Windows", "Starts hidden in the tray", boot),
        row("Backup", "Imported files cannot add programs to launch",
          button("Export", () => invoke("export_settings").then(ok => ok && toast("Settings exported")).catch(e => toast(e))),
          button("Import", () => invoke("import_settings").then(ok => ok && toast("Settings imported")).catch(e => toast(e)))),
        row("Undo everything", "Removes all window styling and switches Looks off",
          button("Restore windows", async () => { await invoke("restore_all"); toast("Windows restored"); })),
        row("Reset settings", "Saved layouts are kept",
          button("Reset", async e => {
            if (e.target.textContent === "Reset") return (e.target.textContent = "Click again to reset");
            cfg = { ...(await invoke("default_config")), layouts: cfg.layouts }; save(); render(); toast("Settings reset");
          }))),
    ];
  },
};

const keysOf = action => cfg.hotkeys.find(h => h.action === action)?.keys || "";
const NAV = { Overview: ["Start here"], Workspace: ["Wallpaper", "Looks", "Desktop widgets"],
  Windowing: ["Tiling", "Gestures", "App rules", "Pop-out and sound"], System: ["Taskbar", "Top bar", "Hotkeys", "Screen corners", "Settings"] };
function go_(name) {
  current = name;
  document.getElementById("page").scrollTop = 0;
  return render();
}

const emptyLook = () => ({ opacity: null, inactive_opacity: null, border: "", inactive_border: "", caption: "",
  caption_text: "", corners: "", backdrop: "", dark_title: false, topmost: false });

async function render() {
  const page = document.getElementById("page");
  const scroll = page.scrollTop;
  if (current === "App rules") apps = await invoke("open_apps");
  if (current === "Wallpaper") screenList = await invoke("screens");
  if (current === "Taskbar") switches = await invoke("taskbar_switches");
  if (current === "Settings") deepProblem = await invoke("deep_problem");
  // from the settings in hand: asking the program now would get the old ones
  const glassy = cfg.app_style === "glass" && !(await invoke("on_battery"));
  applyAppearance({ theme: cfg.app_theme, style: glassy ? "glass" : cfg.app_style === "paper" ? "paper" : "lavender", colors: cfg.wallpaper.colors, match: cfg.match_wallpaper });
  invoke("window_glass", { on: glassy, dark: document.documentElement.dataset.theme === "dark" });
  page.replaceChildren(...PAGES[current]().filter(Boolean));
  if (current === "Wallpaper") switcher.element.querySelector(".sw-preview video")?.play().catch(() => {});
  page.scrollTop = scroll;
  document.getElementById("nav").replaceChildren(...Object.entries(NAV).flatMap(([group, names]) => [
    el("h4", { textContent: group }), ...names.map(name => button(name, () => go_(name), name === current ? "on" : ""))]));
  drawWelcome();
}

// ---------- search: pages, settings and actions
const palette = document.getElementById("palette");
const search = document.getElementById("search");
let matches = [], picked = 0, index = [];

/** Every page and the names of the settings on it. */
function searchIndex() {
  const out = [];
  for (const name of Object.keys(PAGES)) {
    out.push({ label: name, hint: "Page", run: () => jump(name) });
    let nodes = [];
    try { nodes = PAGES[name]().filter(Boolean); } catch (e) { console.warn(name, e); }
    const seen = new Set();
    for (const node of nodes) {
      if (node === switcher?.element) continue;
      for (const e of node.querySelectorAll(".row .label, h2, h3")) {
        const label = (e.matches(".label") ? e.firstChild?.textContent : e.firstElementChild?.textContent || e.textContent) || "";
        if (label && !seen.has(label)) { seen.add(label); out.push({ label, hint: name, run: () => jump(name, label) }); }
      }
    }
  }
  return out;
}
async function jump(name, label) {
  palette.hidden = true;
  await go_(name);
  if (!label) return;
  const found = [...document.querySelectorAll("#page .row .label, #page h2, #page h3")]
    .find(e => (e.matches(".label") ? e.firstChild?.textContent : e.firstElementChild?.textContent || e.textContent) === label);
  const target = found?.closest(".row, .card");
  if (!target) return;
  const fold = target.closest("details");
  if (fold) fold.open = true;
  target.scrollIntoView({ block: "center" });
  target.classList.add("found");
  setTimeout(() => target.classList.remove("found"), 1700);
}
function drawResults() {
  const q = search.value.trim().toLowerCase();
  const actions = Object.entries(allActions()).filter(([a]) => a !== "palette")
    .map(([a, label]) => ({ label, hint: keysOf(a) || "Action", run: () => { palette.hidden = true; invoke("run_action", { action: a }); } }));
  matches = (q ? [...index, ...actions] : actions).filter(m => m.label.toLowerCase().includes(q))
    .sort((a, b) => Number(!a.label.toLowerCase().startsWith(q)) - Number(!b.label.toLowerCase().startsWith(q)));
  picked = Math.min(picked, Math.max(matches.length - 1, 0));
  document.getElementById("results").replaceChildren(...matches.map((m, i) =>
    el("li", { className: i === picked ? "on" : "", onclick: m.run }, el("span", { textContent: m.label }), el("small", { textContent: m.hint }))));
  document.querySelector("#results li.on")?.scrollIntoView({ block: "nearest" });
}
function openPalette() { index = searchIndex(); palette.hidden = false; search.value = ""; picked = 0; drawResults(); search.focus(); }
search.oninput = () => { picked = 0; drawResults(); };
search.onkeydown = e => {
  if (e.key === "ArrowDown") picked = Math.min(picked + 1, matches.length - 1);
  else if (e.key === "ArrowUp") picked = Math.max(picked - 1, 0);
  else if (e.key === "Enter" && matches[picked]) return matches[picked].run();
  else if (e.key === "Escape") return (palette.hidden = true);
  else return;
  e.preventDefault();
  drawResults();
};
palette.onclick = e => { if (e.target === palette) palette.hidden = true; };
document.getElementById("find").onclick = openPalette;
addEventListener("keydown", e => {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") { e.preventDefault(); openPalette(); }
});

// ---------- first-run walkthrough
const tried = new Set();
let welcomeStep = null;
function welcome(step) {
  welcomeStep = step;
  drawWelcome();
}
function closeWelcome() {
  welcomeStep = null;
  cfg.welcomed = true;
  save(); render();
  document.getElementById("welcome").hidden = true;
}
function drawWelcome() {
  if (welcomeStep === null) return;
  const k = modName(), g = cfg.gestures;
  const choose = (key, value, text) => button(text, () => { cfg[key] = value; save(); render(); }, cfg[key] === value ? "primary" : "");
  const tryIt = (what, title, hint, scene) => [title, hint,
    el("div", {}, el("div", { className: "stage" }, scene),
      el("p", { className: tried.has(what) ? "done" : "waiting", textContent: tried.has(what) ? "Got it, that worked." : "Try it on any window now…" }))];
  const steps = [
    ["Welcome to Freeframe", "Pick how it should look. You can change this any time.",
      el("div", {},
        el("div", { className: "choices" }, choose("app_style", "lavender", "Lavender"), choose("app_style", "paper", "Warm paper"), choose("app_style", "glass", "Liquid glass")),
        el("div", { className: "choices" }, choose("app_theme", "auto", "Follow Windows"), choose("app_theme", "light", "Light"), choose("app_theme", "dark", "Dark")))],
    tryIt("move", "Move", `Hold ${k} and drag a window from anywhere inside it.`, demo("move", { key: k })),
    tryIt("resize", "Resize", `Hold ${k} and drag with the right button.`, demo("resize", { key: k })),
    tryIt("swipe", "Swipe", `Hold ${k} and swipe with the ${g.swipe_button || "middle"} button.`, demo("swipe-left", { key: k, action: g.swipe_left })),
    tryIt("wheel", "Scroll", `Hold ${k} and turn the wheel.`, demo("wheel", { key: k, action: "opacity" })),
    ["Extras", "All off until you want them.",
      el("div", {},
        toggle(cfg, "switcher", "Window switcher on Alt+Tab", "Large live previews"),
        toggle(cfg.top_bar, "on", "Top bar", "Music, timer and status at the top of the desktop"),
        toggle(cfg.sounds, "on", "Sounds", "Soft sounds for snapping and closing"))],
  ];
  const [title, hint, body] = steps[welcomeStep];
  const last = welcomeStep === steps.length - 1;
  const box = document.getElementById("welcome");
  box.hidden = false;
  box.replaceChildren(el("section", { className: "card" },
    el("small", { textContent: `Step ${welcomeStep + 1} of ${steps.length}` }), el("h2", { textContent: title }), el("p", { textContent: hint }), body,
    el("div", { className: "steps" },
      button("Skip the tour", closeWelcome),
      welcomeStep ? button("Back", () => welcome(welcomeStep - 1)) : null,
      button(last ? "Done" : "Next", () => last ? closeWelcome() : welcome(welcomeStep + 1), "primary"))));
}

// ---------- updates
async function checkUpdate(asked) {
  try {
    const found = await invoke("check_update");
    if (found) {
      const label = "Install version " + found.version;
      const b = button(label, async () => {
        b.disabled = true;
        b.textContent = "Downloading…";
        try { await invoke("install_update"); b.textContent = "Installing…"; }
        catch (e) { b.disabled = false; b.textContent = label; toast("Update failed: " + e); }
      }, "primary update");
      document.querySelector(".status .update")?.remove();
      document.querySelector(".status").append(b);
    } else if (asked) toast("You have the newest version");
  } catch (e) { if (asked) toast(String(e)); }
}

// ---------- status
async function poll() {
  if (document.hidden) return;
  const next = await invoke("status");
  const errorsChanged = String(next.hotkey_errors) !== String(status.hotkey_errors);
  status = next;
  document.getElementById("statusText").textContent = status.paused ? "Paused: " + status.reason : "Running";
  document.querySelector(".status").className = "status" + (status.paused ? " paused" : "");
  document.getElementById("pause").textContent = status.paused ? "Resume" : "Pause";
  if (errorsChanged && current === "Hotkeys") render();
}
document.getElementById("pause").onclick = () => invoke("set_paused", { paused: !status.paused }).then(() => setTimeout(poll, 200));

(async () => {
  cfg = await invoke("get_config");
  autostart = await invoke("get_autostart");
  info = await invoke("app_info");
  defaultKeys = Object.fromEntries((await invoke("default_config")).hotkeys.map(h => [h.action, h.keys]));
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => render());
  await listen("palette", openPalette);
  await listen("did", e => {
    if (tried.has(e.payload)) return;
    if (welcomeStep !== null) { tried.add(e.payload); return drawWelcome(); }
    // a drag to the edge reports "move" and then "snap"
    if (trying === e.payload) { tried.add(e.payload); if (current === "Start here") render(); }
  });
  await listen("config", e => { cfg = e.payload; switcher?.refresh(); render(); });
  await render();
  if (!cfg.welcomed) welcome(0);
  await poll();
  if (await invoke("take_palette")) openPalette();
  if (cfg.check_updates && info[1]) checkUpdate(false);
  setInterval(poll, 1000);
})();
