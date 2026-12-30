// The wallpaper switcher: a fan of cards over a live preview. Used inside the
// app's Wallpaper page and full screen.
"use strict";
function createSwitcher({ full = false } = {}) {
  const { invoke, convertFileSrc } = window.__TAURI__.core;
  const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
  const btn = (textContent, onclick, className = "") => make("button", { textContent, onclick, className });
  const TABS = ["Built-in", "My files", "Favourites", "Wallhaven", "Workshop"];
  const HINT = "← → or wheel to browse · Enter to set · F favourite · R random · Tab next source";

  const root = make("div", { className: "switcher" + (full ? " full" : ""), tabIndex: 0 });
  const previewBox = make("div", { className: "sw-preview" });
  const tabs = make("nav");
  const tools = make("div", { className: "sw-tools" });
  const note = make("p", { className: "sw-note" });
  const panel = make("div", { className: "sw-panel", hidden: true });
  const actions = make("div", { className: "sw-actions" });
  const fan = make("div", { className: "sw-fan" });
  const motionBox = make("div", { className: "sw-motion", hidden: true });
  root.append(previewBox, make("header", {}, tabs, tools), note, panel, motionBox, actions, fan);
  let motion, motionFor, last = performance.now();

  let wall, files = [], online = [], workshop = [], tab = "Built-in", items = [], index = 0, page = 1;
  let renderer, previewCanvas, time = 6, busy = false, hasKey = false, sites = [], downloading = null;
  const cards = new Map(), palettes = new Map();

  const query = make("input", { placeholder: "Search", autocomplete: "off" });
  const sort = make("select");
  const kind = make("select", {}, make("option", { value: "Video", textContent: "Videos (played by Freeframe)" }),
    make("option", { value: "Scene", textContent: "Scenes (played by Wallpaper Engine)" }));
  const say = (text) => (note.textContent = text);
  const src = (path) => !path ? "" : path.startsWith("https:") ? path : convertFileSrc(path);
  const builtins = () => Object.entries(SCENES).map(([id, [name]]) => ({ id, name, kind: "scene", source: "builtin", colors: wall.colors }));
  const workshopId = (item) => item.source === "workshop" ? item.id : item.source === "engine" ? item.path.split("\\").slice(-2)[0] : null;

  /** Three colors for borders and widgets, picked from a picture. */
  function paletteFrom(image) {
    const c = make("canvas", { width: 48, height: 27 }), g = c.getContext("2d", { willReadFrequently: true });
    g.drawImage(image, 0, 0, 48, 27);
    const data = g.getImageData(0, 0, 48, 27).data, bins = new Map();
    for (let i = 0; i < data.length; i += 4) {
      const key = (data[i] >> 5) * 64 + (data[i + 1] >> 5) * 8 + (data[i + 2] >> 5);
      const b = bins.get(key) || [0, 0, 0, 0];
      bins.set(key, [b[0] + data[i], b[1] + data[i + 1], b[2] + data[i + 2], b[3] + 1]);
    }
    const all = [...bins.values()].map(([r, gr, b, n]) => {
      const rgb = [r / n, gr / n, b / n].map(Math.round), max = Math.max(...rgb), min = Math.min(...rgb);
      return { rgb, n, vivid: ((max - min) / 255) * (max / 255), light: (max + min) / 510 };
    });
    const hex = (rgb) => "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");
    const accents = [...all].sort((a, b) => b.vivid * Math.sqrt(b.n) - a.vivid * Math.sqrt(a.n));
    const main = accents[0];
    const second = accents.find((a) => a.rgb.reduce((s, v, i) => s + Math.abs(v - main.rgb[i]), 0) > 90) || main;
    const dark = [...all].sort((a, b) => a.light - b.light || b.n - a.n)[0];
    return [hex(main.rgb), hex(second.rgb), hex(dark.rgb.map((v) => Math.round(v * 0.6)))];
  }

  /** Wallhaven lists colors by area; put them in main, second, background order. */
  function arrange(colors) {
    if (colors.length < 3) return colors;
    const info = colors.map((c) => {
      const v = [1, 3, 5].map((at) => parseInt(c.slice(at, at + 2), 16));
      return { c, vivid: (Math.max(...v) - Math.min(...v)) * Math.max(...v), light: v[0] + v[1] + v[2] };
    });
    const back = [...info].sort((a, b) => a.light - b.light)[0];
    const rest = info.filter((i) => i !== back).sort((a, b) => b.vivid - a.vivid);
    return [rest[0].c, rest[1].c, back.c];
  }

  function swatches(colors) {
    return make("ul", {}, ...colors.slice(0, 3).map((c, i) => {
      const li = make("li", {}, make("span", { textContent: ["MAIN", "SECOND", "BACK"][i] }), make("span", { textContent: c.toUpperCase() }));
      const bright = [1, 3, 5].reduce((s, at) => s + parseInt(c.slice(at, at + 2), 16), 0) > 300;
      li.style.background = c;
      li.style.color = bright ? "#10121c" : "#f4f5fc";
      return li;
    }));
  }

  function drawScene(canvas, scene) {
    renderer ??= makeRenderer((previewCanvas = make("canvas", { width: 640, height: 360 })));
    if (!renderer) return;
    const audio = Array.from({ length: 32 }, (_, i) => 0.3 + 0.3 * Math.sin(time * 3 + i * 0.6));
    renderer.draw({ scene, time, colors: wall.colors, intensity: wall.intensity / 100, audio });
    canvas.getContext("2d").drawImage(previewCanvas, 0, 0, canvas.width, canvas.height);
  }

  function cardFor(item, i) {
    const card = make("div", { className: "sw-card" }), list = make("div");
    let art;
    if (item.kind === "scene") {
      art = make("canvas", { width: 320, height: 180 });
      requestAnimationFrame(() => drawScene(art, item.id));
    } else if (item.kind === "video" && !item.thumb) {
      art = make("video", { src: src(item.path) + "#t=1", muted: true, preload: "metadata" });
    } else {
      art = make("img", { loading: "lazy" });
      if (!item.colors.length && item.source !== "workshop") {
        art.crossOrigin = "anonymous";
        art.onload = () => {
          try { palettes.set(item.id, paletteFrom(art)); list.replaceChildren(swatches(palettes.get(item.id))); } catch (e) { console.warn(e); }
        };
      }
      art.src = src(item.thumb || item.path);
    }
    if (item.colors.length) list.append(swatches(arrange(item.colors)));
    card.append(art, list, make("b", { textContent: item.name }));
    if (item.kind === "engine") card.append(make("em", { textContent: "Wallpaper Engine" }));
    if (wall.favourites.includes(item.id)) card.append(make("span", { className: "sw-fav", textContent: "★" }));
    card.onclick = () => (i === index ? apply() : move(i - index));
    return card;
  }

  /** Cards around the selection on an arc; others aren't created at all. */
  function layout() {
    const reach = Math.ceil((root.clientWidth || 900) / 2 / 110) + 1;
    for (const [i, card] of cards) if (Math.abs(i - index) > reach) { card.remove(); cards.delete(i); }
    for (let i = Math.max(0, index - reach); i <= Math.min(items.length - 1, index + reach); i++) {
      if (!cards.has(i)) { cards.set(i, cardFor(items[i], i)); fan.append(cards.get(i)); }
      const card = cards.get(i), d = i - index;
      card.classList.toggle("on", d === 0);
      const x = d * (full ? 122 : 104) + Math.sign(d) * 30, y = Math.min(d * d * 3.6, 150);
      card.style.transform = `translate(${x}px, ${y}px) rotate(${d * 3.4}deg)`;
      card.style.zIndex = 100 - Math.abs(d);
    }
  }

  function drawActions() {
    const item = items[index];
    if (!item) return actions.replaceChildren();
    const id = workshopId(item);
    const list = [];
    if (item.source === "workshop") {
      list.push(btn(downloading === item.id ? "Downloading…" : "Download and set", () => download(item), "primary"));
    } else list.push(btn("Set wallpaper", apply, "primary"));
    if (id) list.push(btn("Open in Steam", () => invoke("open_workshop_page", { id }).catch(say)));
    if (item.source === "engine") {
      list.push(btn("Unsubscribe", async (e) => {
        if (e.target.textContent === "Unsubscribe") return (e.target.textContent = "Click again to unsubscribe");
        try {
          await invoke("workshop_subscribe", { id, on: false });
          files = files.filter((f) => f !== item);
          show(index);
          say("Unsubscribed. Steam removes the files.");
        } catch (err) { say(err); }
      }));
    }
    if (item.kind === "image") list.push(btn("Movement", () => { motionBox.hidden = !motionBox.hidden; }));
    else motionBox.hidden = true;
    actions.replaceChildren(...list);
  }

  /** The choices for still pictures; they apply to whichever picture is showing. */
  function drawMotion() {
    const m = wall.motion;
    const save = () => invoke("set_motion", { motion: m }).catch(say);
    const check = (key, text) => {
      const box = make("input", { type: "checkbox", checked: m[key] });
      box.onchange = () => { m[key] = box.checked; save(); };
      return make("label", {}, box, " " + text);
    };
    const over = make("select", {}, ...Object.entries(OVERLAYS).map(([value, textContent]) => make("option", { value, textContent })));
    over.value = m.overlay;
    over.onchange = () => { m.overlay = over.value; save(); };
    const amount = make("input", { type: "range", min: 10, max: 100, value: m.strength });
    amount.oninput = () => { m.strength = Number(amount.value); };
    amount.onchange = save;
    motionBox.replaceChildren(
      make("b", { textContent: "Movement for still pictures" }),
      check("zoom", "Slow zoom and drift"),
      check("depth", "Follow the mouse"),
      check("pulse", "Pulse with the music"),
      make("label", {}, "On top ", over),
      make("label", {}, "Strength ", amount));
  }

  let previewFor = "", previewWait;
  function preview() {
    clearTimeout(previewWait);
    previewWait = setTimeout(() => {
      const item = items[index];
      previewFor = item?.id || "";
      if (!item) return previewBox.replaceChildren();
      if (item.kind === "scene") {
        const canvas = make("canvas", { width: 640, height: 360 });
        previewBox.replaceChildren(canvas);
        drawScene(canvas, item.id);
      } else if (item.source === "workshop" || item.kind === "engine") {
        previewBox.replaceChildren(make("img", { src: src(item.thumb), className: "soft" }));
      } else if (item.kind === "video") {
        previewBox.replaceChildren(make("video", { src: src(item.path), muted: true, loop: true, autoplay: true }));
      } else {
        const picture = make("img", { src: src(item.path) });
        previewBox.replaceChildren(picture);
        motion = makeMotion(picture);
        motionFor = picture;
      }
    }, 160);
  }

  // pictures move as they will on the desktop; the music is made up
  const pictures = setInterval(() => {
    const now = performance.now(), dt = Math.min((now - last) / 1000, 0.1);
    last = now;
    if (document.hidden || !root.getClientRects().length || !motionFor?.isConnected) return;
    const hit = Math.max(0, Math.sin(now / 160)) ** 6;
    motion.draw(dt, wall.motion, { x: pointer.x, y: pointer.y, audio: Array(32).fill(hit * 0.7) });
  }, 33);
  const pointer = { x: -1, y: -1 };
  root.addEventListener("pointermove", (e) => {
    const r = root.getBoundingClientRect();
    pointer.x = (e.clientX - r.left) / r.width;
    pointer.y = (e.clientY - r.top) / r.height;
  });
  root.addEventListener("pointerleave", () => { pointer.x = pointer.y = -1; });

  // built-in scenes keep moving in the preview, only while it can be seen
  const ticker = setInterval(() => {
    const item = items[index], canvas = previewBox.firstElementChild;
    if (document.hidden || !root.getClientRects().length || item?.kind !== "scene" || previewFor !== item.id || !canvas) return;
    time += 0.07 * (wall.speed / 50);
    drawScene(canvas, item.id);
  }, 70);

  function move(by) {
    if (!items.length) return;
    index = Math.max(0, Math.min(items.length - 1, index + by));
    layout();
    preview();
    drawActions();
    if ((tab === "Wallhaven" || tab === "Workshop") && index > items.length - 5 && !busy) search(page + 1);
  }

  // ---------- the Steam key: guide, entry and removal
  function keyGuide() {
    const input = make("input", { type: "password", placeholder: "Paste your 32-character key", autocomplete: "off", spellcheck: false, size: 36 });
    const own = make("input", { type: "checkbox" });
    const error = make("p", { className: "sw-error" });
    const saveBtn = btn("Test and save key", async () => {
      if (!own.checked) return (error.textContent = "Please tick the box first.");
      error.textContent = "Checking with Steam…";
      try {
        await invoke("save_steam_key", { key: input.value });
        input.value = "";
        hasKey = true;
        show();
        await search(1);
      } catch (e) { error.textContent = e; }
    }, "primary");
    const step = (...kids) => make("li", {}, ...kids);
    panel.replaceChildren(
      make("h3", { textContent: "Connect the Steam Workshop" }),
      make("ol", {},
        step("Open Steam's key page and sign in with the account that owns Wallpaper Engine. ",
          btn("Open key page", () => invoke("open_site", { name: "steamkey" }))),
        step("In \"Domain Name\" type anything, for example localhost. Tick the terms and press Register."),
        step("Steam may ask you to confirm in the Steam app on your phone. Accounts that have never spent money on Steam cannot create a key."),
        step("Copy the value shown after \"Key:\" and paste it here.")),
      make("div", { className: "sw-keyrow" }, input, saveBtn),
      make("label", {}, own, " I created this key with my own account and I will not share it."),
      error,
      make("p", { className: "sw-private", textContent: "Privacy: the key stays on this PC, encrypted for your Windows account. It is never shown again, never included in settings exports, and is sent only to Steam (api.steampowered.com) when you search. Programs running under your own Windows account could in principle read it. You can revoke it any time on the same Steam page." }),
    );
  }

  function toolbar() {
    const list = [];
    const searching = tab === "Wallhaven" || (tab === "Workshop" && hasKey);
    if (searching) list.push(query, sort);
    if (searching && tab === "Workshop") list.push(kind);
    if (tab === "Workshop" && hasKey) {
      list.push(btn("Remove key", async (e) => {
        if (e.target.textContent === "Remove key") return (e.target.textContent = "Click again to remove");
        await invoke("forget_steam_key");
        hasKey = false; workshop = []; show();
      }));
    }
    if (tab === "My files") {
      list.push(btn("Add files", async () => { const found = await invoke("add_files"); if (found) { files = found; show(); } }),
        btn("Choose folder", async () => { const found = await invoke("pick_folder"); if (found) { files = found; show(); } }),
        btn("Refresh", async () => { files = await invoke("library"); show(index); }));
    }
    const more = make("select", { className: "sw-more" }, make("option", { value: "", textContent: "Get more free wallpapers…" }),
      ...sites.map(([value, textContent]) => make("option", { value, textContent })));
    more.onchange = () => {
      if (!more.value) return;
      invoke("open_site", { name: more.value }).catch(say);
      more.value = "";
      say("After downloading, use My files → Add files.");
    };
    list.push(more, btn(full ? "✕" : "Full screen", () => invoke(full ? "close_picker" : "open_picker")));
    tools.replaceChildren(...list);
  }

  function show(keep = 0) {
    items = tab === "Built-in" ? builtins()
      : tab === "My files" ? files
      : tab === "Wallhaven" ? online
      : tab === "Workshop" ? (hasKey ? workshop : [])
      : [...builtins(), ...files, ...online, ...workshop].filter((i) => wall.favourites.includes(i.id));
    index = Math.max(0, Math.min(items.length - 1, keep));
    cards.clear();
    fan.replaceChildren();
    tabs.replaceChildren(...TABS.map((t) => btn(t, () => pickTab(t), t === tab ? "on" : "")));
    toolbar();
    panel.hidden = !(tab === "Workshop" && !hasKey);
    if (!panel.hidden) keyGuide();
    say(items.length || !panel.hidden ? (full ? HINT + " · Esc close" : HINT)
      : tab === "My files" ? "No pictures or videos yet. Add files or choose a folder."
      : tab === "Favourites" ? "Press F on a wallpaper to keep it here." : "");
    layout();
    preview();
    drawActions();
  }

  async function pickTab(next) {
    tab = next;
    query.value = "";
    const options = next === "Workshop"
      ? { top: "Top rated", trend: "Trending", popular: "Most subscribed", new: "Newest" }
      : { toplist: "Top rated", hot: "Trending", date_added: "Newest", random: "Random", relevance: "Relevance" };
    sort.replaceChildren(...Object.entries(options).map(([value, textContent]) => make("option", { value, textContent })));
    show();
    if ((tab === "Wallhaven" && !online.length) || (tab === "Workshop" && hasKey && !workshop.length)) await search(1);
  }

  async function search(next) {
    const from = tab;
    busy = true;
    say("Searching…");
    try {
      const found = from === "Workshop"
        ? await invoke("workshop_search", { query: query.value, sort: sort.value, tag: kind.value, page: next })
        : await invoke("wallhaven_search", { query: query.value, sort: sort.value, page: next });
      page = next;
      const merged = next === 1 ? found : [...(from === "Workshop" ? workshop : online), ...found];
      if (from === "Workshop") workshop = merged; else online = merged;
      if (tab === from) show(next === 1 ? 0 : index);
      if (!merged.length) say("Nothing found.");
    } catch (e) { say(String(e)); }
    busy = false;
  }

  async function setAsWallpaper(item) {
    if (item.kind === "engine") say("Handing this to Wallpaper Engine…");
    await invoke("apply_wallpaper", { item: { ...item, colors: item.kind === "scene" ? [] : palettes.get(item.id) || arrange(item.colors) } });
    wall = await invoke("get_wallpaper");
    say(item.kind === "engine" ? "Sent to Wallpaper Engine." : "Set as your wallpaper.");
  }

  async function apply() {
    const item = items[index];
    if (!item || busy) return;
    if (item.source === "workshop") return download(item);
    busy = true;
    say("Setting…");
    try { await setAsWallpaper(item); } catch (e) { say("Could not set it: " + e); }
    busy = false;
  }

  /** Subscribes, waits for Steam to finish, then sets it. */
  async function download(item) {
    if (downloading) return say("Wait for the current download to finish.");
    downloading = item.id;
    drawActions();
    say("Asking Steam to subscribe…");
    try {
      await invoke("workshop_subscribe", { id: item.id, on: true });
      say("Steam is downloading. This can take a few minutes for large videos.");
      for (let i = 0; i < 300 && root.isConnected !== undefined; i++) {
        await new Promise((r) => setTimeout(r, 2000));
        files = await invoke("library");
        const got = files.find((f) => f.source === "engine" && workshopId(f) === item.id);
        if (got) {
          await setAsWallpaper(got);
          break;
        }
        if (i === 299) say("Still downloading. Find it under My files once Steam is done.");
      }
    } catch (e) { say(String(e)); }
    downloading = null;
    drawActions();
  }

  async function favourite() {
    const item = items[index];
    if (!item) return;
    wall.favourites = wall.favourites.includes(item.id) ? wall.favourites.filter((f) => f !== item.id) : [...wall.favourites, item.id];
    await invoke("set_favourites", { favourites: wall.favourites });
    show(index);
  }

  // ---------- input
  sort.onchange = kind.onchange = () => search(1);
  query.onkeydown = (e) => { if (e.key === "Enter") search(1); if (e.key === "Escape") query.blur(); };
  (full ? root : fan).addEventListener("wheel", (e) => {
    if (e.target.closest("select, .sw-panel, .sw-motion")) return;
    e.preventDefault();
    move(Math.sign(e.deltaY || e.deltaX));
  }, { passive: false });
  const onKey = (e) => {
    if (!root.isConnected || e.target.closest?.("input, select, #palette")) return;
    // inside the app, keys belong to the switcher only while it has focus
    if (!full && !root.contains(document.activeElement)) return;
    if (e.key === "Escape" && full) invoke("close_picker");
    else if (e.key === "ArrowLeft") move(-1);
    else if (e.key === "ArrowRight") move(1);
    else if (e.key === "Enter" && !e.target.closest?.("button")) apply();
    else if (e.key === "Tab") pickTab(TABS[(TABS.indexOf(tab) + 1) % TABS.length]);
    else if (e.key.toLowerCase() === "f") favourite();
    else if (e.key.toLowerCase() === "r") move(Math.floor(Math.random() * items.length) - index);
    else return;
    e.preventDefault();
  };
  addEventListener("keydown", onKey);
  const resized = new ResizeObserver(() => wall && layout());
  resized.observe(root);
  root.addEventListener("pointerdown", (e) => { if (!e.target.closest("button, input, select, label, a")) root.focus({ preventScroll: true }); });

  (async () => {
    wall = await invoke("get_wallpaper");
    [files, hasKey, sites] = await Promise.all([invoke("library"), invoke("has_steam_key"), invoke("free_sites")]);
    drawMotion();
    await pickTab("Built-in");
    show(Math.max(0, Object.keys(SCENES).indexOf(wall.scene)));
    if (full) root.focus();
  })();

  return {
    element: root,
    /** The settings changed elsewhere: pick up new colors. */
    async refresh() {
      const next = await invoke("get_wallpaper");
      const recolor = String(next.colors) !== String(wall?.colors);
      wall = next;
      drawMotion();
      if (recolor && tab === "Built-in") show(index);
    },
    destroy() { clearInterval(ticker); clearInterval(pictures); removeEventListener("keydown", onKey); resized.disconnect(); root.remove(); },
  };
}
