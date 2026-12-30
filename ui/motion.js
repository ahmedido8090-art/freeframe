// Movement for still pictures: a slow zoom, a shift that follows the mouse, a
// pulse with the music, and weather drawn on top. Used by the wallpaper window
// and by the preview in the switcher.
"use strict";

const OVERLAYS = { "": "Nothing", rain: "Rain", snow: "Snow", fireflies: "Fireflies" };

const moving = (m) => !!m && (m.zoom || m.depth || m.pulse || !!m.overlay);

/** Animates `picture` and draws its weather into a canvas placed right after it. */
function makeMotion(picture) {
  const sky = document.createElement("canvas");
  picture.after(sky);
  const g = sky.getContext("2d");
  let time = 0, beat = 0, x = 0, y = 0, kind = "", bits = [];
  const rand = (a, b) => a + Math.random() * (b - a);

  // places are fractions of the screen, so a resize needs no new particles
  const seed = (name, power) => {
    const count = { rain: 260, snow: 190, fireflies: 45 }[name] || 0;
    return Array.from({ length: Math.round(count * (0.35 + power)) }, () =>
      ({ x: Math.random(), y: Math.random(), near: rand(0.35, 1), turn: rand(0, 6.28) }));
  };
  let strength = -1;

  return {
    /** `input`: mouse as 0..1 (negative when away) and the sound levels. */
    draw(dt, m, input = {}) {
      time += dt;
      const power = (m.strength ?? 50) / 100;
      if (kind !== m.overlay || strength !== m.strength) {
        kind = m.overlay;
        strength = m.strength;
        bits = seed(kind, power);
      }

      // eased, so neither the mouse nor a drum hit makes the picture jump
      const ease = Math.min(1, dt * 4);
      x += ((m.depth && input.x >= 0 ? input.x - 0.5 : 0) - x) * ease;
      y += ((m.depth && input.y >= 0 ? input.y - 0.5 : 0) - y) * ease;
      const bass = m.pulse && input.audio?.length ? input.audio.slice(0, 5).reduce((a, b) => a + b, 0) / 5 : 0;
      beat += (bass - beat) * Math.min(1, dt * (bass > beat ? 18 : 5));

      let scale = 1, dx = 0, dy = 0;
      if (m.zoom) {
        scale += (0.04 + 0.08 * power) * (0.5 - 0.5 * Math.cos(time * 0.12));
        dx += Math.sin(time * 0.053) * 1.2 * power;
        dy += Math.cos(time * 0.041) * 0.9 * power;
      }
      if (m.depth) {
        scale += 0.02 + 0.05 * power;
        dx -= x * (1 + 4 * power);
        dy -= y * (1 + 4 * power);
      }
      if (m.zoom) scale += 0.03 * power; // room to drift without showing an edge
      scale += beat * (0.02 + 0.06 * power);
      picture.style.transform = moving(m) ? `translate(${dx}%, ${dy}%) scale(${scale})` : "";
      picture.style.filter = m.pulse && beat > 0.01 ? `brightness(${1 + beat * 0.25 * power})` : "";

      const w = sky.clientWidth, h = sky.clientHeight;
      if (sky.width !== w || sky.height !== h) { sky.width = w; sky.height = h; }
      g.clearRect(0, 0, w, h);
      for (const b of bits) {
        // nearer drops shift more with the mouse, which is what reads as depth
        const px = () => b.x * w - x * b.near * w * 0.04, py = () => b.y * h - y * b.near * h * 0.04;
        if (kind === "rain") {
          b.y += dt * (0.9 + b.near * 0.9);
          b.x += dt * 0.08;
          g.strokeStyle = `rgba(200,220,255,${0.15 + b.near * 0.3})`;
          g.lineWidth = b.near * 1.6;
          g.beginPath();
          g.moveTo(px(), py());
          g.lineTo(px() - b.near * 3, py() - b.near * h * 0.035);
          g.stroke();
        } else if (kind === "snow") {
          b.y += dt * (0.03 + b.near * 0.07);
          b.x += dt * 0.02 * Math.sin(time * 0.7 + b.turn);
          g.fillStyle = `rgba(255,255,255,${0.3 + b.near * 0.55})`;
          g.beginPath();
          g.arc(px(), py(), b.near * 2.8, 0, 6.29);
          g.fill();
        } else {
          b.x += dt * 0.018 * Math.sin(time * 0.5 + b.turn);
          b.y += dt * 0.015 * Math.cos(time * 0.37 + b.turn * 2);
          const glow = Math.max(0, Math.sin(time * (0.6 + b.near) + b.turn * 3)) ** 2;
          const r = b.near * 11;
          const light = g.createRadialGradient(px(), py(), 0, px(), py(), r);
          light.addColorStop(0, `rgba(255,236,150,${glow})`);
          light.addColorStop(1, "rgba(255,190,60,0)");
          g.fillStyle = light;
          g.fillRect(px() - r, py() - r, r * 2, r * 2);
        }
        // what leaves one side comes back on the other
        b.x = (b.x + 1) % 1;
        b.y = (b.y + 1) % 1;
      }
    },
    remove() {
      sky.remove();
      picture.style.transform = picture.style.filter = "";
    },
  };
}
