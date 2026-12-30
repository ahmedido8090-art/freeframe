// Little looping animations that show what a gesture or setting does.
"use strict";

/** Positions are percentages of the stage: [left, top, width, height]. */
const HOME = [28, 24, 40, 50];
const FULL = [2, 4, 96, 84], LEFT = [2, 4, 47, 84], RIGHT = [51, 4, 47, 84];

function box([x, y, w, h], extra = {}) {
  return { left: x + "%", top: y + "%", width: w + "%", height: h + "%", opacity: 1, ...extra };
}
function node(cls, text) {
  const e = document.createElement("div");
  e.className = cls;
  if (text) e.textContent = text;
  return e;
}
function play(el, frames, ms = 2800) {
  el.animate(frames, { duration: ms, iterations: Infinity, easing: "ease-in-out", fill: "both" });
}
/** A cursor path: [time 0..1, x, y] */
const path = (points) => points.map(([offset, x, y]) => ({ offset, left: x + "%", top: y + "%" }));

/** What the window does when an action runs: keyframes from `from`, at times 0.55 to 0.85. */
function effect(action, from) {
  const hold = (to, extra) => [box(from), { ...box(from), offset: 0.55 }, { ...box(to, extra), offset: 0.7 }, { ...box(to, extra), offset: 0.92 }, box(from)];
  const map = {
    maximize: [FULL], snap_left: [LEFT], snap_right: [RIGHT], center: [[17, 10, 66, 74]],
    quarter_tl: [[2, 4, 47, 41]], quarter_tr: [[51, 4, 47, 41]], quarter_bl: [[2, 47, 47, 41]], quarter_br: [[51, 47, 47, 41]],
    pip: [[72, 62, 26, 26]], minimize: [[42, 92, 16, 6], { opacity: 0 }], minimize_all: [[42, 92, 16, 6], { opacity: 0 }],
    show_desktop: [[42, 92, 16, 6], { opacity: 0 }], close: [[40, 40, 16, 16], { opacity: 0 }],
    next_monitor: [[96, from[1], from[2], from[3]], { opacity: 0 }], desktop_next: [[-45, from[1], from[2], from[3]], { opacity: 0 }],
    desktop_prev: [[100, from[1], from[2], from[3]], { opacity: 0 }], opacity_down: [from, { opacity: 0.3 }],
    topmost: [from, { boxShadow: "0 0 0 2px var(--accent2), 0 12px 26px #000c" }],
    tile_columns: [[2, 4, 31, 84]], tile_grid: [[2, 4, 47, 41]], tile_main: [[2, 4, 57, 84]], tile_rows: [[2, 4, 96, 27]],
  };
  const m = map[action];
  return m ? hold(m[0], m[1]) : [box(from), box(from)];
}

/**
 * kind: move, resize, wheel, double, swipe-up/down/left/right, click, shake,
 * edge, magnet, throw, corner-0..3, tile-<layout>, auto
 */
function demo(kind, { action = "", key = "Alt", button = "Middle", caption = "" } = {}) {
  const stage = node("demo");
  const screen = node("screen");
  const win = node("mini");
  win.append(node("bar"));
  const other = node("mini other");
  other.append(node("bar"));
  const cursor = node("cursor");
  const chip = node("chip");
  screen.append(node("task"));
  stage.append(screen);
  if (caption) stage.append(node("caption", caption));

  const add = (...els) => screen.append(...els);
  const press = (label) => {
    chip.textContent = label;
    add(chip);
    play(chip, [{ opacity: 0.35 }, { opacity: 0.35, offset: 0.12 }, { opacity: 1, offset: 0.18 }, { opacity: 1, offset: 0.72 }, { opacity: 0.35, offset: 0.8 }, { opacity: 0.35 }]);
  };
  const mod = key ? key + " + " : "";

  if (kind === "move") {
    add(win, cursor); press(mod + "Left drag");
    play(win, [box([10, 14, 36, 46]), { ...box([10, 14, 36, 46]), offset: 0.2 }, { ...box([52, 36, 36, 46]), offset: 0.7 }, { ...box([52, 36, 36, 46]), offset: 0.9 }, box([10, 14, 36, 46])]);
    play(cursor, path([[0, 30, 55], [0.2, 30, 42], [0.7, 72, 64], [0.9, 72, 64], [1, 30, 55]]));
  } else if (kind === "resize") {
    add(win, cursor); press(mod + "Right drag");
    play(win, [box([14, 14, 34, 40]), { ...box([14, 14, 34, 40]), offset: 0.2 }, { ...box([14, 14, 68, 68]), offset: 0.7 }, { ...box([14, 14, 68, 68]), offset: 0.9 }, box([14, 14, 34, 40])]);
    play(cursor, path([[0, 50, 60], [0.2, 45, 50], [0.7, 79, 78], [0.9, 79, 78], [1, 50, 60]]));
  } else if (kind === "wheel") {
    add(other, win, cursor); press(mod + "Scroll");
    Object.assign(other.style, box([52, 12, 38, 48]));
    Object.assign(win.style, box(HOME));
    const what = {
      opacity: [{ opacity: 1 }, { opacity: 0.25, offset: 0.45 }, { opacity: 0.25, offset: 0.6 }, { opacity: 1 }],
      monitor: effect("next_monitor", HOME), desktops: effect("desktop_next", HOME),
    }[action];
    if (what) play(win, what);
    if (action === "volume") {
      const level = node("level"), fill = node("");
      level.append(fill); add(level);
      play(fill, [{ width: "20%" }, { width: "90%", offset: 0.5 }, { width: "20%" }]);
    }
    if (action === "focus") play(other, [{ filter: "brightness(1)" }, { filter: "brightness(2)", offset: 0.5 }, { filter: "brightness(1)" }]);
    play(cursor, path([[0, 46, 48], [0.5, 46, 52], [1, 46, 48]]));
  } else if (kind.startsWith("swipe-") || kind === "click" || kind === "double") {
    add(win, cursor);
    const d = { "swipe-up": [0, -28], "swipe-down": [0, 28], "swipe-left": [-28, 0], "swipe-right": [28, 0] }[kind];
    press(mod + (kind === "double" ? "Double click" : button + (d ? " swipe" : " click")));
    play(win, effect(action, HOME));
    if (d) {
      const trail = node("trail");
      add(trail);
      const [dx, dy] = d;
      play(cursor, path([[0, 48, 48], [0.2, 48, 48], [0.5, 48 + dx, 48 + dy], [0.85, 48 + dx, 48 + dy], [1, 48, 48]]));
      Object.assign(trail.style, { left: Math.min(48, 48 + dx) + "%", top: Math.min(48, 48 + dy) + "%",
        width: dx ? Math.abs(dx) + "%" : "3px", height: dy ? Math.abs(dy) + "%" : "3px" });
      play(trail, [{ opacity: 0 }, { opacity: 0, offset: 0.2 }, { opacity: 1, offset: 0.45 }, { opacity: 0, offset: 0.65 }, { opacity: 0 }]);
    } else {
      play(cursor, path([[0, 60, 70], [0.3, 48, 46], [0.85, 48, 46], [1, 60, 70]]));
      const ring = node("ring");
      add(ring);
      play(ring, [{ opacity: 0, transform: "scale(.2)" }, { opacity: 0, transform: "scale(.2)", offset: 0.35 }, { opacity: 1, transform: "scale(.6)", offset: 0.4 },
        { opacity: 0, transform: "scale(1.6)", offset: kind === "double" ? 0.47 : 0.6 }, { opacity: kind === "double" ? 1 : 0, transform: "scale(.6)", offset: 0.5 },
        { opacity: 0, transform: "scale(1.6)", offset: 0.62 }, { opacity: 0, transform: "scale(.2)" }].sort((a, b) => (a.offset ?? 1) - (b.offset ?? 1)));
    }
  } else if (kind === "shake") {
    const second = node("mini other");
    add(other, second, win, cursor); press(mod + "drag and shake");
    const xs = [30, 44, 20, 44, 20, 36, 30];
    const at = [0, 0.15, 0.25, 0.35, 0.45, 0.55, 1];
    play(win, xs.map((x, i) => ({ ...box([x, 26, 36, 46]), offset: at[i] })));
    play(cursor, path(xs.map((x, i) => [at[i], x + 18, 32])));
    for (const [el, from] of [[other, [4, 8, 26, 34]], [second, [70, 46, 26, 34]]]) play(el, effect(action, from));
  } else if (kind === "edge") {
    const ghost = node("ghost");
    add(ghost, win, cursor); press(mod + "drag to the edge");
    play(win, [box(HOME), { ...box(HOME), offset: 0.15 }, { ...box([0, 30, 40, 50]), offset: 0.55 }, { ...box(LEFT), offset: 0.68 }, { ...box(LEFT), offset: 0.92 }, box(HOME)]);
    play(cursor, path([[0, 48, 30], [0.15, 48, 30], [0.55, 1, 36], [0.92, 1, 36], [1, 48, 30]]));
    Object.assign(ghost.style, box(LEFT));
    play(ghost, [{ opacity: 0 }, { opacity: 0, offset: 0.45 }, { opacity: 1, offset: 0.55 }, { opacity: 0, offset: 0.68 }, { opacity: 0 }]);
  } else if (kind === "magnet") {
    add(other, win, cursor);
    Object.assign(other.style, box([58, 20, 36, 54]));
    play(win, [box([6, 30, 30, 44]), { ...box([22, 24, 30, 44]), offset: 0.5 }, { ...box([27, 20, 30, 54]), offset: 0.56 }, { ...box([27, 20, 30, 54]), offset: 0.9 }, box([6, 30, 30, 44])]);
    play(cursor, path([[0, 20, 34], [0.5, 36, 28], [0.9, 36, 28], [1, 20, 34]]));
  } else if (kind === "throw") {
    add(win, cursor); press(mod + "flick");
    play(win, [box([6, 30, 30, 40]), { ...box([6, 30, 30, 40]), offset: 0.15 }, { ...box([28, 24, 30, 40]), offset: 0.3 }, { ...box([68, 12, 30, 40]), offset: 0.55 }, { ...box([60, 10, 30, 40]), offset: 0.75 }, { ...box([60, 10, 30, 40]), offset: 0.92 }, box([6, 30, 30, 40])]);
    play(cursor, path([[0, 20, 36], [0.15, 20, 36], [0.3, 44, 30], [0.92, 48, 28], [1, 20, 36]]));
  } else if (kind.startsWith("corner-")) {
    const i = +kind.slice(7);
    const [x, y] = [[1, 2], [97, 2], [1, 95], [97, 95]][i];
    const spot = node("spot");
    add(win, spot, cursor);
    Object.assign(spot.style, { left: `calc(${x}% - 8px)`, top: `calc(${y}% - 8px)` });
    play(spot, [{ transform: "scale(.4)", opacity: 0 }, { transform: "scale(.4)", opacity: 0, offset: 0.4 }, { transform: "scale(2)", opacity: 1, offset: 0.55 }, { transform: "scale(.4)", opacity: 0, offset: 0.75 }, { transform: "scale(.4)", opacity: 0 }]);
    play(win, effect(action, HOME));
    play(cursor, path([[0, 50, 50], [0.4, x, y], [0.75, x, y], [1, 50, 50]]));
  } else if (kind === "tile-scroll" || (kind === "auto" && action === "scroll")) {
    // a row wider than the screen slides past; no column gets narrower
    [win, other, node("mini other")].forEach((w, i) => {
      add(w);
      const at = (shift) => box([2 + i * 49 - shift, 4, 47, 84]);
      play(w, [at(0), { ...at(0), offset: 0.25 }, { ...at(49), offset: 0.45 }, { ...at(49), offset: 0.75 }, at(0)], 4200);
    });
  } else if (kind.startsWith("tile-") || kind === "auto") {
    const layout = kind === "auto" ? action || "dwindle" : kind.slice(5);
    const slots = {
      columns: [[2, 4, 31, 84], [34.5, 4, 31, 84], [67, 4, 31, 84]],
      rows: [[2, 4, 96, 27], [2, 33, 96, 27], [2, 62, 96, 26]],
      grid: [[2, 4, 47, 41], [51, 4, 47, 41], [2, 47, 96, 41]],
      main: [[2, 4, 57, 84], [61, 4, 37, 41], [61, 47, 37, 41]],
      dwindle: [[2, 4, 47, 84], [51, 4, 47, 41], [51, 47, 47, 41]],
    }[layout];
    const messy = [[8, 12, 40, 46], [34, 30, 40, 46], [52, 8, 40, 46]];
    [win, other, node("mini other")].forEach((w, i) => {
      add(w);
      if (kind === "auto") {
        // windows open one after another and the others make room
        const two = [LEFT, RIGHT][i] || slots[i];
        const frames = [
          [FULL, two, slots[0]], [null, two, slots[1]], [null, null, slots[2]],
        ][i];
        play(w, [0, 0.3, 0.6, 0.92].map((offset, step) => {
          const f = frames[Math.min(step, 2)];
          return { offset, ...(f ? box(f) : box(slots[i], { opacity: 0 })) };
        }).concat({ offset: 1, ...(frames[0] ? box(frames[0]) : box(slots[i], { opacity: 0 })) }), 4200);
      } else {
        play(w, [box(messy[i]), { ...box(messy[i]), offset: 0.2 }, { ...box(slots[i]), offset: 0.45 }, { ...box(slots[i]), offset: 0.85 }, box(messy[i])], 3200);
      }
    });
  }
  return stage;
}
