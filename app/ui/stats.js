"use strict";
// The page "Stats": a ring and the last minute for every part of this PC, as on the phone. This
// PC is read about once a second while the page can be seen, and not at all otherwise. Names of
// graphics cards and drives are only ever set with textContent.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const SVG = "http://www.w3.org/2000/svg";

  const EVERY = 1000; // from one reading to the next
  const RETRY = 2000;
  const STALE = 3000; // a reading that takes longer: what is shown is old
  const WINDOW = 60000;
  const JOINED = 5000; // readings further apart are not joined
  const ROOM = 128; // the most readings kept
  const KB = 1024;
  const MB = 1024 * KB;
  const GB = 1024 * MB;

  /* ---------- How hot a part is ---------- */

  const [NORMAL, HOT, VERY_HOT] = [0, 1, 2];
  const WORDS = ["", "Hot", "Very hot"];
  const HEAT_COLOR = ["acc", "warn", "bad"];
  const ROW = 3; // so many readings in a row to say so
  const SLACK = 3; // so many degrees less to take it back

  function heatWatch(hot, veryHot) {
    let level = NORMAL;
    let hotFor = 0;
    let veryHotFor = 0;
    let missing = 0;
    return {
      get level() { return level; },
      reset() {
        level = NORMAL;
        hotFor = veryHotFor = missing = 0;
      },
      add(celsius) {
        if (celsius == null) {
          hotFor = veryHotFor = 0;
          // One that is left out now and then does not make it cool.
          if (++missing >= ROW) level = NORMAL;
          return;
        }
        missing = 0;
        hotFor = celsius >= hot ? hotFor + 1 : 0;
        veryHotFor = celsius >= veryHot ? veryHotFor + 1 : 0;
        if (level === VERY_HOT && celsius <= veryHot - SLACK) level = HOT;
        if (level === HOT && celsius <= hot - SLACK) level = NORMAL;
        if (veryHotFor >= ROW) level = VERY_HOT;
        else if (hotFor >= ROW && level === NORMAL) level = HOT;
      },
    };
  }

  /* ---------- The last minute ---------- */

  // The readings with the time they came, oldest first: { at, anew, values }. `anew`: nothing is
  // known of the time before it, so the line starts there.
  let minute = [];
  let paused = true;
  const watches = new Map(); // by the name of the part

  const watchOf = (key) => {
    if (!watches.has(key)) watches.set(key, key === "cpu" ? heatWatch(85, 95) : heatWatch(83, 92));
    return watches.get(key);
  };

  function pause() {
    paused = true;
    for (const watch of watches.values()) watch.reset();
  }

  // Every card with a name of its own: two of the same kind are told apart by their order.
  function cardsOf(stats) {
    const all = stats.gpus && stats.gpus.length ? stats.gpus
      : stats.gpu_name != null || stats.gpu_percent != null || stats.gpu_celsius != null
        ? [{ name: stats.gpu_name || "", percent: stats.gpu_percent, celsius: stats.gpu_celsius }] : [];
    const seen = new Map();
    return all.map((card, i) => {
      const number = (seen.get(card.name) || 0) + 1;
      seen.set(card.name, number);
      return { ...card, key: "gpu " + number + " " + card.name,
        title: all.length > 1 ? "Graphics " + (i + 1) : "Graphics" };
    });
  }

  const usable = (usage) => (usage && usage.total > 0 ? usage : null);
  const percentOf = (usage) => Math.min(100, Math.round((usage.used * 100) / usage.total));

  function keep(now, stats, cards) {
    const memory = usable(stats.memory);
    const values = { cpu: stats.cpu_percent, "cpu heat": stats.cpu_celsius, down: stats.net_down, up: stats.net_up,
      memory: memory && (memory.used * 100) / memory.total };
    for (const card of cards) {
      values[card.key] = card.percent;
      values[card.key + " heat"] = card.celsius;
    }
    const last = minute.at(-1);
    minute.push({ at: now, anew: paused || !last || now - last.at > JOINED, values });
    paused = false;
    // The newest of those that are too old stays where the line comes from it.
    let old = minute.findIndex((r) => r.at >= now - WINDOW);
    if (old > 0 && !minute[old].anew) old -= 1;
    minute = minute.slice(Math.max(old, minute.length - ROOM));

    watchOf("cpu").add(stats.cpu_celsius);
    for (const card of cards) watchOf(card.key);
    for (const [key, watch] of watches) {
      if (key !== "cpu") watch.add(cards.find((c) => c.key === key)?.celsius);
      if (key !== "cpu" && !minute.some((r) => key in r.values)) watches.delete(key);
    }
  }

  function most(key) {
    let top = null;
    for (const { values } of minute) if (values[key] != null && (top === null || values[key] > top)) top = values[key];
    return top;
  }

  // The pieces of a line, as [x, value] with x from 0, a minute ago, to 100, now. What this PC
  // could not tell, and a pause, are between two pieces.
  function pieces(key) {
    const end = minute.at(-1).at;
    const from = end - WINDOW;
    const all = [];
    minute.forEach((reading, i) => {
      const value = reading.values[key];
      if (value == null || reading.at < from) return;
      const before = minute[i - 1];
      const joined = !reading.anew && before && before.values[key] != null;
      const x = ((reading.at - from) / WINDOW) * 100;
      if (!joined) all.push([]);
      else if (before.at < from) {
        // Where the way from the one before crosses the edge.
        const part = (from - before.at) / (reading.at - before.at);
        all.push([[0, before.values[key] + (value - before.values[key]) * part]]);
      }
      all.at(-1).push([x, value]);
    });
    return all;
  }

  /* ---------- Words ---------- */

  function gigabytes(bytes) {
    const value = bytes / GB;
    return value.toFixed(value < 100 ? 1 : 0).replace(/\.0$/, "");
  }
  const amount = (usage) => gigabytes(usage.used) + " of " + gigabytes(usage.total) + " GB";
  const speed = (bytes) => (bytes < MB / 10 ? Math.round(bytes / KB) + " KB/s" : (bytes / MB).toFixed(1) + " MB/s");

  function uptime(seconds) {
    const minutes = Math.floor(seconds / 60);
    const hours = Math.floor(minutes / 60);
    const days = Math.floor(hours / 24);
    return days ? days + " d " + (hours % 24) + " h" : hours ? hours + " h " + (minutes % 60) + " min" : minutes + " min";
  }

  const joined = (...parts) => {
    const text = parts.filter(Boolean).join(" \u00b7 ");
    return text && text[0].toUpperCase() + text.slice(1);
  };
  const atMost = (parts) => (parts.length ? "Last minute, at most " + parts.join(", ") : "");

  // The top of the network's graph in MB/s: 1, 2, 5, 10... so that a little noise stays little.
  function networkTop(bytes) {
    for (let step = 1; ; step *= 10) for (const n of [1, 2, 5]) if (bytes <= n * step * MB) return n * step;
  }

  /* ---------- What a card is made of ---------- */

  function make(tag, className, ...inside) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    node.append(...inside);
    return node;
  }

  function draw(tag, attributes, ...inside) {
    const node = document.createElementNS(SVG, tag);
    for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
    node.append(...inside);
    return node;
  }

  // Only what changed is touched.
  const say = (node, text) => {
    if (node.textContent !== text) node.textContent = text;
    node.hidden = !text;
  };

  let graphs = 0;

  // One graph: a line for each of `keys`, drawn anew only by `show`.
  function graph(count) {
    const svg = draw("svg", { viewBox: "0 0 100 100", preserveAspectRatio: "none", "aria-hidden": "true" });
    const node = make("div", "graph", svg);
    node.setAttribute("role", "img");
    const curves = Array.from({ length: count }, () => {
      const id = "g" + graphs++;
      const area = draw("path", { class: "area", fill: "url(#" + id + ")" });
      const line = draw("path", { class: "line", "vector-effect": "non-scaling-stroke" });
      const shade = draw("linearGradient", { id, x1: 0, y1: 0, x2: 0, y2: 1 },
        draw("stop", { offset: 0, "stop-opacity": 0.34 }), draw("stop", { offset: 1, "stop-opacity": 0 }));
      const g = draw("g", {}, draw("defs", {}, shade), area, line);
      const dot = make("i");
      svg.append(g);
      node.append(dot);
      return { g, area, line, dot };
    });
    const y = (value, top) => (96 - Math.min(1, value / top) * 92).toFixed(2);
    return {
      node,
      show(lines, top, label) {
        node.setAttribute("aria-label", label || "Last minute");
        curves.forEach(({ g, area, line, dot }, i) => {
          const { key, color } = lines[i];
          g.setAttribute("class", "c-" + color);
          const drawn = pieces(key).map((piece) => piece.map(([x, value]) => x.toFixed(2) + " " + y(value, top)));
          // One alone is a dot.
          line.setAttribute("d", drawn.map((p) => "M" + p.join("L") + (p.length > 1 ? "" : "L" + p[0])).join(""));
          area.setAttribute("d", drawn.map((p) =>
            "M" + p[0].split(" ")[0] + " 100L" + p.join("L") + "L" + p.at(-1).split(" ")[0] + " 100z").join(""));
          const now = minute.at(-1).values[key];
          dot.hidden = now == null;
          dot.className = "c-" + color;
          if (now != null) dot.style.top = y(now, top) + "%";
        });
      },
    };
  }

  // Every card is a group with its title as its name.
  let titles = 0;
  function card(className, title, ...inside) {
    const node = make("div", "sc" + className, ...inside);
    title.id = "st-t" + titles++;
    node.setAttribute("role", "group");
    node.setAttribute("aria-labelledby", title.id);
    return node;
  }

  // Processor, graphics and memory: ring, graph and a line of words.
  function partCard() {
    const now = draw("circle", { class: "now", cx: 50, cy: 50, r: 42, pathLength: 100 });
    const all = draw("circle", { class: "all", cx: 50, cy: 50, r: 42, pathLength: 100, "stroke-dasharray": "75 100" });
    const number = make("b");
    const ring = make("div", "ring", draw("svg", { viewBox: "0 0 100 100", "aria-hidden": "true" },
      draw("g", { transform: "rotate(135 50 50)" }, all, now)), number);
    const [title, badge, name, detail] = [make("h2"), make("span"), make("div", "name"), make("div", "detail")];
    const lines = graph(1);
    return {
      node: card(" part", title, ring,
        make("div", "beside", make("div", "ends", title, badge), name, lines.node, detail)),
      show(p) {
        const color = HEAT_COLOR[p.level];
        say(title, p.title);
        say(number, p.percent == null ? "\u2014" : p.percent + "%");
        ring.className = "ring c-" + color;
        now.setAttribute("stroke-dasharray", (0.75 * (p.percent || 0)).toFixed(2) + " 100");
        now.toggleAttribute("hidden", !p.percent);
        badge.className = "badge c-" + color;
        say(badge, p.level ? WORDS[p.level] + (p.celsius == null ? "" : ", " + p.celsius + " \u00b0C") : "");
        say(name, p.name || "");
        say(detail, p.detail);
        const top = most(p.key);
        lines.show([{ key: p.key, color }], 100, atMost(top == null ? [] : [Math.round(top) + "%"]));
      },
    };
  }

  // Temperature and network: a line for each entry, and what it stands for.
  function linesCard(count) {
    const [title, scale, legend] = [make("h2"), make("span"), make("div", "legend")];
    const lines = graph(count);
    const entries = Array.from({ length: count }, () => {
      const [dot, text] = [make("i"), make("b")];
      legend.append(make("span", "", dot, text));
      return { dot, text };
    });
    return {
      node: card("", title, make("div", "", make("div", "ends", title, scale), legend), lines.node),
      show(p) {
        say(title, p.title);
        say(scale, p.scale || "");
        entries.forEach(({ dot, text }, i) => {
          dot.className = "c-" + p.lines[i].color;
          say(text, p.lines[i].text);
        });
        lines.show(p.lines, p.top, p.label);
      },
    };
  }

  function disksCard(count) {
    const title = make("h2");
    const rows = Array.from({ length: count }, () => {
      const [name, space, full] = [make("b"), make("span"), make("i")];
      return { name, space, full, node: make("div", "disk", make("div", "ends", name, space), make("div", "sbar", full)) };
    });
    return {
      node: card("", title, make("div", "", title, ...rows.map((r) => r.node))),
      show(p) {
        say(title, p.title);
        rows.forEach((row, i) => {
          const { name, space } = p.disks[i];
          say(row.name, name);
          say(row.space, space ? amount(space) + " used" : "Space not available");
          row.full.style.width = (space ? percentOf(space) : 0) + "%";
        });
      },
    };
  }

  /* ---------- What is shown ---------- */

  // The cards for a reading: { id, make, ...what its `show` takes }. What this PC cannot tell is
  // left out or said to be not available, never shown as zero.
  function cardsFor(stats, cards) {
    const all = [];
    const cool = (level, celsius) =>
      (level ? "" : celsius == null ? "temperature not available" : celsius + " \u00b0C");
    const hot = watchOf("cpu").level;
    const clock = stats.cpu_mhz && (stats.cpu_mhz / 1000).toFixed(1) + " GHz";
    all.push({ id: "cpu", make: partCard, key: "cpu", title: "Processor", percent: stats.cpu_percent, level: hot,
      celsius: stats.cpu_celsius, detail: joined(clock, cool(hot, stats.cpu_celsius)) });
    for (const gpu of cards) {
      const { level } = watchOf(gpu.key);
      const memory = usable(gpu.memory);
      all.push({ id: gpu.key, make: partCard, key: gpu.key, title: gpu.title, percent: gpu.percent, level,
        celsius: gpu.celsius, name: cards.length > 1 ? gpu.name : "",
        detail: joined(cool(level, gpu.celsius), memory ? amount(memory) : "memory not available") });
    }
    const memory = usable(stats.memory);
    if (memory) {
      all.push({ id: "memory", make: partCard, key: "memory", title: "Memory", percent: percentOf(memory), level: NORMAL,
        detail: amount(memory) + " used" });
    }

    // A part with a temperature now or in the last minute.
    const heats = [{ title: "CPU", key: "cpu heat", celsius: stats.cpu_celsius, color: "ic" },
      ...cards.map((gpu) => ({ title: gpu.title, key: gpu.key + " heat", celsius: gpu.celsius }))]
      .filter((heat) => most(heat.key) !== null);
    if (heats.length) {
      let other = 0;
      const lines = heats.map((heat) => ({ key: heat.key, color: heat.color || ["acc", "mu", "ok"][other++ % 3],
        // "Graphics 2 58 °C" would be two numbers in a row.
        text: heat.title + (/\d$/.test(heat.title) ? ": " : " ") + (heat.celsius == null ? "\u2014" : heat.celsius + " \u00b0C") }));
      all.push({ id: "heat " + lines.length, make: () => linesCard(lines.length), title: "Temperature", lines,
        top: Math.max(100, ...heats.map((heat) => most(heat.key))),
        label: atMost(heats.map((heat) => heat.title + " " + most(heat.key) + " \u00b0C")) });
    }

    const ways = [["down", "\u2193 ", "ic", stats.net_down], ["up", "\u2191 ", "acc", stats.net_up]]
      .filter(([key]) => most(key) !== null);
    if (ways.length) {
      const top = networkTop(Math.max(...ways.map(([key]) => most(key))));
      all.push({ id: "net " + ways.length, make: () => linesCard(ways.length), title: "Network",
        lines: ways.map(([key, arrow, color, now]) => ({ key, color, text: arrow + (now == null ? "\u2014" : speed(now)) })),
        // The least it goes to needs no words.
        top: top * MB, scale: top > 1 ? "up to " + top + " MB/s" : "",
        label: atMost(ways.map(([key]) => speed(most(key)) + " " + key)) });
    }

    const disks = stats.disks && stats.disks.length ? stats.disks.map((d) => ({ name: d.name, space: usable(d.space) }))
      : usable(stats.disk) ? [{ name: stats.disk_name || "Windows", space: stats.disk }] : [];
    if (disks.length) {
      all.push({ id: "disks " + disks.length, make: () => disksCard(disks.length), disks,
        title: disks.length > 1 ? "Disks" : "Disk" });
    }
    return all;
  }

  const kept = new Map(); // the cards on the page, by id
  let fresh = false;
  let failed = false;
  let readAt = null;

  function showCards(stats, cards) {
    const all = cardsFor(stats, cards);
    const ids = all.map((c) => c.id);
    if (ids.join("\n") !== [...kept.keys()].join("\n")) {
      const next = all.map((c) => [c.id, kept.get(c.id) || c.make()]);
      kept.clear();
      for (const [id, one] of next) kept.set(id, one);
      $("st-grid").replaceChildren(...next.map(([, one]) => one.node));
    }
    for (const one of all) kept.get(one.id).show(one);
    $("st-uptime").textContent = stats.uptime_secs == null ? "" : " Uptime " + uptime(stats.uptime_secs) + ".";
  }

  function showState() {
    $("st-live").hidden = !readAt;
    $("st-dot").className = "dot " + (fresh ? "ok" : "warn");
    say($("st-live-text"), fresh ? "Live"
      : readAt ? "Old, from " + readAt.toLocaleTimeString("en-GB") : "");
    say($("st-word"), failed && !fresh ? "Could not read this PC." : readAt ? "" : "Reading\u2026");
    $("st-grid").classList.toggle("old", !fresh);
  }

  /* ---------- Reading, only while somebody can see it ---------- */

  let on = false;
  let busy = false; // one at a time: the next waits for the answer
  let timer = 0;
  let backs = 0; // how often the window came back

  const seen = () => !$("page-stats").hidden && !document.hidden;

  function update() {
    if (seen() === on) return;
    if (on) stop();
    else start();
  }

  function start() {
    on = true;
    showState();
    if (!busy) read();
  }

  function stop() {
    on = false;
    clearTimeout(timer);
    pause();
    // Whatever stays on the page from here on is old.
    fresh = false;
    showState();
  }

  async function read() {
    busy = true;
    const began = performance.now();
    const before = backs;
    const late = setTimeout(() => {
      fresh = false;
      showState();
    }, STALE);
    let look = null;
    try {
      look = await invoke("pc_stats");
    } catch {
      // Said below.
    }
    clearTimeout(late);
    busy = false;
    if (!on) return;
    // The window is minimized, and the web view did not say so. "stats-look" says when it is back;
    // it may have said so while this answer was on its way.
    if (look && !look.seen) {
      stop();
      if (backs !== before) update();
      return;
    }
    if (look && look.stats) {
      const cards = cardsOf(look.stats);
      keep(performance.now(), look.stats, cards);
      [fresh, failed, readAt] = [true, false, new Date()];
      showCards(look.stats, cards);
    } else {
      pause();
      [fresh, failed] = [false, true];
    }
    showState();
    timer = setTimeout(read, fresh ? Math.max(EVERY / 4, EVERY - (performance.now() - began)) : RETRY);
  }

  // However the page is chosen or left.
  new MutationObserver(update).observe($("page-stats"), { attributes: true, attributeFilter: ["hidden"] });
  document.addEventListener("visibilitychange", update);
  listen("stats-look", () => {
    backs += 1;
    update();
  });
  update();
})();
