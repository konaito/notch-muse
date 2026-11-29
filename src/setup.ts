import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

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
  const b = el("button", { type: "button", class: "icon-button help", title: "SDK トークンの取り方を開く" }, "?");
  b.setAttribute("aria-label", "SDK トークンの取り方を開く");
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
  return el("p", { class: "fine" }, "NotchMuse は Meta とは無関係の非公式アプリです。", link("SDK の規約", TERMS_URL));
}

function steps(phase: SetupPhase) {
  const order: [SetupPhase, string][] = [["token", "トークン"], ["disclose", "データの扱い"], ["pairing", "ペアリング"]];
  const at = order.findIndex(([p]) => p === phase);
  const ol = el("ol", { class: "steps" });
  order.forEach(([, label], i) => ol.append(el("li", { class: i === at ? "current" : i < at ? "done" : "" }, `${i + 1} ${label}`)));
  return ol;
}

function errorLine(text: string | null) {
  const p = el("p", { class: "error" }, text ?? "");
  p.setAttribute("role", "alert");
  p.hidden = !text;
  return p;
}

function tokenForm(onSaved?: () => void) {
  const form = el("form", { class: "token-form", autocomplete: "off" });
  const input = el("input", { type: "password", name: "token", placeholder: "mgst_…", spellcheck: false, maxLength: 80 });
  input.setAttribute("aria-label", "SDK トークン");
  const save = el("button", { type: "submit", class: "primary" }, "保存");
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
      err.textContent = String(e);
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
    el("span", {}, "公式 Muse アプリが入っていれば、そのキャッシュからアバターと会話の記録を読む（読むだけで、書き換えも送信もしません。オフでも使えます）"),
  );
}

function tokenStep(s: Setup) {
  return [
    el("p", {}, "Muse の SDK トークンを入れてください。トークンは gadgets.muse.ai の SDK tokens のページで、自分の Muse アカウントで作ります。"),
    tokenForm(),
    errorLine(s.error),
    el("p", { class: "fine" }, "トークンはこの Mac のキーチェーンにだけ保存し、ペアリングのときにスマートフォンの Muse アプリへ渡します。トークンは自分専用です。人に渡さないでください。"),
  ];
}

function discloseStep(s: Setup, settings: Settings) {
  const start = el("button", { type: "button", class: "primary", disabled: !acknowledged }, "ペアリングを始める");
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
      err.textContent = String(e);
      err.hidden = false;
    }
  });
  const err = errorLine(s.error);
  return [
    el("h3", {}, "NotchMuse がすること"),
    el(
      "ul",
      { class: "disclose" },
      el("li", {}, "Muse との会話は、Muse Gadget SDK の暗号化されたセッションで、Muse のサーバーとこの Mac のあいだを行き来します。"),
      el("li", {}, `会話の記録は、この Mac の ${HISTORY_PATH} に保存します（最大2000件、本人だけが読める権限）。NotchMuse が会話をほかの場所へ送ることはありません。`),
      el("li", {}, "返事を受け取るために、SDK に API の無い Muse の受信ストリームを使います。Muse 側の変更で動かなくなることがあります。"),
      el("li", {}, "Bluetooth は、このあとのペアリングのあいだだけ使います。"),
    ),
    officialToggle(settings),
    el("p", { class: "label" }, "スマートフォン"),
    el("div", { class: "segmented" }, choose("name-only", "iPhone"), choose("name-and-service", "Android")),
    el("label", { class: "check" }, ack, el("span", {}, "読んだうえで、この Mac をガジェットとしてペアリングする")),
    el("div", { class: "row end" }, start),
    err,
  ];
}

const BLUETOOTH: Record<string, string> = {
  advertising: "Bluetooth でスマートフォンを待っています",
  powered_on: "Bluetooth の準備ができました",
  powered_off: "Bluetooth がオフです。コントロールセンターでオンにしてください",
  unauthorized: "Bluetooth の許可がありません。システム設定 → プライバシーとセキュリティ → Bluetooth で NotchMuse を許可してください",
  unsupported: "この Mac は Bluetooth LE の周辺機器になれません",
  "transport error": "Bluetooth の部品が止まりました",
  "setup complete": "ペアリングが終わりました",
};

function pairingStep(s: Setup) {
  const name = s.gadget_name ?? "（名前を読み込み中）";
  const cancel = el("button", { type: "button" }, "止める");
  cancel.addEventListener("click", () => void invoke("cancel_pairing"));
  const android = s.advertisement === "name-and-service";
  return [
    el("p", {}, "スマートフォンの Muse アプリで、設定 → デバイス → デバイスを追加 を開き、次の名前を選んでください。"),
    el("p", { class: "gadget-name" }, name),
    el("p", { class: "fine" }, "コミュニティのデバイスについての確認が出たら受け入れ、ネットワークは「今の接続を使う」を選びます。"),
    el("ul", { class: "progress" }),
    el("p", { class: "fine countdown" }),
    el(
      "p",
      { class: "fine" },
      android
        ? "Android 向けに、名前とサービスを一緒に知らせています。"
        : "Android で名前が出ないときは、止めてから Android を選んでやり直してください。",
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
    items.push([bt === "advertising" || bt === "setup complete", BLUETOOTH[bt] ?? "Bluetooth を準備しています"]);
    if (state.phone_connected || state.pairing_confirmed) items.push([true, "スマートフォンがつながりました"]);
    if (state.pairing_confirmed) items.push([true, "Muse が確認しました。つないでいます"]);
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
    countdown.textContent = `あと ${m}:${String(sec).padStart(2, "0")} で待つのをやめます`;
  }
}

function settingsSheet(settings: Settings, s: Setup | undefined) {
  const back = el("button", { type: "button" }, "戻る");
  back.addEventListener("click", () => toggleSettings(false));
  const saved = el("p", { class: "fine" }, "");
  return [
    el("div", { class: "sheet-head" }, el("h2", {}, "設定"), helpButton()),
    officialToggle(settings),
    el("h3", {}, "SDK トークン"),
    el("p", { class: "fine" }, s?.has_token ? "キーチェーンに保存してあります。入れ直すと置き換えます。" : "まだ保存していません。"),
    tokenForm(() => (saved.textContent = "保存しました")),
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
      body = [el("div", { class: "sheet-head" }, el("h2", {}, "NotchMuse をつなぐ"), helpButton()), steps(phase), ...inner, unofficial()];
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
