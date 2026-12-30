// The dashboard: time, calendar, weather, computer load and music.
"use strict";
(async () => {
  const clock = make("div", { className: "big" }), date = make("div", { className: "dim" });
  const tickClock = () => {
    const now = new Date();
    clock.textContent = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    date.textContent = now.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long" });
  };
  tickClock();
  setInterval(tickClock, 1000);

  // calendar with one note a day, shared with the desktop widget
  const cards = await invoke("get_cards");
  let events = cards.calendar.events, month = new Date(), picked = null;
  const key = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const calendar = box("");
  function drawMonth() {
    const lead = (new Date(month.getFullYear(), month.getMonth(), 1).getDay() + 6) % 7;
    const count = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
    const step = (n) => { month = new Date(month.getFullYear(), month.getMonth() + n, 1); picked = null; drawMonth(); };
    const cells = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map((d) => make("small", { textContent: d }));
    for (let i = 0; i < lead; i++) cells.push(make("span"));
    for (let n = 1; n <= count; n++) {
      const k = key(new Date(month.getFullYear(), month.getMonth(), n));
      cells.push(press(n, () => { picked = k; drawMonth(); },
        [k === key(new Date()) && "today", events.some((e) => e.date === k) && "has", k === picked && "on"].filter(Boolean).join(" ")));
    }
    const day = picked || key(new Date());
    const note = make("input", { placeholder: "Add a note, press Enter", maxLength: 200, value: events.find((e) => e.date === day)?.text || "" });
    note.onkeydown = async (e) => {
      if (e.key !== "Enter") return;
      events = events.filter((ev) => ev.date !== day);
      if (note.value.trim()) events.push({ date: day, text: note.value.trim() });
      await invoke("set_events", { events });
      drawMonth();
    };
    calendar.replaceChildren(make("div", { className: "row spread" }, press("‹", () => step(-1)),
      make("h2", { textContent: month.toLocaleDateString([], { month: "long", year: "numeric" }) }), press("›", () => step(1))),
      make("div", { className: "month" }, ...cells), note);
  }
  drawMonth();

  const weather = box("Weather", make("div", { className: "dim", textContent: "Choose a city under Desktop widgets." }));
  const city = cards.weather;
  // WMO weather codes, grouped
  const sky = (c) => c === 0 ? "Clear" : c <= 2 ? "Partly cloudy" : c === 3 ? "Overcast" : c <= 48 ? "Fog" : c <= 57 ? "Drizzle"
    : c <= 67 ? "Rain" : c <= 77 ? "Snow" : c <= 82 ? "Showers" : c <= 86 ? "Snow showers" : "Thunderstorm";
  if (city.city) {
    invoke("weather", { lat: city.lat, lon: city.lon, fahrenheit: city.fahrenheit }).then((w) => {
      weather.replaceChildren(make("h2", { textContent: city.city }),
        make("div", { className: "row" }, make("span", { className: "temp", textContent: Math.round(w.current.temperature_2m) + "°" }), sky(w.current.weather_code)));
    }).catch(() => weather.lastChild.textContent = "The weather service could not be reached.");
  }

  const cpu = meter("Processor"), ram = meter("Memory"), disk = meter("Disk C:");
  const music = box("Now playing");
  const drawPlayer = player(music);

  document.body.append(
    make("div", { className: "column" }, box("", clock, date), weather, box("This PC", cpu.element, ram.element, disk.element)),
    make("div", { className: "column" }, calendar),
    make("div", { className: "column" }, music));

  every((s) => {
    cpu.set(s.cpu);
    ram.set(s.ram);
    if (s.disk) disk.set(s.disk[0], s.disk[1] + " GB free");
    drawPlayer(s.playing);
  });
})();
