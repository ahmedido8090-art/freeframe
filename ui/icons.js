// Drawn media buttons; the text symbols looked different on every PC.
"use strict";
const ICONS = {
  previous: "M6 5.5h2.2v13H6zM19 6.3v11.4a.8.8 0 0 1-1.2.7l-8-5.7a.8.8 0 0 1 0-1.4l8-5.7a.8.8 0 0 1 1.2.7z",
  play: "M8 5.9v12.2a.9.9 0 0 0 1.4.8l9.2-6.1a.9.9 0 0 0 0-1.6L9.4 5.1a.9.9 0 0 0-1.4.8z",
  pause: "M7 5.5h3.4v13H7zM13.6 5.5H17v13h-3.4z",
  next: "M15.8 5.5H18v13h-2.2zM5 6.3v11.4a.8.8 0 0 0 1.2.7l8-5.7a.8.8 0 0 0 0-1.4l-8-5.7a.8.8 0 0 0-1.2.7z",
};
function control(icon, title, onclick, className = "") {
  const button = Object.assign(document.createElement("button"), { title, onclick, className: "control " + className });
  button.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${ICONS[icon]}"/></svg>`;
  return button;
}
