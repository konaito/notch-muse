/**
 * Every string the page shows, in Japanese and English. The language comes
 * from macOS's preferred languages (sent by Rust): Japanese for "ja", English
 * otherwise. A plain dictionary: about ninety strings, two languages, one
 * placeholder ({n}, {name}, {detail}); a library would add more than it saves.
 */

const ja = {
  // Panel
  "panel.placeholder": "Muse に話しかける",
  "panel.newMessages": "新しいメッセージ",
  "panel.empty": "Muse はこの Mac に住んでいます。話しかけると、ここに返事が届きます。",
  "panel.openMuse": "Muse を開く",
  "panel.settings": "設定",
  "panel.hotkeyTaken": "このホットキーは別のアプリが使っています",
  "panel.hotkeyHint": "{key} で開く・たたむ",
  "panel.sendHint": "return キーで送信、shift + return で改行",
  "panel.displayLabel": "NotchMuse の表示",
  "panel.displayImage": "画像",
  "panel.displayAlt": "Muse の表示",
  "peek.displayUpdated": "Muse が表示を更新しました",
  "peek.idle": "Muse はこの Mac に住んでいます",

  // Right side of the notch
  "status.connecting": "接続中",
  "status.reconnecting": "再接続中",
  "status.offline": "停止中",
  "status.thinking": "考え中",
  "status.unread": "新着",
  "status.idle": "待機中",
  "status.notConnected": "未接続",
  "status.pairing": "ペアリング中",
  "status.otherGadget": "別の muse-mac が動いています",
  "status.notInstalled": "ガジェット未導入",
  "status.approvals": "承認待ち {n}件",
  "status.approvalsTitle": "公式の Muse で承認する",

  // Pending approvals listed in the panel
  "approvals.label": "承認待ちの一覧",
  "approvals.untitled": "承認のお願い",
  "approvals.minutes": "残り {n}分",
  "approvals.hours": "残り {h}時間{m}分",
  "approvals.underMinute": "残り1分未満",
  "approvals.expired": "期限切れ",
  "approvals.hint": "押すと公式の Muse を開きます。承認と拒否はそちらで行います",

  // agent.status activity codes
  "activity.online": "待機中",
  "activity.idle": "待機中",
  "activity.working": "作業中",
  "activity.responding": "返事を書いています",
  "activity.composing": "返事を書いています",
  "activity.thinking": "考え中",
  "activity.researching": "調べています",
  "activity.planning": "計画しています",
  "activity.processing": "処理しています",
  "activity.generating": "作っています",
  "activity.executing": "実行しています",
  "activity.compacting": "記憶を整理しています",
  "activity.making_something": "何か作っています",
  "activity.waiting_for_subagents": "サブエージェント待ち",
  "activity.needs_approval": "承認待ち",
  "activity.waiting_for_user": "あなたの返事待ち",
  "activity.out_of_credits": "クレジット切れ",
  "activity.milestone": "レベルアップ",
  "activity.connecting": "接続中",
  "activity.waking": "起きています",
  "activity.resetting": "リセット中",
  "activity.paused": "一時停止中",
  "activity.disconnected": "切断",
  "activity.connection_error": "接続エラー",
  "activity.listening": "聞いています",
  "activity.speaking": "話しています",

  // First-run form
  "setup.title": "NotchMuse をつなぐ",
  "setup.help": "SDK トークンの取り方を開く",
  "setup.step.token": "トークン",
  "setup.step.disclose": "データの扱い",
  "setup.step.pairing": "ペアリング",
  "setup.unofficial": "NotchMuse は Meta とは無関係の非公式アプリです。",
  "setup.terms": "SDK の規約",
  "setup.token.intro": "Muse の SDK トークンを入れてください。トークンは gadgets.muse.ai の SDK tokens のページで、自分の Muse アカウントで作ります。",
  "setup.token.label": "SDK トークン",
  "setup.token.save": "保存",
  "setup.token.note": "トークンはこの Mac のキーチェーンにだけ保存し、ペアリングのときにスマートフォンの Muse アプリへ渡します。トークンは自分専用です。人に渡さないでください。",
  "setup.disclose.title": "NotchMuse がすること",
  "setup.disclose.session": "Muse との会話は、Muse Gadget SDK の暗号化されたセッションで、Muse のサーバーとこの Mac のあいだを行き来します。",
  "setup.disclose.history": "会話の記録は、この Mac の {path} に保存します（最大2000件、本人だけが読める権限）。NotchMuse が会話をほかの場所へ送ることはありません。",
  "setup.disclose.stream": "返事を受け取るために、SDK に API の無い Muse の受信ストリームを使います。Muse 側の変更で動かなくなることがあります。",
  "setup.disclose.bluetooth": "Bluetooth は、このあとのペアリングのあいだだけ使います。",
  "setup.official": "公式 Muse アプリが入っていれば、そのキャッシュからアバターと会話の記録を読む（読むだけで、書き換えも送信もしません。オフでも使えます）",
  "setup.phone": "スマートフォン",
  "setup.ack": "読んだうえで、この Mac をガジェットとしてペアリングする",
  "setup.start": "ペアリングを始める",
  "setup.pairing.intro": "スマートフォンの Muse アプリで、設定 → デバイス → デバイスを追加 を開き、次の名前を選んでください。",
  "setup.pairing.loading": "（名前を読み込み中）",
  "setup.pairing.accept": "コミュニティのデバイスについての確認が出たら受け入れ、ネットワークは「今の接続を使う」を選びます。",
  "setup.pairing.android": "Android 向けに、名前とサービスを一緒に知らせています。",
  "setup.pairing.androidHint": "Android で名前が出ないときは、止めてから Android を選んでやり直してください。",
  "setup.pairing.stop": "止める",
  "setup.pairing.left": "あと {time} で待つのをやめます",
  "setup.pairing.phone": "スマートフォンがつながりました",
  "setup.pairing.confirmed": "Muse が確認しました。つないでいます",
  "bt.advertising": "Bluetooth でスマートフォンを待っています",
  "bt.powered_on": "Bluetooth の準備ができました",
  "bt.powered_off": "Bluetooth がオフです。コントロールセンターでオンにしてください",
  "bt.unauthorized": "Bluetooth の許可がありません。システム設定 → プライバシーとセキュリティ → Bluetooth で NotchMuse を許可してください",
  "bt.unsupported": "この Mac は Bluetooth LE の周辺機器になれません",
  "bt.transport error": "Bluetooth の部品が止まりました",
  "bt.setup complete": "ペアリングが終わりました",
  "bt.preparing": "Bluetooth を準備しています",

  // Settings sheet
  "settings.title": "設定",
  "settings.token": "SDK トークン",
  "settings.tokenSaved": "キーチェーンに保存してあります。入れ直すと置き換えます。",
  "settings.tokenMissing": "まだ保存していません。",
  "settings.saved": "保存しました",
  "settings.back": "戻る",

  // Errors (codes from Rust)
  "error.token_shape": "SDK トークンの形が違います。mgst_ で始まる48文字です",
  "error.keychain_write": "キーチェーンに保存できませんでした",
  "error.keychain_read": "キーチェーンから SDK トークンを読めませんでした。入れ直してください",
  "error.no_token": "SDK トークンがまだありません",
  "error.already_paired": "この Mac はもうペアリングしてあります",
  "error.window_closed": "10分のあいだにペアリングが終わらなかったので止めました。もう一度始められます",
  "error.native_missing": "Bluetooth の部品が入っていません。scripts/install.sh をもう一度実行してください",
  "error.pairing_stopped": "ペアリングが途中で止まりました。もう一度始められます",
  "error.pairing_stopped_detail": "ペアリングが止まりました: {detail}",
  "error.send_length": "メッセージは1〜2000文字にしてください",
  "error.not_connected": "Muse とまだつながっていません",
  "error.send_failed": "送信できませんでした",
  "error.unknown": "うまくいきませんでした",
};

export type Key = keyof typeof ja;

const en: Record<Key, string> = {
  "panel.placeholder": "Message Muse",
  "panel.newMessages": "New messages",
  "panel.empty": "Muse lives on this Mac. Say something and the reply shows up here.",
  "panel.openMuse": "Open Muse",
  "panel.settings": "Settings",
  "panel.hotkeyTaken": "Another app is using this shortcut",
  "panel.hotkeyHint": "{key} opens and closes NotchMuse",
  "panel.sendHint": "Press Return to send, Shift-Return for a new line",
  "panel.displayLabel": "On NotchMuse",
  "panel.displayImage": "Image",
  "panel.displayAlt": "Shown by Muse",
  "peek.displayUpdated": "Muse updated the display",
  "peek.idle": "Muse lives on this Mac",

  "status.connecting": "Connecting",
  "status.reconnecting": "Reconnecting",
  "status.offline": "Stopped",
  "status.thinking": "Thinking",
  "status.unread": "New",
  "status.idle": "Idle",
  "status.notConnected": "Not connected",
  "status.pairing": "Pairing",
  "status.otherGadget": "Another muse-mac is running",
  "status.notInstalled": "Gadget not installed",
  "status.approvals": "{n} to approve",
  "status.approvalsTitle": "Approve in Muse",

  "approvals.label": "Pending approvals",
  "approvals.untitled": "Approval request",
  "approvals.minutes": "{n} min left",
  "approvals.hours": "{h} h {m} min left",
  "approvals.underMinute": "Under a minute left",
  "approvals.expired": "Expired",
  "approvals.hint": "Click to open the official Muse app, where you approve or deny",

  "activity.online": "Idle",
  "activity.idle": "Idle",
  "activity.working": "Working",
  "activity.responding": "Replying",
  "activity.composing": "Writing",
  "activity.thinking": "Thinking",
  "activity.researching": "Researching",
  "activity.planning": "Planning",
  "activity.processing": "Processing",
  "activity.generating": "Generating",
  "activity.executing": "Running",
  "activity.compacting": "Tidying memory",
  "activity.making_something": "Making something",
  "activity.waiting_for_subagents": "Waiting for subagents",
  "activity.needs_approval": "Needs approval",
  "activity.waiting_for_user": "Waiting for you",
  "activity.out_of_credits": "Out of credits",
  "activity.milestone": "Leveled up",
  "activity.connecting": "Connecting",
  "activity.waking": "Waking up",
  "activity.resetting": "Resetting",
  "activity.paused": "Paused",
  "activity.disconnected": "Disconnected",
  "activity.connection_error": "Connection error",
  "activity.listening": "Listening",
  "activity.speaking": "Speaking",

  "setup.title": "Connect NotchMuse",
  "setup.help": "How to get an SDK token",
  "setup.step.token": "Token",
  "setup.step.disclose": "Your data",
  "setup.step.pairing": "Pairing",
  "setup.unofficial": "NotchMuse is an unofficial app, not affiliated with Meta.",
  "setup.terms": "SDK terms",
  "setup.token.intro": "Enter your Muse SDK token. Create one with your Muse account on the SDK tokens page at gadgets.muse.ai.",
  "setup.token.label": "SDK token",
  "setup.token.save": "Save",
  "setup.token.note": "Your token is stored only in this Mac's keychain and is passed to the Muse app on your phone during pairing. It's for you alone; don't share it.",
  "setup.disclose.title": "What NotchMuse does",
  "setup.disclose.session": "Your conversations travel between Muse and this Mac over the Muse Gadget SDK's encrypted session.",
  "setup.disclose.history": "Conversation history is saved on this Mac in {path} (up to 2,000 messages, readable only by you). NotchMuse never sends your conversations anywhere else.",
  "setup.disclose.stream": "Replies arrive on a Muse stream that the SDK has no API for, so a change on Muse's side may stop them.",
  "setup.disclose.bluetooth": "Bluetooth is used only during the pairing that follows.",
  "setup.official": "If the official Muse app is installed, read its avatar and conversation history from its cache (read only, never changed or sent; optional)",
  "setup.phone": "Phone",
  "setup.ack": "I've read this. Pair this Mac as a gadget.",
  "setup.start": "Start pairing",
  "setup.pairing.intro": "In the Muse app on your phone, open Settings > Devices > Add Device and choose this name:",
  "setup.pairing.loading": "(loading name)",
  "setup.pairing.accept": "Accept the community device prompt, then choose Use current connection.",
  "setup.pairing.android": "Advertising the name and service together for Android.",
  "setup.pairing.androidHint": "If the name doesn't appear on Android, stop and start again with Android selected.",
  "setup.pairing.stop": "Stop",
  "setup.pairing.left": "Stops waiting in {time}",
  "setup.pairing.phone": "Phone connected",
  "setup.pairing.confirmed": "Muse confirmed. Connecting…",
  "bt.advertising": "Waiting for your phone over Bluetooth",
  "bt.powered_on": "Bluetooth is ready",
  "bt.powered_off": "Bluetooth is off. Turn it on in Control Center.",
  "bt.unauthorized": "NotchMuse can't use Bluetooth. Allow it in System Settings > Privacy & Security > Bluetooth.",
  "bt.unsupported": "This Mac can't act as a Bluetooth LE peripheral",
  "bt.transport error": "The Bluetooth helper stopped",
  "bt.setup complete": "Pairing finished",
  "bt.preparing": "Preparing Bluetooth",

  "settings.title": "Settings",
  "settings.token": "SDK token",
  "settings.tokenSaved": "Saved in your keychain. Saving a new one replaces it.",
  "settings.tokenMissing": "Not saved yet.",
  "settings.saved": "Saved",
  "settings.back": "Back",

  "error.token_shape": "That doesn't look like an SDK token. It starts with mgst_ and is 48 characters long.",
  "error.keychain_write": "Couldn't save to your keychain",
  "error.keychain_read": "Couldn't read your SDK token from the keychain. Enter it again.",
  "error.no_token": "Enter your SDK token first",
  "error.already_paired": "This Mac is already paired",
  "error.window_closed": "Pairing didn't finish within 10 minutes, so it stopped. You can start again.",
  "error.native_missing": "The Bluetooth helper isn't installed. Run scripts/install.sh again.",
  "error.pairing_stopped": "Pairing stopped. You can start again.",
  "error.pairing_stopped_detail": "Pairing stopped: {detail}",
  "error.send_length": "Messages must be 1 to 2,000 characters",
  "error.not_connected": "Not connected to Muse yet",
  "error.send_failed": "Couldn't send",
  "error.unknown": "Something went wrong",
};

let table: Record<Key, string> = ja;
export let lang: "ja" | "en" = "ja";

export function setLang(preferred: string | null | undefined) {
  lang = (preferred ?? "").toLowerCase().startsWith("ja") ? "ja" : "en";
  table = lang === "ja" ? ja : en;
  document.documentElement.lang = lang;
}

export function t(key: Key, vars: Record<string, string | number> = {}): string {
  return table[key].replace(/\{(\w+)\}/g, (_, name) => String(vars[name] ?? ""));
}

export function has(key: string): key is Key {
  return key in ja;
}

/** Rust returns error codes ("token_shape", "pairing_stopped_detail:…"); show them in the current language. */
export function errorText(error: unknown): string {
  const raw = String(error ?? "");
  const [code, ...rest] = raw.split(":");
  const key = `error.${code}`;
  if (!has(key)) return t("error.unknown");
  return t(key, { detail: rest.join(":").trim() });
}

export const dictionaries = { ja, en };
