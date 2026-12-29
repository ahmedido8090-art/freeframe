// One clickable desktop widget; which one comes from the address.
"use strict";
const { invoke } = window.__TAURI__.core;
const kind = location.hash.slice(1);
const body = document.getElementById("body");
const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
document.getElementById("title").textContent = { music: "Now playing", weather: "Weather", calendar: "Calendar" }[kind];

async function music() {
  const song = make("div", { className: "song" }), by = make("div", { className: "by" });
  const press = (icon, action, title, className) => control(icon, title, async () => {
    await invoke("run_action_quiet", { action });
    setTimeout(update, 600);
  }, className);
  const buttons = make("div", { className: "controls" });
  let shown = null;
  body.replaceChildren(song, by, buttons);
  async function update() {
    const p = await invoke("now_playing");
    song.textContent = p?.title || "Nothing playing";
    by.textContent = p?.artist || "";
    if (shown !== !!p?.playing) {
      shown = !!p?.playing;
      buttons.replaceChildren(press("previous", "media_prev", "Previous"),
        press(shown ? "pause" : "play", "media_play", shown ? "Pause" : "Play", "main"), press("next", "media_next", "Next"));
    }
  }
  await update();
  setInterval(update, 3000);
}

// WMO weather codes, grouped
const sky = (c) => c === 0 ? "Clear" : c <= 2 ? "Partly cloudy" : c === 3 ? "Overcast" : c <= 48 ? "Fog" : c <= 57 ? "Drizzle"
  : c <= 67 ? "Rain" : c <= 77 ? "Snow" : c <= 82 ? "Showers" : c <= 86 ? "Snow showers" : "Thunderstorm";

async function weather() {
  async function update() {
    const cfg = (await invoke("get_cards")).weather;
    if (!cfg.city) return body.replaceChildren("Choose a city in Freeframe under Desktop widgets.");
    try {
      const w = await invoke("weather", { lat: cfg.lat, lon: cfg.lon, fahrenheit: cfg.fahrenheit });
      const t = (v) => Math.round(v) + "°";
      body.replaceChildren(
        make("div", { textContent: cfg.city }),
        make("div", { className: "now" }, make("b", { textContent: t(w.current.temperature_2m) }), sky(w.current.weather_code)),
        make("div", { className: "days" }, ...w.daily.time.slice(1, 4).map((day, i) => make("div", {},
          make("small", { textContent: new Date(day + "T12:00").toLocaleDateString([], { weekday: "short" }) }),
          sky(w.daily.weather_code[i + 1]),
          make("small", { textContent: `${t(w.daily.temperature_2m_max[i + 1])} / ${t(w.daily.temperature_2m_min[i + 1])}` })))));
    } catch { body.replaceChildren("The weather service could not be reached."); }
  }
  await update();
  setInterval(update, 15 * 60 * 1000);
  addEventListener("focus", update);
}

async function calendar() {
  let month = new Date(), picked = null, events = (await invoke("get_cards")).calendar.events;
  const key = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  function draw() {
    const first = new Date(month.getFullYear(), month.getMonth(), 1);
    const lead = (first.getDay() + 6) % 7; // weeks start on Monday
    const count = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
    const step = (n) => { month = new Date(month.getFullYear(), month.getMonth() + n, 1); picked = null; draw(); };
    const cells = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map((d) => make("small", { textContent: d }));
    for (let i = 0; i < lead; i++) cells.push(make("span"));
    for (let n = 1; n <= count; n++) {
      const k = key(new Date(month.getFullYear(), month.getMonth(), n));
      cells.push(make("button", { textContent: n, onclick: () => { picked = k; draw(); },
        className: [k === key(new Date()) && "today", events.some((e) => e.date === k) && "has", k === picked && "on"].filter(Boolean).join(" ") }));
    }
    const shown = picked || key(new Date());
    const input = make("input", { placeholder: "Add a note and press Enter", maxLength: 200,
      value: events.find((e) => e.date === shown)?.text || "" });
    input.onkeydown = async (e) => {
      if (e.key !== "Enter") return;
      events = events.filter((ev) => ev.date !== shown);
      if (input.value.trim()) events.push({ date: shown, text: input.value.trim() });
      await invoke("set_events", { events });
      draw();
    };
    body.replaceChildren(
      make("div", { className: "month" }, make("button", { textContent: "‹", onclick: () => step(-1) }),
        month.toLocaleDateString([], { month: "long", year: "numeric" }), make("button", { textContent: "›", onclick: () => step(1) })),
      make("div", { className: "grid" }, ...cells),
      make("div", { className: "note" }, make("label", { textContent: new Date(shown + "T12:00").toLocaleDateString([], { day: "numeric", month: "long" }) }), input));
  }
  draw();
}

async function look() {
  applyAppearance(await invoke("theme"));
  setTimeout(look, 2000);
}
look();
({ music, weather, calendar })[kind]?.();
