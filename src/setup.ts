import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { errorText, t, type Key } from "./i18n";

/**
 * The first-run form and the settings sheet. Both take the conversation's
 * place in the open panel: the form until a pairing exists, the settings when
 * the gear is pressed. A lost connection with a pairing shows the chat with
 * "再接続中", never this form.
 */

export type SetupPhase = "token" | "disclose" | "pairing" | "none";
export type Setup = {
  phase: SetupPhase;
  has_token: boolean;
  gadget_name: string | null;
  error: string | null;
  advertisement: string | null;
  started_at: number;
};
export type Settings = { official_app_data: boolean };
export type SetupSnapshot = {
  setup?: Setup;
  settings?: Settings;
  links?: { sdk_tokens: string; sdk_terms: string };
  state: Record<string, unknown>;
};

const PAIRING_WINDOW_MS = 600_000;
const TOKEN_URL = "https://gadgets.muse.ai/settings/sdk-tokens";
const TERMS_URL = "https://gadgets.muse.ai/sdk-terms";
const HISTORY_PATH = "~/Library/Application Support/jp.konaito.macmuse/history.json";

const sheet = document.querySelector(".sheet") as HTMLElement;
const island = document.getElementById("island") as HTMLElement;

let showingSettings = false;
let viewKey = "";
let platform: "name-only" | "name-and-service" = "name-only";
let acknowledged = false;
let countdownTimer = 0;
let last: SetupSnapshot | null = null;

/** True while the sheet covers the conversation. */
export const sheetOpen = () => !sheet.hidden;

export function toggleSettings(show = !showingSettings) {
  showingSettings = show;
  if (last) renderSetup(last);
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> & { class?: string } = {}, ...children: (Node | string)[]) {
  const node = document.createElement(tag);
  const { class: cls, ...rest } = props;
  if (cls) node.className = cls;
  Object.assign(node, rest);
  node.append(...children);
  return node;
}

function helpButton() {
  const b = el("button", { type: "button", class: "icon-button help", title: t("setup.help") }, "?");
  b.setAttribute("aria-label", t("setup.help"));
  b.addEventListener("click", () => void openUrl(TOKEN_URL));
  return b;
}

function link(text: string, url: string) {
  const a = el("a", { href: url }, text);
  a.addEventListener("click", (event) => {
    event.preventDefault();
    void openUrl(url);
  });
  return a;
}

function unofficial() {
  return el("p", { class: "fine" }, t("setup.unofficial"), link(t("setup.terms"), TERMS_URL));
}

function steps(phase: SetupPhase) {
  const order: [SetupPhase, string][] = [["token", t("setup.step.token")], ["disclose", t("setup.step.disclose")], ["pairing", t("setup.step.pairing")]];
  const at = order.findIndex(([p]) => p === phase);
  const ol = el("ol", { class: "steps" });
  order.forEach(([, label], i) => ol.append(el("li", { class: i === at ? "current" : i < at ? "done" : "" }, `${i + 1} ${label}`)));
  return ol;
}

function errorLine(text: string | null) {
  const p = el("p", { class: "error" }, text ? errorText(text) : "");
  p.setAttribute("role", "alert");
  p.hidden = !text;
  return p;
}

function tokenForm(onSaved?: () => void) {
  const form = el("form", { class: "token-form", autocomplete: "off" });
  const input = el("input", { type: "password", name: "token", placeholder: "mgst_…", spellcheck: false, maxLength: 80 });
  input.setAttribute("aria-label", t("setup.token.label"));
  const save = el("button", { type: "submit", class: "primary" }, t("setup.token.save"));
  const err = errorLine(null);
  form.append(el("div", { class: "row" }, input, save), err);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      await invoke("save_token", { token: input.value });
      input.value = "";
      err.hidden = true;
      onSaved?.();
    } catch (e) {
      err.textContent = errorText(e);
      err.hidden = false;
    }
  });
  // Typing goes to the panel only when it is the key window.
  input.addEventListener("mousedown", () => void invoke("focus_panel"));
  return form;
}

function officialToggle(settings: Settings) {
  const box = el("input", { type: "checkbox", checked: settings.official_app_data });
  box.addEventListener("change", () => void invoke("set_settings", { settings: { ...settings, official_app_data: box.checked } }));
  return el(
    "label",
    { class: "check" },
    box,
    el("span", {}, t("setup.official")),
  );
}

function tokenStep(s: Setup) {
  return [
    el("p", {}, t("setup.token.intro")),
    tokenForm(),
    errorLine(s.error),
    el("p", { class: "fine" }, t("setup.token.note")),
  ];
}

function discloseStep(s: Setup, settings: Settings) {
  const start = el("button", { type: "button", class: "primary", disabled: !acknowledged }, t("setup.start"));
  const ack = el("input", { type: "checkbox", checked: acknowledged });
  ack.addEventListener("change", () => {
    acknowledged = ack.checked;
    start.disabled = !acknowledged;
  });
  const choose = (value: typeof platform, label: string) => {
    const b = el("button", { type: "button", class: value === platform ? "seg on" : "seg" }, label);
    b.setAttribute("aria-pressed", String(value === platform));
    b.addEventListener("click", () => {
      platform = value;
      viewKey = "";
      if (last) renderSetup(last);
    });
    return b;
  };
  start.addEventListener("click", async () => {
    try {
      await invoke("start_pairing", { advertisement: platform });
    } catch (e) {
      err.textContent = errorText(e);
      err.hidden = false;
    }
  });
  const err = errorLine(s.error);
  return [
    el("h3", {}, t("setup.disclose.title")),
    el(
      "ul",
      { class: "disclose" },
      el("li", {}, t("setup.disclose.session")),
      el("li", {}, t("setup.disclose.history", { path: HISTORY_PATH })),
      el("li", {}, t("setup.disclose.stream")),
      el("li", {}, t("setup.disclose.bluetooth")),
    ),
    officialToggle(settings),
    el("p", { class: "label" }, t("setup.phone")),
    el("div", { class: "segmented" }, choose("name-only", "iPhone"), choose("name-and-service", "Android")),
    el("label", { class: "check" }, ack, el("span", {}, t("setup.ack"))),
    el("div", { class: "row end" }, start),
    err,
  ];
}

const BLUETOOTH = new Set(["advertising", "powered_on", "powered_off", "unauthorized", "unsupported", "transport error", "setup complete"]);

function pairingStep(s: Setup) {
  const name = s.gadget_name ?? t("setup.pairing.loading");
  const cancel = el("button", { type: "button" }, t("setup.pairing.stop"));
  cancel.addEventListener("click", () => void invoke("cancel_pairing"));
  const android = s.advertisement === "name-and-service";
  return [
    el("p", {}, t("setup.pairing.intro")),
    el("p", { class: "gadget-name" }, name),
    el("p", { class: "fine" }, t("setup.pairing.accept")),
    el("ul", { class: "progress" }),
    el("p", { class: "fine countdown" }),
    el(
      "p",
      { class: "fine" },
      android ? t("setup.pairing.android") : t("setup.pairing.androidHint"),
    ),
    el("div", { class: "row end" }, cancel),
  ];
}

/** Lines that change while pairing; updated in place so nothing flickers. */
function updatePairing(s: Setup, state: Record<string, unknown>) {
  const list = sheet.querySelector(".progress");
  if (list) {
    const items: [boolean, string][] = [];
    const bt = typeof state.bluetooth === "string" ? state.bluetooth : "";
    const btKey = `bt.${bt}`;
    items.push([bt === "advertising" || bt === "setup complete", BLUETOOTH.has(bt) ? t(btKey as Key) : t("bt.preparing")]);
    if (state.phone_connected || state.pairing_confirmed) items.push([true, t("setup.pairing.phone")]);
    if (state.pairing_confirmed) items.push([true, t("setup.pairing.confirmed")]);
    const html = items.map(([ok, t]) => `${ok ? "●" : "○"} ${t}`).join("\n");
    if (list.getAttribute("data-text") !== html) {
      list.setAttribute("data-text", html);
      list.replaceChildren(...items.map(([ok, t]) => el("li", { class: ok ? "ok" : "" }, t)));
    }
  }
  const countdown = sheet.querySelector(".countdown");
  if (countdown && s.started_at) {
    const left = Math.max(0, s.started_at + PAIRING_WINDOW_MS - Date.now());
    const m = Math.floor(left / 60000);
    const sec = Math.floor((left % 60000) / 1000);
    countdown.textContent = t("setup.pairing.left", { time: `${m}:${String(sec).padStart(2, "0")}` });
  }
}

function settingsSheet(settings: Settings, s: Setup | undefined) {
  const back = el("button", { type: "button" }, t("settings.back"));
  back.addEventListener("click", () => toggleSettings(false));
  const saved = el("p", { class: "fine" }, "");
  return [
    el("div", { class: "sheet-head" }, el("h2", {}, t("settings.title")), helpButton()),
    officialToggle(settings),
    el("h3", {}, t("settings.token")),
    el("p", { class: "fine" }, s?.has_token ? t("settings.tokenSaved") : t("settings.tokenMissing")),
    tokenForm(() => (saved.textContent = t("settings.saved"))),
    saved,
    unofficial(),
    el("div", { class: "row end" }, back),
  ];
}

export function renderSetup(snapshot: SetupSnapshot) {
  last = snapshot;
  const s = snapshot.setup;
  const settings = snapshot.settings ?? { official_app_data: false };
  const phase: SetupPhase = s?.phase ?? "none";
  const view = showingSettings ? "settings" : phase;
  if (island.dataset.sheet !== view) void invoke("ui_event", { name: `sheet:${view}` }).catch(() => {});
  island.dataset.sheet = view;
  if (view === "none") {
    if (!sheet.hidden) sheet.hidden = true;
    viewKey = "";
    window.clearInterval(countdownTimer);
    return;
  }
  const key = JSON.stringify([view, s?.gadget_name, s?.error, s?.has_token, s?.advertisement, settings, platform]);
  if (key !== viewKey) {
    viewKey = key;
    let body: Node[];
    if (view === "settings") body = settingsSheet(settings, s);
    else {
      const inner = phase === "token" ? tokenStep(s!) : phase === "disclose" ? discloseStep(s!, settings) : pairingStep(s!);
      body = [el("div", { class: "sheet-head" }, el("h2", {}, t("setup.title")), helpButton()), steps(phase), ...inner, unofficial()];
    }
    sheet.replaceChildren(...body);
    sheet.hidden = false;
    sheet.scrollTop = 0;
  }
  window.clearInterval(countdownTimer);
  if (view === "pairing" && s) {
    updatePairing(s, snapshot.state);
    countdownTimer = window.setInterval(() => last?.setup && updatePairing(last.setup, last.state), 1000);
  }
}
