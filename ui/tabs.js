"use strict";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
let sticky = false;

function mark(index) {
  [...document.querySelectorAll(".tile")].forEach((t, i) => t.classList.toggle("on", i === index));
}

function draw(view) {
  sticky = view.sticky;
  if (view.theme) applyAppearance(view.theme);
  document.querySelectorAll(".tile").forEach(t => t.remove());
  view.items.forEach((item, i) => {
    const tile = document.createElement("div");
    tile.className = "tile";
    Object.assign(tile.style, { left: item.x + "px", top: item.y + "px", width: item.w + "px", height: item.h + "px" });
    const name = document.createElement("span");
    name.textContent = item.title;
    tile.append(name);
    tile.onmousedown = () => invoke("switcher_pick", { index: i });
    document.body.append(tile);
  });
  mark(view.index);
}

listen("switcher", e => draw(e.payload));
listen("switcher-index", e => mark(e.payload));
// opened before this page had loaded
invoke("switcher_view").then(v => v.items.length && draw(v));
onkeydown = e => { e.preventDefault(); invoke("switcher_key", { key: e.key }); };
// opened to stay: clicking elsewhere closes it
onblur = () => { if (sticky) invoke("switcher_key", { key: "Escape" }); };
