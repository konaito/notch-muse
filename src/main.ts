import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { newMdState, openableHref, renderMarkdown, type MdState } from "./markdown";
import { runBench } from "./bench";
import { renderSetup, toggleSettings, type Settings, type Setup } from "./setup";
import { errorText, has, setLang, t, type Key } from "./i18n";

export type Message = {
  key: string;
  role: "you" | "muse";
  text: string;
  status: string;
  at: number;
  mine?: boolean | null;
  channel?: string | null;
  /** Muse's emoji reactions to this message (absent when none). */
  reactions?: string[];
};

/** One pending approval (approvals.snapshot, reduced by the gadget). Times are epoch ms. */
export type Approval = {
  id: string;
  title: string | null;
  app: string | null;
  expires_at: number | null;
  requested_at: number | null;
};

type Shape = { w: number; h: number; radius: number; ear: number };
export type Mode = "collapsed" | "peek" | "expanded";

export type Snapshot = {
  backend: string;
  state: Record<string, unknown> & { connection?: string; caption?: string };
  activity: string;
  activity_at?: number;
  /** Last agent.status activity_code, e.g. "online", "working", "waiting_for_subagents". */
  activity_code?: string | null;
  /** Pending approvals in the last approvals.snapshot. */
  pending_approvals?: number | null;
  /** The pending approvals themselves, for the panel's list. */
  approvals?: Approval[];
  messages: Message[];
  image: string | null;
  avatar?: { kind: "image"; src: string } | null;
  /** Muse's state videos from the official app (HatchIdle, HatchWorking, ...), as file paths. */
  videos?: Record<string, string>;
  geometry?: { notch_width: number; notch_height: number; has_notch: boolean };
  dev?: { force?: string | null; bench?: string | null };
  /** macOS's first preferred language, e.g. "ja-JP" or "en-US". */
  lang?: string;
  setup?: Setup;
  settings?: Settings;
  links?: { sdk_tokens: string; sdk_terms: string };
  hotkey?: string;
  hotkey_ok?: boolean;
  mode?: Mode;
  settle_ms?: { open: number; close: number };
  /** How long a peek shows before it goes back to collapsed. */
  peek_ms?: number;
  shapes?: Record<Mode, Shape>;
};

export const island = document.getElementById("island") as HTMLDivElement;
export const thread = island.querySelector(".thread") as HTMLDivElement;
const peekText = island.querySelector(".peek-text") as HTMLParagraphElement;
const statusText = island.querySelector(".status-text") as HTMLSpanElement;
const statusMark = island.querySelector(".status") as HTMLSpanElement;
const avatarBox = island.querySelector(".avatar") as HTMLSpanElement;
export const form = island.querySelector(".composer") as HTMLFormElement;
export const input = form.querySelector("textarea") as HTMLTextAreaElement;
const hotkeyChip = form.querySelector(".hotkey") as HTMLElement;
const newMessages = island.querySelector(".new-messages") as HTMLButtonElement;
const approvalList = island.querySelector(".approvals") as HTMLUListElement;

export const ui = {
  mode: "collapsed" as Mode,
  snapshot: null as Snapshot | null,
  bench: false,
  closeMs: 450,
  peekMs: 20_000,
  /** True while the user is reading at the bottom; false after they scroll up. */
  following: true,
};

let lastSeenReply = "";
let lastCaption: string | null = null;
let lastImage: string | null = null;
let peekTimer = 0;
let unread = false;
/**
 * True once a click has opened the panel or held a hover-opened one open (the panel
 * is key then, so leaving no longer closes it). A later click on the notch row closes it.
 */
let heldByClick = false;

// Not written in bench mode: the log is for reading the user's own hover and key use.
const uiEvent = (name: string) => {
  if (!ui.bench) void invoke("ui_event", { name }).catch(() => {});
};

// ---------- Scrolling ----------

const atBottom = () => thread.scrollHeight - thread.scrollTop - thread.clientHeight < 4;

/** Jump to the newest message without animation. */
export function pinBottom() {
  thread.scrollTop = thread.scrollHeight;
  ui.following = true;
  newMessages.hidden = true;
}

thread.addEventListener("scroll", () => {
  // Only the user moves the view while open; our own pins keep `following` true.
  if (ui.mode !== "expanded") return;
  ui.following = atBottom();
  if (ui.following) {
    newMessages.hidden = true;
    if (unread) setUnread(false);
  }
});

newMessages.addEventListener("click", () => pinBottom());

/** After content changed: stay at the bottom unless the user is reading older messages. */
function afterContentChange(grew: boolean) {
  if (ui.mode !== "expanded" || ui.following) {
    pinBottom();
  } else if (grew) {
    newMessages.hidden = false;
  }
}

// ---------- Mode ----------

export function requestMode(mode: Mode) {
  void invoke("set_mode", { mode });
}

function onMode(mode: Mode) {
  const previous = ui.mode;
  ui.mode = mode;
  island.dataset.mode = mode;
  uiEvent(`mode:${mode}`);
  if (mode !== "expanded") heldByClick = false;
  if (mode === "peek") holdPeek();
  else window.clearTimeout(peekTimer);
  if (mode === "expanded") {
    island.classList.remove("peeking");
    setUnread(false);
    // The thread was kept pinned while hidden, so the first visible frame is already at the bottom.
    if (ui.following) pinBottom();
  } else if (mode === "collapsed") {
    // Once the close spring has hidden everything, reset to the newest message for next time.
    window.setTimeout(() => {
      if (ui.mode !== "collapsed") return;
      island.classList.remove("peeking");
      pinBottom();
    }, previous === "expanded" ? ui.closeMs : 0);
  }
  renderStatus();
}

function open(focus: boolean) {
  requestMode("expanded");
  if (focus && !ui.bench) void invoke("focus_panel");
  if (focus) window.setTimeout(() => input.focus(), 30);
}

function close() {
  input.blur();
  void invoke("release_panel");
  requestMode("collapsed");
}

function setUnread(value: boolean) {
  unread = value;
  renderStatus();
}

/**
 * Counts a peek's time from now. Called once the island is in peek, never when peek
 * is only asked for: WebKit runs no frame while the display is off, so the request
 * can leave hours after peek() and a timer started there would already be spent
 * (issue #19). Rust counts the same time in case this timer is late.
 */
function holdPeek() {
  window.clearTimeout(peekTimer);
  peekTimer = window.setTimeout(() => {
    if (ui.mode === "peek") requestMode("collapsed");
  }, ui.peekMs);
}

/** Shows one line under the notch. The text is in place before the mask opens. */
function peek(text: string) {
  if (ui.mode === "expanded") return;
  peekText.textContent = text;
  island.classList.add("peeking");
  // Two frames: let WebKit commit the text before the native mask reveals it.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      if (ui.mode === "expanded") return;
      // Already in peek: no mode event will come, and the new line gets its full time.
      if (ui.mode === "peek") holdPeek();
      requestMode("peek");
    }),
  );
}

// ---------- Status ----------

/** Activity text older than this is left over, not work in progress. */
const ACTIVITY_FRESH_MS = 30_000;
/** A sent turn with no reply after this long is no longer "thinking". */
const REPLY_WAIT_MS = 120_000;
let statusTimer = 0;

function isThinking(s: Snapshot): boolean {
  const now = Date.now();
  let until = 0;
  let thinking = false;
  // An agent.status that says idle ("online") is news, not work.
  const idleCode = s.activity_code != null && IDLE_CODES.has(s.activity_code);
  if (s.activity && s.activity_at && now - s.activity_at < ACTIVITY_FRESH_MS && !idleCode) {
    thinking = true;
    until = s.activity_at + ACTIVITY_FRESH_MS;
  }
  const last = s.messages[s.messages.length - 1];
  if (last?.role === "muse" && last.status === "streaming") thinking = true;
  if (last?.role === "you" && (last.status === "sending" || last.status === "sent") && now - last.at < REPLY_WAIT_MS) {
    thinking = true;
    until = Math.max(until, last.at + REPLY_WAIT_MS);
  }
  // Re-check when the time-limited reason runs out, so "thinking" cannot stick.
  window.clearTimeout(statusTimer);
  if (until > now) statusTimer = window.setTimeout(renderStatus, until - now + 50);
  return thinking;
}

export type Status = "connecting" | "offline" | "approval" | "thinking" | "unread" | "idle";

/**
 * The right side of the notch normally says what Muse is doing, from the
 * agent.status activity_code. Codes are the official app's and the SDK's;
 * idle ones (none, online, idle) are not work.
 */
/** A known activity code's label key, e.g. "activity.waiting_for_subagents". */
const activityKey = (code: string): Key | null => (has(`activity.${code}`) ? (`activity.${code}` as Key) : null);
const IDLE_CODES = new Set(["", "online", "idle"]);
/** Codes that mean "not working" without being idle. */
const STILL_CODES = new Set(["needs_approval", "waiting_for_user", "out_of_credits", "paused", "disconnected", "connection_error", "resetting"]);

const pendingApprovals = (s: Snapshot | null) => (s && s.state.connection === "connected" ? s.pending_approvals ?? 0 : 0);

/** Once connected in this launch, a lost connection reads "再接続中". */
let everConnected = false;

export function statusOf(s: Snapshot | null): Status {
  if (!s) return "connecting";
  if (s.backend === "another muse-mac is running" || s.backend === "gadget not installed") return "offline";
  if (s.setup && s.setup.phase !== "none" && s.setup.phase !== "pairing") return "offline";
  if (s.state.connection !== "connected") return "connecting";
  // Approvals outrank unread; both outrank the activity.
  if (pendingApprovals(s) > 0) return "approval";
  if (unread) return "unread";
  const code = s.activity_code ?? "";
  if (code && !IDLE_CODES.has(code) && !STILL_CODES.has(code)) return "thinking";
  if (isThinking(s)) return "thinking";
  return "idle";
}

const LABELS: Record<Status, Key> = {
  connecting: "status.connecting",
  offline: "status.offline",
  approval: "status.approvals",
  thinking: "status.thinking",
  unread: "status.unread",
  idle: "status.idle",
};

function renderStatus() {
  const s = ui.snapshot;
  const status = statusOf(s);
  let label = t(LABELS[status]);
  if (s?.backend === "another muse-mac is running") label = t("status.otherGadget");
  if (s?.backend === "gadget not installed") label = t("status.notInstalled");
  if (s?.setup && (s.setup.phase === "token" || s.setup.phase === "disclose")) label = t("status.notConnected");
  if (s?.setup?.phase === "pairing") label = t("status.pairing");
  if (status === "connecting" && s?.setup?.phase === "none" && everConnected) label = t("status.reconnecting");
  const code = s?.activity_code ?? "";
  const known = code ? activityKey(code) : null;
  // The label follows the code only when it agrees with the mark (an idle code while
  // a sent turn awaits its reply keeps "Thinking").
  const codeBusy = !!code && !IDLE_CODES.has(code) && !STILL_CODES.has(code);
  if (known && ((status === "idle" && !codeBusy) || (status === "thinking" && codeBusy))) label = t(known);
  else if (status === "thinking" && codeBusy && s?.activity) label = s.activity.slice(0, 24);
  if (status === "approval") label = t("status.approvals", { n: pendingApprovals(s) });
  statusText.classList.toggle("actionable", status === "approval");
  // The collapsed wing has room for the mark only: show the count there.
  statusMark.dataset.count = status === "approval" ? String(Math.min(pendingApprovals(s), 99)) : "";
  statusText.title = status === "approval" ? t("status.approvalsTitle") : label;
  if (island.dataset.status !== status) {
    island.dataset.status = status;
    uiEvent(`status:${status}`);
  }
  if (statusText.textContent !== label) statusText.textContent = label;
  if (s) renderAvatar(s, status);
}

// ---------- Pending approvals ----------

/** "残り 8分", "期限切れ" and so on, for an approval's request_expires_at_ms. */
export function approvalTimeLeft(expiresAt: number | null, now = Date.now()): { text: string; expired: boolean } | null {
  if (!expiresAt) return null;
  const left = expiresAt - now;
  if (left <= 0) return { text: t("approvals.expired"), expired: true };
  const minutes = Math.floor(left / 60000);
  if (minutes < 1) return { text: t("approvals.underMinute"), expired: false };
  if (minutes < 60) return { text: t("approvals.minutes", { n: minutes }), expired: false };
  return { text: t("approvals.hours", { h: Math.floor(minutes / 60), m: minutes % 60 }), expired: false };
}

let approvalTimer = 0;
let approvalsShown = "";

/**
 * Lists each pending approval (what Muse asks, which app, time left) above the
 * conversation. Deciding needs the official app: the Gadget SDK has no API for it
 * and Muse's approval API refuses the gadget's credential (403), so a row opens Muse.
 */
function renderApprovals(s: Snapshot) {
  const items = s.state.connection === "connected" ? (s.approvals ?? []) : [];
  const museName = typeof s.state.muse_name === "string" && s.state.muse_name ? s.state.muse_name : "Muse";
  const now = Date.now();
  const rows = items.map((a) => {
    const left = approvalTimeLeft(a.expires_at, now);
    const title = (a.title ?? t("approvals.untitled")).replace(/\{assistant\}/g, museName);
    const meta = [a.app, left?.text].filter(Boolean).join(" · ");
    return { id: a.id, title, meta, expired: left?.expired ?? false };
  });
  const key = JSON.stringify(rows);
  window.clearTimeout(approvalTimer);
  // Time left moves on its own: re-render while anything is listed.
  if (rows.length > 0) approvalTimer = window.setTimeout(() => ui.snapshot && renderApprovals(ui.snapshot), 15000);
  if (key === approvalsShown) return;
  approvalsShown = key;
  approvalList.hidden = rows.length === 0;
  approvalList.setAttribute("aria-label", t("approvals.label"));
  approvalList.replaceChildren(
    ...rows.map((row) => {
      const li = document.createElement("li");
      li.className = "approval";
      li.dataset.approvalId = row.id;
      li.dataset.expired = String(row.expired);
      const button = document.createElement("button");
      button.type = "button";
      button.title = t("approvals.hint");
      const title = document.createElement("span");
      title.className = "approval-title";
      title.textContent = row.title;
      button.append(title);
      if (row.meta) {
        const meta = document.createElement("span");
        meta.className = "approval-meta";
        meta.textContent = row.meta;
        button.append(meta);
      }
      li.append(button);
      return li;
    }),
  );
}

approvalList.addEventListener("click", (event) => {
  if ((event.target as HTMLElement).closest(".approval button")) void invoke("open_muse").catch(() => {});
});

// ---------- Thread ----------

type Rendered = {
  el: HTMLElement;
  body: HTMLElement;
  text: string;
  status: string;
  md: MdState | null;
  /** The reactions as shown, joined; "" when none. */
  reactions: string;
};
const rendered = new Map<string, Rendered>();
let displayCard: HTMLElement | null = null;
let displayKey = "";

function messageElement(m: Message) {
  // One conversation: replies to other devices and the official app's history
  // look the same as turns made here. Where a message came from stays in data only.
  const el = document.createElement("div");
  el.className = `msg ${m.role}`;
  const body = document.createElement("div");
  if (m.role === "muse") body.className = "md";
  el.append(body);
  return { el, body };
}

/** Muse's emoji under a message, like the official app shows them. */
function renderReactions(item: Rendered, emoji: string[]) {
  const joined = emoji.join(" ");
  if (joined === item.reactions) return;
  item.reactions = joined;
  item.el.querySelector(":scope > .reactions")?.remove();
  if (emoji.length === 0) return;
  const row = document.createElement("div");
  row.className = "reactions";
  for (const e of emoji) {
    const span = document.createElement("span");
    span.textContent = e;
    row.append(span);
  }
  item.el.append(row);
}

/** Updates the thread in place. Returns true if it grew. */
function renderThread(s: Snapshot): boolean {
  const before = thread.scrollHeight;
  const messages = s.messages.slice(-80);
  const empty = thread.querySelector(".empty");
  if (messages.length === 0) {
    if (!empty) {
      const p = document.createElement("p");
      p.className = "empty";
      p.textContent = t("panel.empty");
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
      item = { el, body, text: "", status: "", md: m.role === "muse" ? newMdState() : null, reactions: "" };
      rendered.set(m.key, item);
      thread.insertBefore(el, displayCard);
    }
    if (item.text !== m.text || item.status !== m.status) {
      if (item.md) renderMarkdown(item.body, item.md, m.text, m.status !== "streaming");
      else if (item.text !== m.text) item.body.textContent = m.text;
      item.text = m.text;
    }
    if (item.status !== m.status) {
      item.status = m.status;
      item.el.classList.toggle("failed", ["failed", "refused", "not connected"].includes(m.status));
    }
    renderReactions(item, m.reactions ?? []);
  }
  // History from the official app can arrive older than what is shown; keep time order.
  const order = messages.filter((m) => rendered.has(m.key)).map((m) => rendered.get(m.key)!.el);
  const current = [...thread.querySelectorAll(":scope > .msg")];
  if (order.length !== current.length || order.some((el, i) => el !== current[i])) {
    for (const el of order) thread.insertBefore(el, displayCard);
  }
  renderDisplayCard(s);
  return thread.scrollHeight > before;
}

function renderDisplayCard(s: Snapshot) {
  const caption = typeof s.state.caption === "string" ? s.state.caption : "";
  const key = `${caption}\u0000${s.image ?? ""}`;
  if (key === displayKey) return;
  displayKey = key;
  if (!caption && !s.image) {
    displayCard?.remove();
    displayCard = null;
    return;
  }
  if (!displayCard) {
    displayCard = document.createElement("div");
    displayCard.className = "display-card";
  }
  displayCard.replaceChildren();
  if (s.image) {
    const img = document.createElement("img");
    img.src = s.image;
    img.alt = t("panel.displayAlt");
    displayCard.append(img);
  }
  const text = document.createElement("div");
  const label = document.createElement("span");
  label.className = "label";
  label.textContent = t("panel.displayLabel");
  const cap = document.createElement("div");
  cap.className = "caption";
  cap.textContent = caption || t("panel.displayImage");
  text.append(label, cap);
  displayCard.append(text);
  thread.append(displayCard);
}

thread.addEventListener("click", (event) => {
  const link = (event.target as HTMLElement).closest("a");
  if (!link) return;
  event.preventDefault();
  const href = openableHref(link.getAttribute("href"));
  if (href) void openUrl(href);
});

// ---------- Avatar ----------
// The still avatar normally; a state video only while something is happening
// or the island is open, so an idle, closed notch decodes no video.

const avatarImg = document.createElement("img");
avatarImg.alt = "";
// Until an avatar arrives, the gradient behind shows; an empty <img> would draw a broken frame.
avatarImg.hidden = true;
const avatarVideo = document.createElement("video");
avatarVideo.muted = true;
avatarVideo.loop = true;
avatarVideo.playsInline = true;
avatarVideo.hidden = true;
avatarBox.append(avatarImg, avatarVideo);
let avatarImgSrc = "";
let avatarVideoSrc = "";

const VIDEO_FOR: Partial<Record<Status, string>> = { thinking: "HatchWorking", unread: "HatchWave" };

function renderAvatar(s: Snapshot, status: Status) {
  const still = s.avatar?.src ?? s.image ?? "";
  if (still !== avatarImgSrc) {
    avatarImgSrc = still;
    avatarImg.src = still;
    avatarImg.hidden = !still;
    // Only Muse's own display images are ink-on-white; the real avatar keeps its colours.
    avatarImg.classList.toggle("ink", !s.avatar && !!s.image);
  }
  const stem = VIDEO_FOR[status] ?? (ui.mode === "expanded" ? "HatchIdle" : null);
  const path = stem ? s.videos?.[stem] : undefined;
  const src = path ? convertFileSrc(path) : "";
  if (src === avatarVideoSrc) return;
  avatarVideoSrc = src;
  if (!src) {
    avatarVideo.pause();
    avatarVideo.hidden = true;
    avatarVideo.removeAttribute("src");
    avatarVideo.load();
    return;
  }
  avatarVideo.src = src;
  avatarVideo.hidden = false;
  void avatarVideo.play().catch(() => (avatarVideo.hidden = true));
}

// ---------- Snapshot ----------

export function apply(s: Snapshot) {
  const first = ui.snapshot === null;
  ui.snapshot = s;
  const root = document.documentElement.style;
  if (s.geometry) {
    root.setProperty("--notch-w", `${s.geometry.notch_width}px`);
    root.setProperty("--notch-h", `${s.geometry.notch_height}px`);
  }
  if (s.shapes) {
    root.setProperty("--open-w", `${s.shapes.expanded.w}px`);
    root.setProperty("--open-h", `${s.shapes.expanded.h}px`);
    root.setProperty("--peek-w", `${s.shapes.peek.w}px`);
    root.setProperty("--peek-h", `${s.shapes.peek.h}px`);
  }
  if (s.settle_ms) ui.closeMs = s.settle_ms.close;
  if (s.peek_ms) ui.peekMs = s.peek_ms;
  if (s.state.connection === "connected") everConnected = true;
  renderSetup(s);
  renderApprovals(s);
  const grew = renderThread(s);
  afterContentChange(grew);

  const lastReply = [...s.messages].reverse().find((m) => m.role === "muse" && m.status === "done" && m.text);
  const caption = typeof s.state.caption === "string" ? s.state.caption : "";
  if (first) {
    lastSeenReply = lastReply?.key ?? "";
    lastCaption = caption;
    lastImage = s.image;
  } else {
    if (lastReply && lastReply.key !== lastSeenReply) {
      lastSeenReply = lastReply.key;
      // Unread marks replies that reached another device and have not been seen here.
      const seenNow = ui.mode === "expanded" && ui.following;
      if (lastReply.mine !== true && !seenNow) setUnread(true);
      if (ui.mode !== "expanded") peek(lastReply.text.replace(/[#*_`>|[\]]/g, "").trim());
    }
    if (caption && caption !== lastCaption) peek(caption);
    if (s.image && s.image !== lastImage && !caption) peek(t("peek.displayUpdated"));
    lastCaption = caption;
    lastImage = s.image;
  }
  renderStatus();
}

// ---------- Input ----------

let benchSend: ((text: string) => void) | null = null;
export const setBenchSend = (fn: (text: string) => void) => (benchSend = fn);

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = input.value.trim();
  if (!text) return;
  input.value = "";
  updateKeyHint();
  fitInput();
  pinBottom();
  if (benchSend) {
    benchSend(text);
    return;
  }
  try {
    await invoke("send_chat", { text });
    uiEvent("send:ok");
  } catch (error) {
    uiEvent("send:error");
    input.value = text;
    updateKeyHint();
    fitInput();
    input.placeholder = errorText(error);
    setTimeout(() => (input.placeholder = t("panel.placeholder")), 3000);
  }
});

// ---------- Key hint and IME ----------
// Empty field: the hotkey that opens and closes. Once there is text: Return sends,
// Shift-Return adds a line.
// While an IME is composing, Return confirms the conversion instead of sending, so the
// hint keeps what it showed before composition and the form does not submit.

let composing = false;
let hotkeyLabel = "";

function setupKeyHint(hotkey: string) {
  hotkeyLabel = hotkey;
  const open = document.createElement("span");
  open.className = "key-open";
  open.textContent = hotkey;
  const send = document.createElement("span");
  send.className = "key-send";
  send.textContent = "↩";
  hotkeyChip.replaceChildren(open, send);
  updateKeyHint();
}

export function updateKeyHint() {
  if (composing) return;
  const typing = input.value.trim().length > 0;
  hotkeyChip.classList.toggle("typing", typing);
  hotkeyChip.setAttribute("aria-label", typing ? t("panel.sendHint") : t("panel.hotkeyHint", { key: hotkeyLabel }));
}

/**
 * Grows the field with its lines up to the CSS max-height (then it scrolls inside),
 * and moves the conversation's bottom edge up by the same amount.
 */
let inputGrow = 0;
function fitInput() {
  input.style.height = "auto";
  input.style.height = `${input.scrollHeight}px`;
  const grow = Math.round(input.offsetHeight - singleLineHeight());
  if (grow === inputGrow) return;
  inputGrow = grow;
  island.style.setProperty("--composer-grow", `${grow}px`);
  if (ui.following) pinBottom();
}

function singleLineHeight() {
  const style = getComputedStyle(input);
  return parseFloat(style.lineHeight) + parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
}

input.addEventListener("input", () => {
  updateKeyHint();
  fitInput();
});
input.addEventListener("compositionstart", () => (composing = true));
input.addEventListener("compositionend", () => {
  composing = false;
  updateKeyHint();
});

input.addEventListener("keydown", (event) => {
  if (event.key === "Escape") close();
  if (event.key !== "Enter") return;
  // WebKit reports the confirming Return as keyCode 229 (or isComposing), even after
  // compositionend: it confirms the conversion, never sends and never adds a line.
  if (event.isComposing || event.keyCode === 229) {
    event.preventDefault();
    return;
  }
  // Shift-Return keeps the textarea's own line break (and its undo).
  if (event.shiftKey) return;
  event.preventDefault();
  form.requestSubmit();
});

// The avatar opens Muse itself (the official app, or the web); it does not open or close the panel.
avatarBox.addEventListener("mousedown", (event) => event.stopPropagation());
avatarBox.addEventListener("click", () => void invoke("open_muse").catch(() => {}));

// With approvals pending, the right side opens Muse to answer them; approving
// from here would need an API the Gadget SDK does not have.
statusText.addEventListener("mousedown", (event) => {
  if (island.dataset.status === "approval") event.stopPropagation();
});
statusText.addEventListener("click", () => {
  if (island.dataset.status === "approval") void invoke("open_muse").catch(() => {});
});

const settingsButton = island.querySelector(".settings-button") as HTMLButtonElement;
settingsButton.addEventListener("click", () => {
  toggleSettings();
  void invoke("focus_panel");
});

/** Where the caret should go after a click on the open panel. */
function focusInput() {
  if (island.dataset.sheet && island.dataset.sheet !== "none") return;
  input.focus();
  updateKeyHint();
}

island.addEventListener("mousedown", (event) => {
  const target = event.target as HTMLElement;
  if (ui.mode !== "expanded") {
    heldByClick = true;
    open(true);
    return;
  }
  // The notch row (beside the camera) toggles: a click that opened or held the panel,
  // then a click here, closes it. The avatar and the approvals label stop the event first.
  if (heldByClick && target.closest(".top")) {
    event.preventDefault();
    close();
    return;
  }
  heldByClick = true;
  // The panel becomes key without activating the app, so typing goes here and the
  // app in front stays in front.
  if (!ui.bench) void invoke("focus_panel");
  // Controls keep their own focus; the conversation keeps a text selection (see mouseup).
  if (target.closest("input, button, a, select, textarea, .sheet, .thread")) return;
  event.preventDefault();
  focusInput();
});

// A plain click in the conversation (no text selected) also goes to the input.
thread.addEventListener("mouseup", (event) => {
  if (ui.mode !== "expanded" || (event.target as HTMLElement).closest("a, button")) return;
  if (!window.getSelection()?.toString()) focusInput();
});

/** Static texts in index.html, in the current language. */
function localizeStatic() {
  input.placeholder = t("panel.placeholder");
  newMessages.textContent = t("panel.newMessages");
  avatarBox.title = t("panel.openMuse");
  avatarBox.setAttribute("aria-label", t("panel.openMuse"));
  const gear = island.querySelector(".settings-button") as HTMLElement;
  gear.title = t("panel.settings");
  gear.setAttribute("aria-label", t("panel.settings"));
}

async function main() {
  const s = await invoke<Snapshot>("get_snapshot");
  setLang(s.lang);
  localizeStatic();
  const hotkey = (s.hotkey ?? "")
    .replace("Control", "⌃")
    .replace("Alt", "⌥")
    .replace("Shift", "⇧")
    .replace("Super", "⌘")
    .replace(/\+/g, "");
  setupKeyHint(hotkey);
  if (s.hotkey_ok === false) hotkeyChip.title = t("panel.hotkeyTaken");
  ui.bench = Boolean(s.dev?.bench);
  apply(s);
  pinBottom();
  onMode(s.mode ?? "collapsed");
  if (s.dev?.force === "peek") {
    peekText.textContent = t("peek.idle");
    island.classList.add("peeking");
  }

  await listen<Snapshot>("muse://update", (event) => apply({ ...ui.snapshot, ...event.payload } as Snapshot));
  await listen<Mode>("notch://mode", (event) => onMode(event.payload));
  await listen<boolean>("notch://hover", (event) => uiEvent(event.payload ? "hover:in" : "hover:out"));
  await listen<boolean>("notch://key", (event) => uiEvent(event.payload ? "key:in" : "key:out"));
  await listen("notch://hotkey", () => uiEvent("hotkey"));
  await listen("notch://focus-input", () => window.setTimeout(() => input.focus(), 30));

  if (s.dev?.bench) void runBench(s.dev.bench);
}

void main();
