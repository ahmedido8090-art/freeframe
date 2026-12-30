// The quick control panel: volume, music, timer, shortcuts and power.
"use strict";
(() => {
  const slider = make("input", { type: "range", min: 0, max: 100 });
  const level = make("span", { className: "dim" });
  let dragging = false;
  slider.oninput = () => { level.textContent = slider.value + "%"; invoke("set_volume", { percent: Number(slider.value) }); };
  slider.onpointerdown = () => (dragging = true);
  addEventListener("pointerup", () => (dragging = false));
  const mute = press("Mute", () => action("mute"));
  const battery = make("span", { className: "dim" });

  const music = box("Now playing");
  const drawPlayer = player(music);

  // the same timer the top bar shows
  const left = make("span", { className: "clock" });
  const timerRow = make("div", { className: "row" });
  const timerEnd = () => Number(localStorage.getItem("timer") || 0);
  let running = null;
  function drawTimer() {
    const ms = timerEnd() - Date.now();
    left.textContent = ms > 0 ? `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}` : timerEnd() ? "Time is up" : "";
    if (running === !!timerEnd()) return;
    running = !!timerEnd();
    const set = (minutes) => { localStorage.setItem("timer", minutes ? Date.now() + minutes * 60000 : 0); drawTimer(); };
    timerRow.replaceChildren(...(running ? [left, press("Clear", () => set(0))] : [1, 5, 10, 15, 30, 60].map((m) => press(m + "m", () => set(m)))));
  }
  setInterval(drawTimer, 500);
  drawTimer();

  const tile = (text, run) => press(text, run, "tile");
  const tiles = make("div", { className: "tiles" },
    tile("Wi-Fi", () => invoke("open_settings", { page: "wifi" })),
    tile("Bluetooth", () => invoke("open_settings", { page: "bluetooth" })),
    tile("Display", () => invoke("open_settings", { page: "display" })),
    tile("Screenshot", () => action("screenshot")),
    tile("Wallpapers", () => action("wallpaper_picker")),
    tile("Lyrics", () => action("lyrics")));

  // anything that ends the session asks twice
  const power = make("div", { className: "row power" }, ...[["lock", "Lock"], ["sleep", "Sleep"], ["restart", "Restart"], ["shutdown", "Shut down"]].map(([what, name]) => {
    const b = press(name, () => {
      if ((what === "restart" || what === "shutdown") && b.textContent === name) {
        b.textContent = "Confirm?";
        setTimeout(() => (b.textContent = name), 3000);
        return;
      }
      invoke("power", { what });
    });
    return b;
  }));

  document.body.append(
    box("Volume", make("div", { className: "row" }, slider, level, mute), battery),
    music, box("Timer", timerRow), tiles, power);

  every((s) => {
    if (s.volume && !dragging) {
      slider.value = s.volume[0];
      level.textContent = s.volume[0] + "%";
      mute.textContent = s.volume[1] ? "Unmute" : "Mute";
    }
    battery.textContent = s.battery ? `Battery ${s.battery[0]}%${s.battery[1] ? ", charging" : ""}` : "";
    drawPlayer(s.playing);
  });
})();
