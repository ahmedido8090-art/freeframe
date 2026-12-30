// Shared by the control panel and the dashboard.
"use strict";
const { invoke } = window.__TAURI__.core;
const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids.filter((k) => k != null && k !== false)); return e; };
const press = (text, onclick, className = "") => make("button", { textContent: text, onclick, className });
const action = (name) => invoke("run_action_quiet", { action: name });
const box = (title, ...kids) => make("section", {}, title ? make("h2", { textContent: title }) : null, ...kids);
addEventListener("keydown", (e) => { if (e.key === "Escape") invoke("close_overlay"); });
invoke("theme").then(applyAppearance);

/** Title, artist and transport buttons; returns what redraws it. */
function player(into) {
  const song = make("div", { className: "song" }), by = make("div", { className: "dim" }), buttons = make("div", { className: "controls" });
  into.append(song, by, buttons);
  let shown = null;
  return (p) => {
    song.textContent = p?.title || "Nothing playing";
    by.textContent = p?.artist || "";
    if (shown === !!p?.playing) return;
    shown = !!p?.playing;
    buttons.replaceChildren(control("previous", "Previous", () => action("media_prev")),
      control(shown ? "pause" : "play", shown ? "Pause" : "Play", () => action("media_play"), "main"),
      control("next", "Next", () => action("media_next")));
  };
}

/** A named bar showing a percentage. */
function meter(name) {
  const fill = make("b"), value = make("span", { className: "dim" });
  const element = make("div", { className: "meter" }, make("div", {}, make("span", { textContent: name }), value), make("i", {}, fill));
  return { element, set(percent, text = percent + "%") { fill.style.width = percent + "%"; value.textContent = text; } };
}

/** Calls `update` with fresh data now and every second and a half. */
async function every(update) {
  try { update(await invoke("panel_state")); } catch (e) { console.error(e); }
  setTimeout(() => every(update), 1500);
}
