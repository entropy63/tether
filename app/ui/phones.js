"use strict";
// The Phones page. All state lives in the Rust part; this only shows it and sends
// the person's choices back. Names are set with textContent, never as HTML.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const SVG = "http://www.w3.org/2000/svg";

  let view = null;
  let explaining = false; // showing what the firewall rule is, before adding it
  let onPage = false;
  let asked = null; // the id of the question on screen
  let sent = 0; // numbers the requests, so a late answer cannot undo a newer one
  let taken = 0;
  let seconds = 0;
  let ticker = null;
  let listShown = "";

  async function call(command, args, button) {
    const mine = ++sent;
    $("ph-error").hidden = true;
    if (button) button.disabled = true;
    try {
      const next = await invoke(command, args);
      if (mine > taken) {
        taken = mine;
        apply(next);
      }
      return true;
    } catch (e) {
      $("ph-error").textContent = String(e);
      $("ph-error").hidden = false;
      return false;
    } finally {
      if (button) button.disabled = false;
    }
  }

  const refresh = (opened) => call("phones_state", { opened });

  function icon(paths) {
    const svg = document.createElementNS(SVG, "svg");
    for (const [name, value] of Object.entries({ viewBox: "0 0 24 24", width: "20", height: "20" })) {
      svg.setAttribute(name, value);
    }
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", paths);
    svg.append(path);
    return svg;
  }

  const PHONE = "M9.5 3h5A2.5 2.5 0 0 1 17 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-5A2.5 2.5 0 0 1 7 18.5v-13A2.5 2.5 0 0 1 9.5 3zM11 17.5h2";
  const TRASH = "M5 7h14M10 7V5h4v2M7 7l1 13h8l1-13";

  const day = (secs) =>
    new Date(secs * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });

  function row(phone) {
    const item = document.createElement("li");
    item.className = "fr ph-row";
    const tile = document.createElement("span");
    tile.className = "ph-icon";
    tile.append(icon(PHONE));
    const who = document.createElement("div");
    who.className = "ph-who";
    const name = document.createElement("span");
    name.className = "ph-name";
    name.textContent = phone.name;
    const about = document.createElement("small");
    about.textContent = "Paired " + day(phone.paired_at) + (phone.connected ? " \u00b7 Connected" : "");
    who.append(name, about);
    const right = document.createElement("div");
    right.className = "r";
    const remove = document.createElement("button");
    remove.type = "button";
    remove.className = "bt ph-remove";
    remove.setAttribute("aria-label", "Remove " + phone.name);
    remove.append(icon(TRASH), "Remove");
    remove.addEventListener("click", () => call("phones_remove", { id: phone.id }, remove));
    right.append(remove);
    item.append(tile, who, right);
    return item;
  }

  function renderList() {
    const wanted = JSON.stringify(view.phones);
    if (wanted === listShown) return;
    listShown = wanted;
    $("ph-list").replaceChildren(...view.phones.map(row));
    $("ph-list").hidden = !view.phones.length;
    $("ph-none").hidden = view.phones.length > 0;
  }

  function countdown() {
    $("ph-left").textContent = seconds === 1 ? "1 second left." : seconds + " seconds left.";
  }

  function stopTicker() {
    clearInterval(ticker);
    ticker = null;
  }

  function renderCard() {
    const code = view.code;
    // Without the rule, the explanation and its Allow button are always there.
    const asking = (explaining || view.rule_missing) && !code;
    $("ph-tile").classList.toggle("code", !!code);
    $("ph-idle").toggleAttribute("hidden", !!code);
    $("ph-qr").hidden = !code;
    if (code) $("ph-qr").src = code.picture;
    else $("ph-qr").removeAttribute("src");
    $("ph-explain").hidden = !asking;
    $("ph-left").hidden = !code;
    $("ph-show").hidden = !!code || asking;
    $("ph-allow").hidden = !asking;
    $("ph-new").hidden = !code;
    $("ph-cancel").hidden = !code && !explaining;
    stopTicker();
    if (code) {
      seconds = code.seconds;
      countdown();
      ticker = setInterval(() => {
        seconds -= 1;
        if (seconds > 0) return countdown();
        stopTicker();
        return refresh(false);
      }, 1000);
    }
  }

  function renderLights() {
    const lights = view.lights;
    $("ph-lights").hidden = !lights;
    if (!lights) return;
    for (const [id, value] of [["ph-effect", lights.effect], ["ph-color", lights.color]]) {
      if (document.activeElement !== $(id) && !$(id).dataset.typing) $(id).value = value;
    }
  }

  function renderQuestion() {
    const q = onPage ? view.question : null;
    $("ph-ask").hidden = !q;
    if (!q) {
      asked = null;
      return;
    }
    if (q.id === asked) return;
    asked = q.id;
    $("ph-ask-title").textContent = "Allow " + q.name + "?";
    // Enter pressed out of habit must not let a phone in.
    $("ph-deny").focus();
  }

  const reply = (allow, button) => call("phones_answer", { id: asked, allow }, button);

  // The code only works while it can be seen.
  function leave() {
    onPage = false;
    explaining = false;
    stopTicker();
    $("ph-ask").hidden = true;
    asked = null;
    call("phones_leave", {});
  }

  function apply(next) {
    view = next;
    if (view.need_rule) explaining = true;
    if (view.code) explaining = false;
    $("ph-key").hidden = !view.key_lost;
    $("ph-public").hidden = !view.public_network;
    $("ph-norule").hidden = !view.rule_missing;
    $("ph-rule").hidden = !view.rule_left;
    renderList();
    renderCard();
    renderLights();
    if (view.need_rule) $("ph-allow").focus();
    renderQuestion();
  }

  $("ph-show").addEventListener("click", () => call("phones_pair", {}, $("ph-show")));
  $("ph-new").addEventListener("click", () => call("phones_pair", {}, $("ph-new")));
  $("ph-allow").addEventListener("click", () => call("phones_allow", {}, $("ph-allow")));
  $("ph-cancel").addEventListener("click", () => {
    explaining = false;
    call("phones_cancel", {}, $("ph-cancel"));
  });
  $("ph-yes").addEventListener("click", () => reply(true, $("ph-yes")));
  $("ph-deny").addEventListener("click", () => reply(false, $("ph-deny")));
  document.addEventListener("keydown", (e) => {
    if ($("ph-ask").hidden) return;
    if (e.key === "Escape") {
      e.preventDefault();
      reply(false, $("ph-deny"));
    } else if (e.key === "Tab") {
      // Keep the focus inside the box.
      e.preventDefault();
      $(document.activeElement === $("ph-deny") ? "ph-yes" : "ph-deny").focus();
    }
  });
  $("ph-remove-rule").addEventListener("click", () => call("phones_remove_rule", {}, $("ph-remove-rule")));

  async function saveLights() {
    const saved = await call("phones_set_lights", { effect: $("ph-effect").value, color: $("ph-color").value });
    if (saved) {
      delete $("ph-effect").dataset.typing;
      delete $("ph-color").dataset.typing;
      renderLights();
    }
  }
  for (const id of ["ph-effect", "ph-color"]) {
    $(id).addEventListener("input", () => { $(id).dataset.typing = "1"; });
    $(id).addEventListener("change", saveLights);
    $(id).addEventListener("keydown", (e) => {
      if (e.key === "Enter") $(id).blur();
    });
  }

  document.querySelectorAll(".side button").forEach((b) => {
    b.addEventListener("click", () => {
      if (b.id === "nav-phones") {
        onPage = true;
        refresh(true);
      } else if (onPage) {
        leave();
      }
    });
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && onPage && view && (view.code || view.question)) call("phones_cancel", {});
  });
  listen("phones", () => {
    if (onPage) refresh(false);
  });
})();
