import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Message = {
  key: string;
  role: "you" | "muse";
  text: string;
  status: string;
  at: number;
  mine?: boolean | null;
  channel?: string | null;
};

type Snapshot = {
  backend: string;
  state: Record<string, unknown> & { connection?: string; caption?: string; image_revision?: number };
  activity: string;
  messages: Message[];
  image: string | null;
  geometry?: { notch_width: number; notch_height: number; has_notch: boolean };
  dev?: { force?: string | null; bench?: string | null; render?: string | null };
  hotkey?: string;
  hotkey_ok?: boolean;
};

type Mode = "collapsed" | "peek" | "expanded";

const island = document.getElementById("island") as HTMLDivElement;
const thread = island.querySelector(".thread") as HTMLDivElement;
const peekText = island.querySelector(".peek-text") as HTMLParagraphElement;
const statusText = island.querySelector(".status-text") as HTMLSpanElement;
const avatarImg = island.querySelector(".avatar img") as HTMLImageElement;
const form = island.querySelector(".composer") as HTMLFormElement;
const input = form.querySelector("input") as HTMLInputElement;
const hotkeyChip = form.querySelector(".hotkey") as HTMLElement;

const EAR_COLLAPSED = 8;
const EAR_OPEN = 14;
const PEEK_MS = 6500;
const COLLAPSE_DELAY_MS = 450;
const HOVER_OPEN_DELAY_MS = 90;

/** Set in bench mode: never make the panel key, so measuring cannot take focus. */
let benchMode = false;
let notchW = 220;
let notchH = 38;
let mode: Mode = "collapsed";
let forced: Mode | null = null;
let hovering = false;
let isKey = false;
let snapshot: Snapshot | null = null;
let lastSeenReply = "";
let lastCaption: string | null = null;
let lastImage: string | null = null;
let peekTimer = 0;
let collapseTimer = 0;
let hoverTimer = 0;
let frameTimer = 0;

/** Spring curve as a CSS linear() easing (WebKit supports linear() since Safari 17.2). */
function springEasing(stiffness = 260, damping = 22, mass = 1, samples = 40): { easing: string; ms: number } {
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  const wd = w0 * Math.sqrt(Math.max(1 - zeta * zeta, 0.0001));
  const at = (t: number) => 1 - Math.exp(-zeta * w0 * t) * (Math.cos(wd * t) + ((zeta * w0) / wd) * Math.sin(wd * t));
  let end = 0.1;
  while (end < 2 && Math.abs(1 - at(end)) > 0.002) end += 0.02;
  const points = Array.from({ length: samples + 1 }, (_, i) => at((end * i) / samples).toFixed(4));
  points[points.length - 1] = "1";
  return { easing: `linear(${points.join(", ")})`, ms: Math.round(end * 1000) };
}

const spring = springEasing();
document.documentElement.style.setProperty("--spring", spring.easing);
document.documentElement.style.setProperty("--spring-duration", `${spring.ms}ms`);

function sizeFor(m: Mode): { w: number; h: number; ear: number } {
  switch (m) {
    case "collapsed":
      return { w: notchW + 2 * 44, h: notchH, ear: EAR_COLLAPSED };
    case "peek":
      return { w: notchW + 2 * 130, h: notchH + 58, ear: EAR_OPEN };
    case "expanded":
      return { w: Math.max(520, notchW + 2 * 150), h: 500, ear: EAR_OPEN };
  }
}

// Not written in bench mode: the log is for reading the user's own hover and key use.
const uiEvent = (name: string) => {
  if (!benchMode) void invoke("ui_event", { name }).catch(() => {});
};

function setMode(next: Mode) {
  if (forced) next = forced;
  if (next === mode && island.classList.contains(next)) return;
  uiEvent(`mode:${next}`);
  const prev = sizeFor(mode);
  const size = sizeFor(next);
  mode = next;
  const frameW = size.w + 2 * size.ear;
  const growing = size.w >= prev.w && size.h >= prev.h;
  window.clearTimeout(frameTimer);
  const apply = () => {
    lastApplyAt = performance.now();
    island.classList.remove("collapsed", "peek", "expanded");
    island.classList.add(next);
    const root = document.documentElement.style;
    root.setProperty("--island-w", `${size.w}px`);
    root.setProperty("--island-h", `${size.h}px`);
    root.setProperty("--ear", `${size.ear}px`);
  };
  if (growing) {
    // Grow the window first so the spring has room to overshoot.
    void invoke("set_frame", { width: frameW, height: size.h + 24 }).then(() => requestAnimationFrame(apply));
  } else {
    apply();
    // Shrink the window after the animation so nothing is clipped mid-spring.
    frameTimer = window.setTimeout(() => {
      if (mode === next) void invoke("set_frame", { width: frameW, height: size.h + (next === "collapsed" ? 0 : 24) });
    }, spring.ms + 40);
  }
  if (next === "expanded") {
    setUnread(false);
    window.clearTimeout(peekTimer);
    requestAnimationFrame(() => (thread.scrollTop = thread.scrollHeight));
  }
}

export let lastApplyAt = 0;

function open(focus: boolean) {
  window.clearTimeout(collapseTimer);
  setMode("expanded");
  if (focus) {
    if (!benchMode) void invoke("focus_panel");
    setTimeout(() => input.focus(), 30);
  }
}

function close() {
  input.blur();
  if (isKey) void invoke("release_panel");
  setMode("collapsed");
}

function scheduleCollapse() {
  window.clearTimeout(collapseTimer);
  collapseTimer = window.setTimeout(() => {
    if (hovering || isKey) return;
    close();
  }, COLLAPSE_DELAY_MS);
}

let unread = false;
function setUnread(value: boolean) {
  unread = value;
  renderStatus();
}

function peek(text: string) {
  if (mode === "expanded") return;
  peekText.textContent = text;
  setMode("peek");
  window.clearTimeout(peekTimer);
  peekTimer = window.setTimeout(() => {
    if (mode === "peek" && !hovering) setMode("collapsed");
  }, PEEK_MS);
}

function isThinking(s: Snapshot): boolean {
  if (s.activity) return true;
  const last = s.messages[s.messages.length - 1];
  if (!last) return false;
  if (last.role === "muse") return last.status === "streaming";
  return last.status === "sending" || last.status === "sent";
}

function renderStatus() {
  const s = snapshot;
  let status = "connecting";
  let label = "接続中";
  if (!s) {
    // keep defaults
  } else if (s.backend === "another muse-mac is running") {
    status = "offline";
    label = "別の muse-mac が動いています";
  } else if (s.backend === "gadget not installed") {
    status = "offline";
    label = "ガジェット未導入";
  } else if (s.state.connection !== "connected") {
    status = "connecting";
    label = "接続中";
  } else if (isThinking(s)) {
    status = "thinking";
    label = s.activity ? s.activity.slice(0, 24) : "考え中";
  } else if (unread && mode !== "expanded") {
    status = "unread";
    label = "新着";
  } else {
    status = "idle";
    label = "待機中";
  }
  island.dataset.status = status;
  statusText.textContent = label;
}

const rendered = new Map<string, { el: HTMLElement; body: HTMLElement; text: string; status: string }>();
let displayCard: HTMLElement | null = null;

function messageElement(m: Message) {
  const el = document.createElement("div");
  el.className = `msg ${m.role}`;
  if (m.role === "muse" && m.mine === false) {
    el.classList.add("other");
    const meta = document.createElement("span");
    meta.className = "meta";
    meta.textContent = "別の端末での会話";
    el.append(meta);
  }
  const body = document.createElement("span");
  el.append(body);
  return { el, body };
}

function renderThread(s: Snapshot) {
  const nearBottom = thread.scrollHeight - thread.scrollTop - thread.clientHeight < 80;
  const messages = s.messages.slice(-80);
  const empty = thread.querySelector(".empty");
  if (messages.length === 0) {
    if (!empty) {
      const p = document.createElement("p");
      p.className = "empty";
      p.textContent = "Muse はこの Mac に住んでいます。話しかけると、ここに返事が届きます。";
      thread.append(p);
    }
  } else {
    empty?.remove();
  }
  const keep = new Set(messages.map((m) => m.key));
  for (const [key, item] of rendered) {
    if (!keep.has(key)) {
      item.el.remove();
      rendered.delete(key);
    }
  }
  for (const m of messages) {
    if (m.role === "muse" && !m.text) continue;
    let item = rendered.get(m.key);
    if (!item) {
      const { el, body } = messageElement(m);
      item = { el, body, text: "", status: "" };
      rendered.set(m.key, item);
      thread.insertBefore(el, displayCard);
    }
    if (item.text !== m.text) {
      if (m.role === "muse" && m.text.startsWith(item.text) && item.text) {
        const span = document.createElement("span");
        span.className = "fresh";
        span.textContent = m.text.slice(item.text.length);
        item.body.append(span);
      } else if (m.role === "muse" && m.status === "streaming") {
        item.body.textContent = "";
        const span = document.createElement("span");
        span.className = "fresh";
        span.textContent = m.text;
        item.body.append(span);
      } else {
        item.body.textContent = m.text;
      }
      item.text = m.text;
    }
    if (item.status !== m.status) {
      item.status = m.status;
      item.el.classList.toggle("failed", ["failed", "refused", "not connected"].includes(m.status));
    }
  }
  renderDisplayCard(s);
  if (nearBottom) thread.scrollTop = thread.scrollHeight;
}

function renderDisplayCard(s: Snapshot) {
  const caption = typeof s.state.caption === "string" ? s.state.caption : "";
  if (!caption && !s.image) {
    displayCard?.remove();
    displayCard = null;
    return;
  }
  if (!displayCard) {
    displayCard = document.createElement("div");
    displayCard.className = "display-card";
    thread.append(displayCard);
  }
  displayCard.replaceChildren();
  if (s.image) {
    const img = document.createElement("img");
    img.src = s.image;
    img.alt = "Muse の表示";
    displayCard.append(img);
  }
  const text = document.createElement("div");
  const label = document.createElement("span");
  label.className = "label";
  label.textContent = "MacMuse の表示";
  const cap = document.createElement("div");
  cap.className = "caption";
  cap.textContent = caption || "画像";
  text.append(label, cap);
  displayCard.append(text);
  thread.append(displayCard);
}

function apply(s: Snapshot) {
  const first = snapshot === null;
  snapshot = s;
  if (s.geometry) {
    notchW = s.geometry.notch_width;
    notchH = s.geometry.notch_height;
    document.documentElement.style.setProperty("--notch-w", `${notchW}px`);
    document.documentElement.style.setProperty("--notch-h", `${notchH}px`);
  }
  if (s.image) {
    avatarImg.src = s.image;
    avatarImg.hidden = false;
  }
  renderThread(s);

  const lastReply = [...s.messages].reverse().find((m) => m.role === "muse" && m.status === "done" && m.text);
  const caption = typeof s.state.caption === "string" ? s.state.caption : "";
  if (first) {
    lastSeenReply = lastReply?.key ?? "";
    lastCaption = caption;
    lastImage = s.image;
  } else {
    if (lastReply && lastReply.key !== lastSeenReply) {
      lastSeenReply = lastReply.key;
      if (mode !== "expanded") {
        if (lastReply.mine !== false) setUnread(true);
        peek(lastReply.text);
      }
    }
    if (caption && caption !== lastCaption) peek(caption);
    if (s.image && s.image !== lastImage && !caption) peek("Muse が表示を更新しました");
    lastCaption = caption;
    lastImage = s.image;
  }
  renderStatus();
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text) return;
  input.value = "";
  try {
    if (benchMode) {
      benchSend(text);
      return;
    }
    await invoke("send_chat", { text });
    uiEvent("send:ok");
  } catch (error) {
    uiEvent("send:error");
    input.value = text;
    input.placeholder = String(error);
    setTimeout(() => (input.placeholder = "Muse に話しかける"), 3000);
  }
});

input.addEventListener("keydown", (event) => {
  if (event.key === "Escape") close();
});

island.addEventListener("mousedown", () => {
  if (mode !== "expanded") open(true);
});

form.addEventListener("mousedown", () => {
  void invoke("focus_panel");
});

async function main() {
  const s = await invoke<Snapshot>("get_snapshot");
  hotkeyChip.textContent = (s.hotkey ?? "")
    .replace("Control", "⌃")
    .replace("Alt", "⌥")
    .replace("Shift", "⇧")
    .replace("Super", "⌘")
    .replace(/\+/g, "");
  if (s.hotkey_ok === false) hotkeyChip.title = "このホットキーは別のアプリが使っています";
  island.dataset.hotkey = s.hotkey_ok ? "ok" : "taken";
  const force = s.dev?.force;
  if (force === "expanded" || force === "peek") forced = force;
  apply(s);
  setMode(forced ?? "collapsed");
  if (forced === "peek") peekText.textContent = "Muse はこの Mac に住んでいます";

  await listen<Snapshot>("muse://update", (event) => apply({ ...snapshot, ...event.payload } as Snapshot));
  await listen<boolean>("notch://hover", (event) => {
    hovering = event.payload;
    uiEvent(hovering ? "hover:in" : "hover:out");
    window.clearTimeout(hoverTimer);
    if (hovering) {
      window.clearTimeout(collapseTimer);
      hoverTimer = window.setTimeout(() => hovering && open(false), HOVER_OPEN_DELAY_MS);
    } else if (mode !== "collapsed") {
      scheduleCollapse();
    }
  });
  await listen<boolean>("notch://key", (event) => {
    isKey = event.payload;
    uiEvent(isKey ? "key:in" : "key:out");
    if (!isKey && !hovering && mode === "expanded") scheduleCollapse();
  });
  await listen("notch://hotkey", () => {
    uiEvent("hotkey");
    if (mode === "expanded" && isKey) close();
    else open(true);
  });
}

// ---------- Bench mode (MUSE_NOTCH_BENCH=<label>) ----------
// Scripted, mouse-free measurements of requestAnimationFrame intervals while
// the real panel animates. Results go to <app data>/bench/<label>-<ms>.json.

let benchSeq = 0;
function benchSend(text: string) {
  if (!snapshot) return;
  benchSeq += 1;
  const at = Date.now();
  apply({ ...snapshot, messages: [...snapshot.messages, { key: `bench:${benchSeq}`, role: "you", text, status: "sent", at }] });
}

function benchStreamChunk(key: string, text: string, done: boolean) {
  if (!snapshot) return;
  const others = snapshot.messages.filter((m) => m.key !== key);
  apply({ ...snapshot, activity: done ? "" : "考え中", messages: [...others, { key, role: "muse", text, status: done ? "done" : "streaming", at: Date.now(), mine: true }] });
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

function recordFrames(ms: number): Promise<number[]> {
  return new Promise((resolve) => {
    const stamps: number[] = [];
    const start = performance.now();
    const tick = (t: number) => {
      stamps.push(t);
      if (t - start < ms) requestAnimationFrame(tick);
      else resolve(stamps);
    };
    requestAnimationFrame(tick);
  });
}

type Run = { intervals: number[]; latency_ms?: number | null; focus_ms?: number | null };

async function measure(trigger: () => void | Promise<void>, ms: number, opts: { waitFocus?: boolean } = {}): Promise<Run> {
  const t0 = performance.now();
  const before = lastApplyAt;
  let focusAt: number | null = null;
  const onFocus = () => (focusAt = performance.now());
  if (opts.waitFocus) input.addEventListener("focus", onFocus, { once: true });
  const framesP = recordFrames(ms);
  await trigger();
  const stamps = await framesP;
  const intervals = stamps.slice(1).map((t, i) => t - stamps[i]);
  // First frame drawn after the island's class changed: when motion starts.
  const applied = lastApplyAt !== before ? lastApplyAt : null;
  const firstFrame = applied === null ? null : stamps.find((t) => t >= applied) ?? null;
  input.removeEventListener("focus", onFocus);
  return {
    intervals,
    latency_ms: firstFrame === null ? null : firstFrame - t0,
    focus_ms: opts.waitFocus ? (focusAt === null ? null : focusAt - t0) : undefined,
  };
}

async function runBench(label: string, runs = 5) {
  benchMode = true;
  forced = null;
  const ops: Record<string, Run[]> = { open: [], close: [], hover: [], hotkey: [], send: [], stream: [] };
  const settle = async () => {
    close();
    await sleep(900);
  };
  await sleep(1500);
  for (let run = 0; run < runs; run++) {
    await settle();
    // Windows cover the motion only: after it ends WebKit stops drawing and
    // throttles rAF (visually idle), which would count frames nobody sees.
    const motion = spring.ms + 120;
    ops.open.push(await measure(() => open(false), motion));
    await sleep(300);
    ops.close.push(await measure(() => close(), motion));
    await sleep(400);
    ops.hover.push(await measure(() => invoke("bench_emit", { event: "hover_in" }), motion + HOVER_OPEN_DELAY_MS));
    await invoke("bench_emit", { event: "hover_out" });
    await sleep(1200);
    await settle();
    ops.hotkey.push(await measure(() => invoke("bench_emit", { event: "hotkey" }), motion, { waitFocus: true }));
    await settle();
    open(false);
    await sleep(900);
    ops.send.push(
      await measure(() => {
        input.value = `計測 ${run}`;
        form.requestSubmit();
      }, 400),
    );
    const key = `bench-reply:${run}`;
    const reply = "はい、届いています。ノッチの中で返事が流れてくる様子を測っています。もう少し続きます。これで最後です。";
    ops.stream.push(
      await measure(async () => {
        for (let i = 1; i <= 6; i++) {
          benchStreamChunk(key, reply.slice(0, Math.ceil((reply.length * i) / 6)), i === 6);
          await sleep(400);
        }
      }, 2600),
    );
  }
  await settle();
  const refreshMs = 1000 / 120;
  const pct = (xs: number[], p: number) => {
    const s = [...xs].sort((a, b) => a - b);
    return s.length ? s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))] : null;
  };
  const summary: Record<string, unknown> = {};
  for (const [name, list] of Object.entries(ops)) {
    const all = list.flatMap((r) => r.intervals);
    summary[name] = {
      runs: list.length,
      frames: all.length,
      p50_ms: pct(all, 50),
      p95_ms: pct(all, 95),
      max_ms: Math.max(...all),
      dropped: all.filter((x) => x > refreshMs * 1.5).length,
      missed_vsyncs: all.reduce((n, x) => n + Math.max(0, Math.round(x / refreshMs) - 1), 0),
      latency_ms: list.map((r) => r.latency_ms ?? null),
      focus_ms: list.some((r) => r.focus_ms !== undefined) ? list.map((r) => r.focus_ms ?? null) : undefined,
      per_run_max_ms: list.map((r) => Math.max(...r.intervals)),
    };
  }
  const renderCheck = await invoke("render_status").catch(() => null);
  const body = JSON.stringify({ label, render_check: renderCheck, at: new Date().toISOString(), refresh_hz: 120, spring_ms: spring.ms, render: snapshot?.dev?.render ?? null, summary, raw: ops });
  await invoke("bench_done", { label, body });
}

void main().then(() => {
  const label = snapshot?.dev?.bench;
  if (label) void runBench(label);
});
