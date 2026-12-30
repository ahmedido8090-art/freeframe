// One island of the top bar; which one comes from the address.
"use strict";
const { invoke } = window.__TAURI__.core;
const part = location.hash.slice(1);
const island = document.getElementById("island");
const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids.filter((k) => k != null && k !== false)); return e; };
const press = (text, onclick, title) => make("button", { textContent: text, onclick, title });
const action = (name) => invoke("run_action_quiet", { action: name });
let state = {}, open = false, size = "";

// the window follows the size of what is drawn in it
new ResizeObserver(() => {
  const r = island.getBoundingClientRect();
  const next = `${Math.ceil(r.width)}x${Math.ceil(r.height)}`;
  if (next !== size) { size = next; invoke("bar_size", { width: Math.ceil(r.width), height: Math.ceil(r.height) }); }
}).observe(island);

// only what actually changed is redrawn, so buttons stay put under the pointer
function show(line, drawer) {
  const parts = [make("div", { className: "line" }, ...line), drawer ? make("div", { className: "drawer" }, ...drawer.filter(Boolean)) : null];
  island.classList.toggle("open", !!drawer);
  parts.forEach((next, i) => {
    const old = island.children[i];
    if (!next) old?.remove();
    else if (!old) island.append(next);
    else if (old.outerHTML !== next.outerHTML) old.replaceWith(next);
  });
}

// ---------- middle: the pill
let song = null, songAt = 0;
/** The line being sung and the ones around it, or nothing to show. */
function sung() {
  if (!state.lyrics || !song?.lines.length) return null;
  const at = song.position + (song.playing ? Date.now() - songAt : 0);
  const next = song.lines.findIndex((l) => l[0] > at);
  const i = (next < 0 ? song.lines.length : next) - 1;
  return [-1, 0, 1].map((d) => song.lines[i + d]?.[1] || (d ? "" : "♪"));
}
async function follow() {
  if (state.lyrics) {
    try { song = await invoke("lyrics"); songAt = Date.now(); } catch { song = null; }
  } else song = null;
  setTimeout(follow, state.height ? 2000 : 200);
}
let lastVolume = null, volumeUntil = 0;
const timerEnd = () => Number(localStorage.getItem("timer") || 0);
function setTimer(minutes) {
  localStorage.setItem("timer", minutes ? Date.now() + minutes * 60000 : 0);
  mid();
}
function mid() {
  const level = state.volume ? (state.volume[1] ? 0 : state.volume[0]) : null;
  if (lastVolume !== null && level !== null && level !== lastVolume) volumeUntil = Date.now() + 1800;
  if (level !== null) lastVolume = level;
  const left_ = timerEnd() - Date.now();
  const clock = (ms) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;
  const meter = () => make("div", { className: "meter" }, make("div", { style: `width:${level}%` }));
  const p = state.playing;
  const words = sung();
  const title = p?.title ? p.title + (p.artist ? " · " + p.artist : "") : "Nothing playing";
  island.classList.toggle("lyrics", !!state.lyrics);
  let line;
  if (Date.now() < volumeUntil) line = [make("span", { textContent: "Volume" }), meter(), make("span", { className: "dim", textContent: level + "%" })];
  else if (timerEnd() && left_ <= 0) line = [make("span", { className: "song", textContent: "Time is up" }), press("OK", () => setTimer(0))];
  else line = [
    words ? make("span", { className: "song lyric", textContent: words[1], title })
      : make("span", { className: "song" + (p?.title ? "" : " dim"), textContent: title }),
    left_ > 0 && make("span", { className: "clock", textContent: clock(left_) }),
  ];
  show(line, open && [
    words && make("div", { className: "words" }, make("small", { textContent: title }),
      make("p", { textContent: words[0] }), make("p", { className: "now", textContent: words[1] }), make("p", { textContent: words[2] })),
    state.lyrics && !words && p?.title && song && make("small", { className: "dim", textContent: "No timed lyrics for this song" }),
    make("div", { className: "row transport" },
      control("previous", "Previous", () => action("media_prev")),
      control(p?.playing ? "pause" : "play", p?.playing ? "Pause" : "Play", () => action("media_play"), "main"),
      control("next", "Next", () => action("media_next"))),
    make("div", { className: "row" }, make("span", { className: "dim", textContent: "Timer" }),
      ...(left_ > 0 ? [press("Cancel", () => setTimer(0))] : [5, 10, 25].map((m) => press(m + " min", () => setTimer(m))))),
  ]);
}

// ---------- right: status and the clock
let notes = [];
function month() {
  const now = new Date();
  const lead = (new Date(now.getFullYear(), now.getMonth(), 1).getDay() + 6) % 7;
  const count = new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate();
  const cells = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map((d) => make("small", { textContent: d }));
  for (let i = 0; i < lead; i++) cells.push(make("span"));
  for (let n = 1; n <= count; n++) {
    const key = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(n).padStart(2, "0")}`;
    const note = notes.find((e) => e.date === key);
    cells.push(make("span", { textContent: n, title: note?.text || "", className: [n === now.getDate() && "today", note && "has"].filter(Boolean).join(" ") }));
  }
  return [make("div", { textContent: now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" }) }), make("div", { className: "grid" }, ...cells)];
}
function right() {
  const v = state.volume, b = state.battery;
  const volume = make("span", { textContent: v ? (v[1] ? "Muted" : "Vol " + v[0] + "%") : "", title: "Scroll to change, click to mute" });
  volume.onclick = (e) => { e.stopPropagation(); action("mute"); };
  show([
    state.stats && make("span", { className: "dim", textContent: `CPU ${state.cpu}%` }),
    state.stats && make("span", { className: "dim", textContent: `RAM ${state.ram}%` }),
    volume,
    b && make("span", { textContent: `${b[1] ? "⚡" : ""}${b[0]}%`, title: "Battery" }),
    press(new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }), async () => {
      open = !open;
      if (open) notes = (await invoke("get_cards")).calendar.events;
      right();
    }, "Calendar"),
  ], open && month());
}
if (part === "right") addEventListener("wheel", (e) => action(e.deltaY > 0 ? "volume_down" : "volume_up"));

// ---------- shared
const draw = { mid, right }[part];
document.body.className = part;
if (part === "mid") {
  island.addEventListener("mouseenter", () => { open = true; mid(); });
  island.addEventListener("mouseleave", () => { open = false; mid(); });
}
if (part === "right") island.addEventListener("mouseleave", () => { if (open) { open = false; right(); } });

async function update() {
  try {
    state = await invoke("bar_state", { part });
    applyAppearance(state);
    const root = document.documentElement;
    root.style.setProperty("--solid", state.opacity / 100);
    root.style.setProperty("--h", state.height + "px");
    draw();
  } catch (e) { console.error(e); }
  setTimeout(update, part === "right" ? 1500 : 800);
}
update();
if (part === "mid") {
  follow();
  setInterval(() => state.lyrics && mid(), 250);
}
