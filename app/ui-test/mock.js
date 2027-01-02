// A stand-in for window.__TAURI__, so the pages run in a plain browser. Not part of
// the app. Every command is recorded in window.__mock.calls.
(() => {
  "use strict";
  const config = window.__MOCK_CONFIG || {};
  const MIN = 60000;
  const HOUR = 60 * MIN;
  const DAY = 24 * HOUR;
  const now = Date.now();
  let next = 0;
  const newId = () => (++next).toString(16).padStart(32, "0");

  function thumbnail() {
    const c = document.createElement("canvas");
    c.width = c.height = 88;
    const g = c.getContext("2d");
    const fill = g.createLinearGradient(0, 0, 88, 88);
    fill.addColorStop(0, "#6C63D8");
    fill.addColorStop(1, "#2A9FC0");
    g.fillStyle = fill;
    g.fillRect(0, 0, 88, 88);
    return c.toDataURL("image/png");
  }

  const item = (o) => Object.assign({
    id: newId(), kind: "text", private: false, saved: false, title: null, text: "", copied_ms: now,
    width: 0, height: 0, file_count: 0, file_bytes: 0, size: 100, thumb: null,
    from_phone: false, from: null, away: false, transfer: null,
  }, o);

  function sample() {
    return [
      item({ text: "github.com/entropy63/reward-routine-automator/releases/tag/oreo-v8.2.0", copied_ms: now - 2 * MIN }),
      item({ text: "K7#mQ2-vLp9x", private: true, copied_ms: now - 14 * MIN }),
      item({ kind: "photo", width: 2560, height: 1440, size: 1258291, thumb: thumbnail(), copied_ms: now - HOUR }),
      item({ kind: "file", text: "invoice-december.pdf", file_count: 1, file_bytes: 219136, copied_ms: now - 2 * HOUR }),
      item({ kind: "video", text: "clip-0412.mp4", file_count: 1, file_bytes: 14680064, copied_ms: now - DAY }),
      item({ text: "Meeting moved to Thursday, 15:30. Bring the signed copy of the lease.", copied_ms: now - DAY - HOUR }),
    ];
  }

  function savedSample() {
    return [
      ["Home address", "Flat 12, Al Olaya Street, Riyadh"],
      ["Email signature", "Best regards, Sam"],
      ["IBAN", "SA03 8000 0000 6080 1016 7519"],
      ["Wi-Fi name", "Home-5G"],
    ].map(([title, text]) => item({ title, text, saved: true, copied_ms: now - DAY }));
  }

  let history = sample();
  let saved = savedSample();
  if (config.scenario === "empty" || config.scenario === "locked") {
    history = [];
    saved = [];
  }
  if (config.scenario === "big") {
    history = Array.from({ length: 5000 }, (_, i) =>
      item({ text: "Item number " + (i + 1) + " with a line of ordinary text in it", copied_ms: now - i * MIN }));
  }
  if (config.history) history = config.history.map(item);

  const clipboard = {
    mask_private: config.mask !== false, text_days: 30, photo_days: 7, video_days: 7, file_days: 7, max_mb: 2048,
    shortcut: { win: true, ctrl: false, alt: true, shift: false, key: 86 }, use_win_v: false,
    sync: true, phone_clipboard: true,
  };
  const settings = {
    version: 1, start_with_windows: true, theme: config.theme || "system",
    audio: { phone: { id: "p1", name: "Galaxy S23 Ultra" }, auto_connect: true, paused: false },
    clipboard, claude: { on: false, power: false, clipboard: false, ...config.claude },
  };
  const info = {
    count: 128, bytes: 47185920, shortcut_label: "Win+Alt+V", shortcut_error: null, winv_waiting: false,
    problem: config.problem || (config.scenario === "locked" ? "locked" : null),
    old_until: config.oldUntil || null, old_waits: false, after_until: config.afterUntil || null,
  };
  // The phone, as clip_list tells it. No phone paired unless a test says so.
  const phone = Object.assign({ paired: false, connected: false }, config.sync);
  if (config.sync && config.sync.on !== undefined) clipboard.sync = config.sync.on;
  if (config.winvWaiting) {
    clipboard.use_win_v = true;
    info.winv_waiting = true;
  }

  const copy = (v) => JSON.parse(JSON.stringify(v));
  const state = () => copy({
    settings, clipboard: info, version: "0.2.0",
    status: { kind: "connected", text: "Connected", hint: null, attempt: 0, last_failure: null },
  });

  const listeners = {};
  // The phone's media sound; `null` for a phone that cannot be controlled.
  let sound = config.sound ? { id: "p1", name: "Galaxy S23 Ultra", connected: true, volume: 40, muted: false, playing: true,
    ...config.sound } : null;
  const mock = {
    calls: [],
    fail: {}, // command -> message to throw
    delay: config.delay || 0,
    slow: {}, // command -> how long its next replies take, one by one
    sending: null, // the file being sent from the phone controls
    devices: config.devices || null, // the paired ones, as { id, name, connected }
    chosen: null, // the one picked in the phone controls
    playing: config.playing || null, // the id of the one that plays
    song: config.song || null, // what the phone shown says it plays
    pictures: config.pictures || {}, // the PC has these, by id
    emit(name, payload) {
      (listeners[name] || []).forEach((f) => f({ event: name, payload }));
    },
    phone,
    get history() { return history; },
    add(o, top = true) {
      const added = item(o);
      if (top) history.unshift(added);
      else history.push(added);
      return added.id;
    },
    state,
    named: (cmd) => mock.calls.filter((c) => c.cmd === cmd),
    // What the phone reports next.
    setSound(next) {
      sound = next && { ...sound, ...next };
    },
  };
  window.__mock = mock;

  // What the page "Stats" gets. A test changes `mock.look`, or gives a function for a new one each time.
  const GB = 1024 ** 3;
  const usage = (used, total) => ({ used: used * GB, total: total * GB });
  const card = { name: "NVIDIA GeForce RTX 4070", percent: 41, celsius: 58, memory: usage(3, 12) };
  mock.calm = {
    cpu_percent: 12, cpu_mhz: 3800, cpu_celsius: 46, memory: usage(12, 32),
    gpu_name: card.name, gpu_percent: card.percent, gpu_celsius: card.celsius,
    disk: usage(305, 500), disk_name: "C:", net_down: 2202010, net_up: 314573, uptime_secs: 18720,
    gpus: [card],
    disks: [{ name: "C:", space: usage(305, 500), active_percent: 7, read: 1153434, write: 39936 },
      { name: "D:", space: usage(1700, 1863), active_percent: 0, read: 0, write: 0 }],
  };
  mock.look = { seen: true, stats: { ...mock.calm, ...config.stats } };

  // What the page "Claude" shows below its switches.
  const EXE = "C:\\Users\\My Name\\AppData\\Local\\Tether\\tether.exe";
  const claude = {
    timer: config.claudeTimer || null,
    lines: config.claudeLines || [],
    code: 'claude mcp add --scope user tether "--" "' + EXE + '" --mcp',
    desktop: JSON.stringify({ mcpServers: { tether: { command: EXE, args: ["--mcp"] } } }, null, 2),
    failed: !!config.claudeFailed,
  };
  mock.claude = claude;

  function row(it, tab) {
    const masked = it.private && clipboard.mask_private;
    const days = { text: clipboard.text_days, photo: clipboard.photo_days, video: clipboard.video_days,
      file: clipboard.file_days }[it.kind];
    return {
      id: it.id, kind: it.kind, private: it.private, masked, saved: it.saved, title: it.title,
      preview: masked ? "" : it.text.replace(/\s+/g, " ").slice(0, 300), copied_ms: it.copied_ms,
      width: it.width, height: it.height, file_count: it.file_count, file_bytes: it.file_bytes, size: it.size,
      thumb: it.thumb, from_phone: it.from_phone, from: it.from, away: it.away, transfer: it.transfer && { ...it.transfer },
      home: it.home ?? null, home_there: !!it.home_there,
      days_left: tab === "saved" || !days ? null : Math.max(0, days - Math.floor((now - it.copied_ms) / DAY) - 1),
    };
  }

  const find = (id) => history.find((x) => x.id === id) || saved.find((x) => x.id === id);

  mock.find = find;

  const sizeOf = (it) => (it.file_count ? it.file_bytes : it.size);

  const commands = {
    reconnect_now: () => null,
    // With `config.devices` the one asked for, else the one chosen, else the first.
    tray_state({ id } = {}) {
      const all = mock.devices || [{ id: "p1", name: phone.paired ? settings.audio.phone.name : "", connected: phone.connected }];
      const several = all.length > 1;
      const d = all.find((o) => o.id === id) || all.find((o) => o.id === mock.chosen) || all[0];
      return copy({ paired: phone.paired, connected: d.connected, id: d.id, name: d.name,
      battery: config.battery ?? null, charging: false,
      media: d.connected && sound && sound.connected ? { volume: sound.volume, muted: sound.muted, playing: sound.playing } : null,
      devices: several ? all : [],
      playing: (several && mock.playing !== d.id && all.find((o) => o.id === mock.playing)) || null,
      audio: { chosen: !!settings.audio.phone, paused: settings.audio.paused,
        can_reconnect: !!settings.audio.phone && !settings.audio.paused,
        text: settings.audio.paused ? "Paused" : "Connected",
        device: several ? settings.audio.phone.name : null },
      sync: clipboard.sync, send: mock.sending, song: (d.connected && mock.song) || null });
    },
    tray_picture: ({ picture }) => mock.pictures[picture] || null,
    tray_choose({ id }) {
      mock.chosen = id;
      return null;
    },
    tray_settings: () => null,
    tray_fit: () => null,
    tray_history: () => null,
    tray_send_file() {
      if (mock.devices && mock.devices.length > 1) return "choose";
      if (config.oldPhone) return "transfer";
      mock.sending = { name: "holiday.jpg", done: 0, total: 1000, state: "waiting" };
      return "sending";
    },
    tray_send_to({ id }) {
      if (id === null) return null;
      if (config.oldPhone) return "transfer";
      const to = mock.devices.find((d) => d.id === id);
      mock.sending = { name: "holiday.jpg", done: 0, total: 1000, state: "waiting", to: to.name, there: to.connected };
      return "sending";
    },
    tray_stop_send() {
      mock.sending = mock.sending && ["waiting", "moving"].includes(mock.sending.state)
        ? { ...mock.sending, state: "cancelled" } : null;
      return null;
    },
    phone_sound: () => copy(sound),
    phone_sound_do: () => !!(sound && sound.connected),
    clip_list({ tab, query, offset, limit }) {
      const needle = query.toLowerCase();
      const all = (tab === "saved" ? saved : history).filter((x) =>
        !needle || (x.text + "\n" + (x.title || "")).toLowerCase().includes(needle));
      return { items: all.slice(offset, offset + limit).map((x) => row(x, tab)), total: all.length,
        problem: info.problem,
        sync: { on: clipboard.sync, paired: phone.paired, connected: clipboard.sync && phone.connected,
          names: clipboard.sync && phone.connected ? phone.names || [settings.audio.phone.name] : [],
          several: !!phone.several } };
    },
    clip_transfer({ id }) {
      const it = find(id);
      it.transfer = { state: "waiting", done: 0, total: sizeOf(it) };
      return null;
    },
    clip_cancel_transfer({ id }) {
      find(id).transfer = null;
      return null;
    },
    clip_reveal: ({ id }) => find(id).text,
    clip_paste: () => null,
    clip_pin({ id }) {
      const it = find(id);
      it.saved = true;
      saved.unshift(it);
      return null;
    },
    clip_remove({ id, tab }) {
      if (tab === "saved") saved = saved.filter((x) => x.id !== id);
      else history = history.filter((x) => x.id !== id);
      return null;
    },
    clip_add_saved({ title, text }) {
      saved.unshift(item({ title: title || null, text, saved: true, copied_ms: Date.now() }));
      return null;
    },
    clip_save_image: () => "C:\\Users\\Sam\\Pictures\\Tether\\clipboard-2026-12-24-1312.png",
    clip_start_fresh() {
      info.problem = null;
      return null;
    },
    clip_delete_old({ after }) {
      info[after ? "after_until" : "old_until"] = null;
      return state();
    },
    clip_go_back() {
      if (config.backWaits) {
        Object.assign(info, { old_until: null, old_waits: true, problem: "failed" });
        mock.emit("state", state());
        throw "Close and start Tether to finish.";
      }
      info.after_until = info.old_until;
      return state();
    },
    popup_hide: () => null,
    popup_ready: () => null,
    popup_enter: () => null,
    get_state: state,
    window_ready: () => null,
    list_phones: () => [{ id: "p1", name: "Galaxy S23 Ultra" }],
    set_option({ name, value }) {
      if (name === "start_with_windows") settings.start_with_windows = value;
      else settings.audio[name] = value;
      return state();
    },
    // Dark and Light reach the page through the window itself, which a test plays with
    // emulateMedia; Black through this call into every open page.
    set_theme({ theme }) {
      settings.theme = theme;
      window.setBlack(theme === "black");
      return state();
    },
    claude_state: () => copy(claude),
    pc_stats: () => copy(typeof mock.look === "function" ? mock.look() : mock.look),
    cancel_claude_timer({ number }) {
      if (!claude.timer || claude.timer.number !== number) return;
      claude.timer = null;
      claude.lines.unshift({ words: "You cancelled Claude's timer", at: Date.now() });
      mock.emit("claude", {});
    },
    set_claude({ name, value }) {
      settings.claude[name] = value;
      return state();
    },
    set_clipboard_option({ name, value }) {
      clipboard[name] = value;
      return state();
    },
    set_shortcut({ shortcut }) {
      clipboard.shortcut = shortcut;
      const key = shortcut.key >= 112 ? "F" + (shortcut.key - 111) : String.fromCharCode(shortcut.key);
      info.shortcut_label = [shortcut.win && "Win", shortcut.ctrl && "Ctrl", shortcut.alt && "Alt",
        shortcut.shift && "Shift", key].filter(Boolean).join("+");
      return state();
    },
    set_win_v({ on }) {
      clipboard.use_win_v = on;
      info.winv_waiting = on;
      if (!on) info.shortcut_label = "Win+Alt+V";
      return state();
    },
    restart_explorer() {
      info.winv_waiting = false;
      if (clipboard.use_win_v) info.shortcut_label = "Win+V";
      return state();
    },
  };

  window.__TAURI__ = {
    core: {
      async invoke(cmd, args) {
        mock.calls.push({ cmd, args: args === undefined ? undefined : copy(args), at: performance.now() });
        if (mock.delay && cmd === "clip_list") await new Promise((r) => setTimeout(r, mock.delay));
        const wait = mock.slow[cmd]?.shift();
        if (wait) await new Promise((r) => setTimeout(r, wait));
        if (mock.fail[cmd]) throw mock.fail[cmd];
        if (!commands[cmd]) throw "Unknown command " + cmd;
        return commands[cmd](args || {});
      },
    },
    event: {
      async listen(name, f) {
        (listeners[name] = listeners[name] || []).push(f);
        return () => {};
      },
    },
    window: { getCurrentWindow: () => ({ minimize() {}, close() {} }) },
  };
})();
