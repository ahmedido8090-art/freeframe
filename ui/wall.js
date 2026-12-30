// The page shown behind the desktop icons.
"use strict";
const { invoke, convertFileSrc } = window.__TAURI__.core;
const stage = document.getElementById("stage");

const QUOTES = ["Start small. Start now.", "Done beats perfect.", "One window at a time.", "Rest is part of the work.",
  "Make it work, then make it lovely.", "Slow is smooth, smooth is fast.", "Curiosity is a good compass.", "Ship it, then listen."];
let cfg, tick = { paused: false, x: -1, y: -1, down: false, audio: [], cpu: 0, ram: 0, playing: null };
let renderer, canvas, media, motion, frame = 0, time = 0, last = performance.now(), wasDown = false, click = [0, 0, 9];

const usesShader = () => !["image", "video", "web"].includes(cfg.scene);

/** Swaps what fills the screen. Errors fall back to a built-in scene. */
async function build() {
  stage.replaceChildren();
  renderer = canvas = media = motion = null;
  const url = cfg.file ? convertFileSrc(cfg.file) : "";
  if (cfg.scene === "image" && url) {
    const picture = Object.assign(document.createElement("img"), { src: url });
    stage.append(picture);
    motion = makeMotion(picture);
  } else if (cfg.scene === "video" && url) {
    media = Object.assign(document.createElement("video"), { src: url, muted: true, loop: true, autoplay: true, playsInline: true });
    stage.append(media);
  } else if (cfg.scene === "web" && url) {
    // sandboxed: the page can run its own script but cannot reach Freeframe
    const f = document.createElement("iframe");
    f.sandbox = "allow-scripts";
    f.src = url;
    stage.append(f);
  } else {
    canvas = document.createElement("canvas");
    stage.append(canvas);
    renderer = makeRenderer(canvas, false);
    if (cfg.scene === "shader" && url) {
      try { renderer.custom(await (await fetch(url)).text()); }
      catch (e) { console.error("shader file failed:", e); }
    }
    resize();
  }
}

function resize() {
  if (!canvas) return;
  const k = (cfg.scale / 100) * devicePixelRatio;
  canvas.width = Math.max(2, Math.round(innerWidth * k));
  canvas.height = Math.max(2, Math.round(innerHeight * k));
}
addEventListener("resize", resize);

const animated = () => cfg && (usesShader() || (motion && moving(cfg.motion)) || cfg.widgets.some((w) => w.kind === "visualizer"));

/** One timer at the chosen frame rate; none at all while paused or for still content. */
let timer = 0;
function schedule() {
  clearTimeout(timer);
  timer = 0;
  // a slow zoom stutters below 30 frames a second
  if (!tick.paused && animated()) timer = setTimeout(draw, 1000 / (motion ? Math.max(cfg.fps, 30) : cfg.fps));
}

function draw() {
  const now = performance.now();
  const dt = Math.min((now - last) / 1000, 0.1);
  last = now;
  time += dt * (cfg.speed / 50);
  click[2] += dt;
  frame++;
  if (renderer && usesShader()) {
    renderer.draw({
      scene: cfg.scene === "shader" ? "custom" : cfg.scene, time, colors: cfg.colors, intensity: cfg.intensity / 100,
      x: tick.x, y: tick.y, click, audio: cfg.audio || cfg.scene === "spectrum" ? tick.audio : [],
    });
  }
  motion?.draw(dt, cfg.motion, tick);
  drawVisualizers();
  schedule();
}

// ---------- widgets
let glassy = false;
function glaze() {
  for (const el of document.querySelectorAll(".w")) liquid(el, glassy && !!cfg.panels);
}
async function look() {
  const t = await invoke("theme");
  const next = t.style === "glass";
  document.documentElement.dataset.style = t.style;
  if (next !== glassy) { glassy = next; if (cfg) glaze(); }
  setTimeout(look, 3000);
}
look();
const make = (tag, className, text = "") => Object.assign(document.createElement(tag), { className, textContent: text });

function buildWidgets() {
  const root = document.getElementById("widgets");
  const spots = Array.from({ length: 9 }, (_, i) => make("div", `spot r${Math.floor(i / 3)} c${i % 3}`));
  root.replaceChildren(...spots);
  root.style.setProperty("--a", cfg.colors[0]);
  root.classList.toggle("panels", cfg.panels);
  for (const w of cfg.widgets) {
    const el = make(w.kind === "visualizer" ? "canvas" : "div", "w " + w.kind);
    el.widget = w;
    const size = 1.4 + w.size * 0.45;
    el.style.fontSize = w.kind === "clock" || w.kind === "vclock" ? `${size * 0.9}vh` : `${size * 0.75}vh`;
    if (w.kind === "visualizer") Object.assign(el, { width: 320, height: 80 });
    spots[Math.min(w.place, 8)].append(el);
  }
  updateWidgets();
  if (glassy) glaze();
}

function updateWidgets() {
  const now = new Date();
  for (const el of document.querySelectorAll(".w")) {
    const w = el.widget;
    if (w.kind === "clock") el.textContent = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    else if (w.kind === "date") el.textContent = now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
    else if (w.kind === "greeting") el.textContent = ["Good night", "Good morning", "Good afternoon", "Good evening"][Math.floor(now.getHours() / 6)];
    else if (w.kind === "text") el.textContent = w.text;
    else if (w.kind === "vclock") {
      const two = (n) => String(n).padStart(2, "0");
      el.replaceChildren(make("strong", "", two(now.getHours())), make("strong", "", two(now.getMinutes())),
        make("small", "", now.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })));
    } else if (w.kind === "todo") {
      el.replaceChildren(make("small", "", "To do"), ...w.text.split(";").filter((t) => t.trim()).slice(0, 8).map((t) => make("div", "", "○  " + t.trim())));
    } else if (w.kind === "quote") {
      el.textContent = QUOTES[Math.floor(now.getTime() / 86400000) % QUOTES.length];
    }
    else if (w.kind === "media") {
      const p = tick.playing;
      el.replaceChildren(p && p.title ? document.createTextNode("♪ " + p.title) : "", make("small", "", p?.artist || ""));
    } else if (w.kind === "stats") {
      el.replaceChildren(...[["CPU", tick.cpu], ["RAM", tick.ram]].map(([name, v]) => {
        const row = make("div", "", `${name} ${String(v).padStart(3, " ")}%`);
        const bar = make("i", ""), fill = make("b", "");
        fill.style.width = v + "%";
        bar.append(fill);
        row.append(bar);
        return row;
      }));
    }
  }
}

function drawVisualizers() {
  for (const c of document.querySelectorAll("canvas.visualizer")) {
    const g = c.getContext("2d");
    g.clearRect(0, 0, c.width, c.height);
    g.fillStyle = cfg.colors[0];
    for (let i = 0; i < 32; i++) {
      const h = 3 + (tick.audio[i] || 0) * (c.height - 4);
      g.fillRect(i * 10 + 2, c.height - h, 6, h);
    }
  }
}

// ---------- settings and live data
async function apply(next) {
  const rebuild = !cfg || cfg.scene !== next.scene || cfg.file !== next.file;
  cfg = next;
  if (rebuild) await build();
  else resize();
  // once more, so movement that was just switched off settles back
  motion?.draw(0, cfg.motion, tick);
  document.getElementById("dim").style.opacity = cfg.dim / 100;
  buildWidgets();
  schedule();
}

(async () => {
  const { listen } = window.__TAURI__.event;
  await listen("wall-config", (e) => apply(e.payload));
  await listen("wall-tick", (e) => {
    tick = e.payload;
    if (tick.down && !wasDown) click = [tick.x, tick.y, 0];
    wasDown = tick.down;
    if (media) tick.paused ? media.pause() : media.paused && media.play().catch(() => {});
    if (tick.paused || !timer) schedule();
  });
  await apply(await invoke("wallpaper_for"));
  setInterval(() => cfg && !tick.paused && updateWidgets(), 1000);
})();
