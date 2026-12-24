// Stands in for Tauri in a plain browser: get_snapshot, events, set_mode.
(function () {
  const lines = [];
  for (let i = 0; i < 40; i++) lines.push({ key: `t:${i}`, role: i % 2 ? "muse" : "you", text: `テストのメッセージ ${i}。`.repeat(3), status: i % 2 ? "done" : "sent", at: i, mine: true });
  const SNAP = {
    backend: "running", state: { connection: "connected", caption: "", image_revision: 0 }, activity: "", messages: lines, image: null,
    geometry: { notch_width: 220, notch_height: 38, has_notch: true }, dev: { force: null, bench: null }, hotkey: "Control+Alt+M", hotkey_ok: true,
    mode: "collapsed", lang: location.hash.includes("en") ? "en-US" : "ja-JP", setup: { phase: "none", has_token: true, gadget_name: null, error: null, advertisement: null, started_at: 0 }, settings: { official_app_data: false }, settle_ms: { open: 450, close: 450 },
    shapes: { collapsed: { w: 308, h: 38, radius: 12, ear: 8 }, peek: { w: 480, h: 96, radius: 20, ear: 14 }, expanded: { w: 520, h: 500, radius: 32, ear: 14 } },
  };
  let cb = 0;
  const handlers = {};
  const calls = [];
  let mode = SNAP.mode;
  window.__mock = {
    snap: SNAP,
    calls,
    emit(event, payload) {
      if (event === "notch://mode") mode = payload;
      for (const id of handlers[event] || []) window[`_${id}`]?.({ event, id: 0, payload });
    },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) { const id = ++cb; window[`_${id}`] = fn; return id; },
    unregisterCallback() {},
    invoke: async (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === "get_snapshot") return SNAP;
      if (cmd === "plugin:event|listen") { (handlers[args.event] ||= []).push(args.handler); return args.handler; }
      // As set_mode_now in Rust: asking for the mode it is already in sends no event.
      if (cmd === "set_mode") {
        if (args.mode !== mode) { mode = args.mode; setTimeout(() => window.__mock.emit("notch://mode", args.mode), 0); }
        return null;
      }
      return null;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
})();
