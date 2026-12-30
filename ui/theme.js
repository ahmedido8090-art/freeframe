// Light or dark, paper or glass, and the accent taken from the wallpaper.
// Shared by the settings window, the bar, the widgets and the wallpaper.
"use strict";

/** Keeps the hue but makes sure it reads on a light or a dark surface. */
function readable(hex, dark) {
  const n = parseInt(hex.slice(1), 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => v / 255);
  const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
  let h = 0;
  if (d) h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  const l = (max + min) / 2;
  const s = d ? d / (1 - Math.abs(2 * l - 1)) : 0;
  const light = dark ? Math.min(Math.max(l, 0.62), 0.78) : Math.min(Math.max(l, 0.28), 0.42);
  return `hsl(${Math.round(h * 60)} ${Math.round(Math.min(s, 0.85) * 100)}% ${Math.round(light * 100)}%)`;
}

/** `t` = { theme: "auto"|"light"|"dark", style: "lavender"|"paper"|"glass", colors: [..], match: bool } */
function applyAppearance(t) {
  const dark = t.theme === "dark" || (t.theme === "auto" && matchMedia("(prefers-color-scheme: dark)").matches);
  const root = document.documentElement;
  root.dataset.theme = dark ? "dark" : "light";
  root.dataset.style = t.style || "lavender";
  if (t.match && t.colors?.[0]) {
    root.style.setProperty("--accent", readable(t.colors[0], dark));
    root.style.setProperty("--accent-ink", dark ? "#17130f" : "#fff");
    root.style.setProperty("--soft", readable(t.colors[0], dark).replace(")", " / .14)"));
  } else {
    root.style.removeProperty("--accent");
    root.style.removeProperty("--accent-ink");
    root.style.removeProperty("--soft");
  }
}
