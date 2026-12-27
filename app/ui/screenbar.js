"use strict";
document.getElementById("stop").addEventListener("click", () => {
  window.__TAURI_INTERNALS__.invoke("screen_stop");
});
