"use strict";
const invoke = window.__TAURI_INTERNALS__.invoke;
const [back, stop, open, leave, words] =
  ["back", "stop", "open", "leave", "words"].map((id) => document.getElementById(id));

// Also called by src/screen.rs when that has changed.
window.look = async () => {
  const bar = await invoke("screen_shape");
  back.hidden = !bar.back;
  stop.hidden = !bar.watched;
  // While a phone watches, that is what the bar is for.
  const note = bar.watched ? null : bar.note;
  open.hidden = leave.hidden = !note;
  document.body.classList.toggle("note", !!note);
  if (note) words.textContent = note;
  else if (bar.size) {
    // The bar is on the main screen, whichever was set.
    const which = bar.on ? `the screen \u201c${bar.on}\u201d` : "this screen";
    words.textContent = `Your phone or tablet set ${which} to ${bar.size[0]} x ${bar.size[1]}`;
  }
  else words.textContent = "Your phone or tablet is viewing this screen";
};

back.addEventListener("click", async () => {
  back.disabled = true;
  await invoke("screen_shape_back");
  back.disabled = false;
  window.look();
});
open.addEventListener("click", () => invoke("screen_settings"));
leave.addEventListener("click", () => invoke("screen_leave"));
stop.addEventListener("click", () => {
  invoke("screen_stop");
});
window.look();
