"use strict";
// The page "Claude", below its switches: the lines to copy, and what Claude did last.
// Names of apps and files in it come from elsewhere: only ever set with textContent.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const shown = () => !$("page-claude").hidden;
  const DAY = 24 * 60 * 60 * 1000;

  const clock = (date) => date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

  function when(at) {
    const date = new Date(at);
    const time = clock(date);
    const midnight = new Date().setHours(0, 0, 0, 0);
    if (at >= midnight) return time;
    if (at >= midnight - DAY) return "Yesterday, " + time;
    return date.toLocaleDateString("en-US", { month: "short", day: "numeric" }) + ", " + time;
  }

  function row(line) {
    const li = document.createElement("li");
    li.className = "fr";
    const words = document.createElement("span");
    words.textContent = line.words;
    const time = document.createElement("time");
    time.className = "r";
    time.dateTime = new Date(line.at).toISOString();
    time.textContent = when(line.at);
    li.append(words, time);
    return li;
  }

  /* ---------- Claude's timer, on top of the list while it runs ---------- */

  let timer = null;

  function showTimer(now) {
    timer = now;
    if (timer) {
      const at = new Date(timer.at);
      const today = at.toDateString() === new Date().toDateString();
      const day = today ? "" : " on " + at.toLocaleDateString("en-US", { weekday: "long" });
      $("cl-timer-words").textContent = "Claude's timer: " + timer.then + day + " at " + clock(at);
    } else if ($("cl-timer").contains(document.activeElement)) {
      // The button goes: the keyboard stays where the list begins.
      $("h-cl-lines").focus();
    }
    $("cl-timer").hidden = !timer;
  }

  $("cl-timer-cancel").addEventListener("click", async () => {
    if (!timer) return;
    try {
      await invoke("cancel_claude_timer", { number: timer.number });
      $("error").hidden = true;
    } catch (e) {
      $("error").textContent = String(e);
      $("error").hidden = false;
    }
    look();
  });

  let asked = 0;

  async function look() {
    if (!shown()) return;
    const mine = ++asked;
    let view;
    try {
      view = await invoke("claude_state");
    } catch (e) {
      $("error").textContent = String(e);
      $("error").hidden = false;
      return;
    }
    if (mine !== asked) return; // A newer answer is on its way.
    // Set only when they changed, so that a selection in them stays.
    if ($("cl-code").textContent !== view.code) $("cl-code").textContent = view.code;
    if ($("cl-desktop").textContent !== view.desktop) $("cl-desktop").textContent = view.desktop;
    $("cl-failed").hidden = !view.failed;
    $("cl-lines").replaceChildren(...view.lines.map(row));
    showTimer(view.timer);
    $("cl-none").hidden = view.lines.length > 0 || !!view.timer;
  }

  function select(node) {
    const range = document.createRange();
    range.selectNodeContents(node);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  }

  for (const button of document.querySelectorAll("[data-copy]")) {
    let back = 0;
    button.addEventListener("click", async () => {
      const node = $(button.dataset.copy);
      let said = "Copied";
      try {
        await navigator.clipboard.writeText(node.textContent);
      } catch {
        // It is marked, so that the keys do it.
        select(node);
        said = "Press Ctrl+C";
      }
      button.textContent = said;
      clearTimeout(back);
      back = setTimeout(() => { button.textContent = "Copy"; }, 2500);
    });
  }

  document.querySelector('[data-page="claude"]').addEventListener("click", look);
  window.addEventListener("claude-look", look);
  listen("claude", look);
})();
