// Liquid glass for elements drawn over our own content: the edges bend what is
// behind them, like a thick lens, using an SVG displacement filter.
"use strict";
(() => {
  const NS = "http://www.w3.org/2000/svg";
  let svg, count = 0;
  const filters = new Map();

  /** Red holds the sideways push, green the vertical one; 128 means none. */
  function lens(w, h, radius, rim) {
    const k = 0.25; // a small map is enough, it is smooth
    const cw = Math.max(2, Math.round(w * k)), ch = Math.max(2, Math.round(h * k));
    const canvas = Object.assign(document.createElement("canvas"), { width: cw, height: ch });
    const ctx = canvas.getContext("2d");
    const image = ctx.createImageData(cw, ch);
    for (let y = 0; y < ch; y++) {
      for (let x = 0; x < cw; x++) {
        const px = x / k, py = y / k;
        // distance inside the rounded rectangle, and the direction to its nearest edge
        const qx = Math.abs(px - w / 2) - (w / 2 - radius), qy = Math.abs(py - h / 2) - (h / 2 - radius);
        const outside = Math.hypot(Math.max(qx, 0), Math.max(qy, 0));
        const depth = radius - outside - Math.min(Math.max(qx, qy), 0);
        let nx = 0, ny = 0;
        if (qx > 0 && qy > 0) [nx, ny] = [qx / outside, qy / outside];
        else if (qx > qy) nx = 1;
        else ny = 1;
        const bend = Math.max(0, 1 - depth / rim) ** 2;
        const i = (y * cw + x) * 4;
        image.data[i] = 128 - Math.sign(px - w / 2) * nx * bend * 127;
        image.data[i + 1] = 128 - Math.sign(py - h / 2) * ny * bend * 127;
        image.data[i + 2] = 128;
        image.data[i + 3] = 255;
      }
    }
    ctx.putImageData(image, 0, 0);
    return canvas.toDataURL();
  }

  function make(tag, attributes) {
    const e = document.createElementNS(NS, tag);
    for (const [name, value] of Object.entries(attributes)) e.setAttribute(name, value);
    return e;
  }

  function update(el) {
    const w = el.offsetWidth, h = el.offsetHeight;
    if (!w || !h) return;
    let entry = filters.get(el);
    if (!entry) {
      if (!svg) {
        svg = make("svg", { width: 0, height: 0, style: "position:absolute" });
        document.body.append(svg);
      }
      const id = "lens" + count++;
      const filter = make("filter", { id, x: 0, y: 0, filterUnits: "userSpaceOnUse", "color-interpolation-filters": "sRGB" });
      const map = make("feImage", { result: "map", preserveAspectRatio: "none", x: 0, y: 0 });
      filter.append(map, make("feDisplacementMap", { in: "SourceGraphic", in2: "map", scale: 46, xChannelSelector: "R", yChannelSelector: "G" }));
      svg.append(filter);
      entry = { filter, map, size: "" };
      filters.set(el, entry);
    }
    const size = `${w}x${h}`;
    if (entry.size !== size) {
      entry.size = size;
      const radius = Math.min(parseFloat(getComputedStyle(el).borderTopLeftRadius) || 16, w / 2, h / 2);
      for (const part of [entry.filter, entry.map]) {
        part.setAttribute("width", w);
        part.setAttribute("height", h);
      }
      entry.map.setAttribute("href", lens(w, h, radius, Math.min(28, h / 2)));
    }
    el.style.backdropFilter = `url(#${entry.filter.id}) blur(3px) saturate(1.7)`;
  }

  const watch = new ResizeObserver((all) => all.forEach((e) => update(e.target)));

  /** Turns an element into glass, or back. */
  window.liquid = (el, on = true) => {
    // drop the filters of elements that have since been redrawn
    for (const [old, entry] of filters) {
      if (!old.isConnected) { watch.unobserve(old); entry.filter.remove(); filters.delete(old); }
    }
    if (on) {
      watch.observe(el, { box: "border-box" });
      update(el);
    } else {
      watch.unobserve(el);
      filters.get(el)?.filter.remove();
      filters.delete(el);
      el.style.backdropFilter = "";
    }
  };
})();
