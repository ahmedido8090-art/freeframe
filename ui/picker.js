"use strict";
window.__TAURI__.core.invoke("theme").then(applyAppearance);
document.body.append(createSwitcher({ full: true }).element);
