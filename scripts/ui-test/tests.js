// UI tests run inside the page. Each returns { name, ok, detail }.
window.__runTests = async function () {
  if (document.documentElement.lang === "en") return window.__runEnglishTests();
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const frame = () => new Promise((r) => requestAnimationFrame(() => r()));
  const thread = document.querySelector(".thread");
  const open = () => { __mock.emit("notch://hover", true); __mock.emit("notch://mode", "expanded"); };
  const close = () => { __mock.emit("notch://hover", false); __mock.emit("notch://mode", "collapsed"); };
  const gap = () => Math.round(thread.scrollHeight - thread.scrollTop - thread.clientHeight);
  const results = [];

  // Reopening after reading old messages and a new reply must start at the bottom,
  // already on the first frame after opening.
  open();
  await sleep(1000);
  thread.scrollTop = 0;
  thread.dispatchEvent(new Event("scroll"));
  await sleep(100);
  close();
  await sleep(1300);
  const snap = __mock.snap;
  snap.messages = [...snap.messages, { key: "t:new", role: "muse", text: "新しい返事です。", status: "done", at: 99, mine: true }];
  __mock.emit("muse://update", snap);
  await sleep(300);
  open();
  await frame();
  const firstFrameGap = gap();
  await sleep(800);
  const settledGap = gap();
  results.push({ name: "reopen starts and stays at the bottom", ok: firstFrameGap <= 2 && settledGap <= 2, detail: { firstFrameGap, settledGap, scrollHeight: thread.scrollHeight } });

  // While reading older messages, a streamed reply must not pull the view down.
  thread.scrollTop = 0;
  thread.dispatchEvent(new Event("scroll"));
  await sleep(100);
  snap.messages = [...snap.messages, { key: "t:stream", role: "muse", text: "流れてくる", status: "streaming", at: 100, mine: true }];
  __mock.emit("muse://update", snap);
  await sleep(200);
  const pill = document.querySelector(".new-messages");
  results.push({ name: "reading older messages is not interrupted", ok: thread.scrollTop < 5 && !!pill && !pill.hidden, detail: { scrollTop: thread.scrollTop, pill: !!pill && !pill.hidden } });

  // At the bottom, a streamed reply is followed.
  pill?.click();
  await sleep(100);
  snap.messages = snap.messages.map((m) => (m.key === "t:stream" ? { ...m, text: m.text + "続き。".repeat(40) } : m));
  __mock.emit("muse://update", snap);
  await sleep(200);
  results.push({ name: "following the bottom while a reply streams", ok: gap() <= 2, detail: { gap: gap() } });

  // Markdown: headings, lists, code, tables, links; scripts removed.
  snap.messages = [...snap.messages, { key: "t:md", role: "muse", text: "# 見出し\n\n- a\n- **b**\n\n`x` と\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n[link](https://example.com)\n\n<img src=x onerror=alert(1)><script>alert(1)</script>", status: "done", at: 101, mine: true }];
  __mock.emit("muse://update", snap);
  await sleep(200);
  const md = [...document.querySelectorAll(".msg.muse")].pop();
  const ok = md && md.querySelector("h1") && md.querySelector("ul li strong") && md.querySelector("pre code") && md.querySelector("table td") && md.querySelector("a[href='https://example.com']") && !md.querySelector("script") && !md.querySelector("[onerror]");
  results.push({ name: "markdown renders and is sanitized", ok: !!ok, detail: { html: md ? md.innerHTML.slice(0, 160) : null } });
  // Link cards: the backend turns Muse's link cards into "[title](<url>)" or "<url>" (src-tauri endo::presentation_links).
  snap.messages = [...snap.messages, { key: "t:card", role: "muse", text: "これだね：\n\n[Someone \\(@someone\\) on X](<https://x.com/someone/status/1>)\n\n<https://example.com/a_(b)>", status: "done", at: 101.5, mine: true }];
  __mock.emit("muse://update", snap);
  await sleep(200);
  const card = [...document.querySelectorAll(".msg.muse")].pop();
  const links = card ? [...card.querySelectorAll("a[href]")].map((a) => [a.textContent, a.getAttribute("href")]) : [];
  const want = [["Someone (@someone) on X", "https://x.com/someone/status/1"], ["https://example.com/a_(b)", "https://example.com/a_(b)"]];
  results.push({ name: "link cards show as links", ok: JSON.stringify(links) === JSON.stringify(want), detail: { links } });
  // History from the official app can arrive later but older; it must sit in time order.
  snap.messages = [{ key: "endo:old", role: "you", text: "電話から送った古い文", status: "done", at: -5, mine: null }, ...snap.messages];
  __mock.emit("muse://update", snap);
  await sleep(200);
  const firstMsg = thread.querySelector(".msg");
  results.push({ name: "older history is placed in time order", ok: !!firstMsg && firstMsg.textContent.includes("電話から送った古い文"), detail: { first: firstMsg ? firstMsg.textContent.slice(0, 20) : null } });
  // Replies to other devices look like any other reply: no label, no separate style.
  snap.messages = [...snap.messages, { key: "t:phone", role: "muse", text: "電話への返事", status: "done", at: 102, mine: false }];
  __mock.emit("muse://update", snap);
  await sleep(200);
  const phone = [...document.querySelectorAll(".msg.muse")].find((el) => el.textContent.includes("電話への返事"));
  results.push({ name: "replies to other devices are not set apart", ok: !!phone && !phone.classList.contains("other") && !document.body.textContent.includes("別の端末"), detail: { classes: phone ? phone.className : null } });

  // Hover opens without focus; a click on the open panel (not on text being selected)
  // puts the caret in the input in one go.
  close();
  await sleep(600);
  open();
  await sleep(600);
  const hoverFocus = document.activeElement === document.querySelector(".composer [name=text]");
  document.querySelector(".top").dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  document.querySelector(".top").dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
  document.querySelector(".top").click();
  await sleep(100);
  const clickFocus = document.activeElement === document.querySelector(".composer [name=text]");
  const focusCalls = __mock.calls.filter((c) => c.cmd === "focus_panel").length;
  document.querySelector(".composer [name=text]").blur();
  results.push({ name: "clicking the open panel focuses the input; hover does not", ok: !hoverFocus && clickFocus && focusCalls > 0, detail: { hoverFocus, clickFocus, focusCalls } });

  // Opened (or held open) by a click: a second click on the notch row closes it.
  // Clicks in the conversation and the composer keep it open.
  {
    const top = document.querySelector(".top");
    const field = document.querySelector(".composer [name=text]");
    const press = async (el) => { el.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true })); el.dispatchEvent(new MouseEvent("mouseup", { bubbles: true })); await sleep(100); };
    const mode = () => document.getElementById("island").dataset.mode;
    const releases = () => __mock.calls.filter((c) => c.cmd === "release_panel").length;
    close();
    await sleep(600);
    // (a) click opens, clicks inside keep it, a click on the row closes it.
    await press(top);
    const openedByClick = mode();
    await press(thread.querySelector(".msg"));
    await press(field);
    const afterInside = mode();
    const releasesBefore = releases();
    await press(top);
    const afterRowClick = mode();
    const released = releases() - releasesBefore;
    results.push({ name: "a click-opened panel closes on a click on the notch row, not inside", ok: openedByClick === "expanded" && afterInside === "expanded" && afterRowClick === "collapsed" && released === 1 && document.activeElement !== field, detail: { openedByClick, afterInside, afterRowClick, released } });
    // (b) hover opened: the first click holds it open and focuses the input, the next closes.
    await sleep(600);
    open();
    await sleep(600);
    // A real click on the notch row lands in .top: nothing laid over it takes the click,
    // with the conversation or with the settings sheet showing.
    const rowHits = () => {
      const r = document.getElementById("island").getBoundingClientRect();
      const y = r.top + top.getBoundingClientRect().height / 2;
      return [0.02, 0.1, 0.5, 0.9, 0.98].map((f) => {
        const el = document.elementFromPoint(r.left + r.width * f, y);
        return { f, inTop: !!el?.closest(".top"), el: el ? `${el.tagName.toLowerCase()}.${el.className}` : null };
      });
    };
    const hitsChat = rowHits();
    document.querySelector(".settings-button").click();
    await sleep(100);
    const sheetShown = document.getElementById("island").dataset.sheet;
    const hitsSheet = rowHits();
    document.querySelector(".settings-button").click();
    await sleep(100);
    results.push({ name: "a click on the notch row lands in .top, also over the settings sheet", ok: [...hitsChat, ...hitsSheet].every((h) => h.inTop) && sheetShown === "settings", detail: { sheetShown, hitsChat, hitsSheet } });
    await press(top);
    const heldMode = mode();
    const heldFocus = document.activeElement === field;
    await press(top);
    const secondMode = mode();
    results.push({ name: "hover-opened: the first row click holds it, the second closes", ok: heldMode === "expanded" && heldFocus && secondMode === "collapsed", detail: { heldMode, heldFocus, secondMode } });
    // (c) closed another way (Esc), the next hover-open starts fresh: a row click does not close it.
    await sleep(600);
    await press(top);
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await sleep(100);
    const escMode = mode();
    await sleep(600);
    open();
    await sleep(600);
    await press(top);
    const freshMode = mode();
    results.push({ name: "after Esc, a hover-open does not close on its first row click", ok: escMode === "collapsed" && freshMode === "expanded", detail: { escMode, freshMode } });
    field.blur();
  }

  // ---------- First-run form and the notch's left side ----------
  const sheet = document.querySelector(".sheet");
  const island = document.getElementById("island");
  const visible = (el) => !!el && getComputedStyle(el).visibility !== "hidden" && getComputedStyle(el).display !== "none" && !el.closest("[hidden]");
  const calls = (cmd) => __mock.calls.filter((c) => c.cmd === cmd);
  const update = async (patch) => { Object.assign(snap, patch); __mock.emit("muse://update", snap); await sleep(150); };

  // Clicking the avatar opens Muse and leaves the panel as it is.
  const modeBefore = island.dataset.mode;
  const avatar = document.querySelector(".avatar");
  avatar.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  avatar.click();
  await sleep(100);
  results.push({ name: "avatar opens Muse without toggling the panel", ok: calls("open_muse").length === 1 && island.dataset.mode === modeBefore, detail: { open_muse: calls("open_muse").length, mode: island.dataset.mode } });

  // No pairing, no token: the form replaces the conversation, with a help button and the unofficial notice.
  await update({ backend: "setup", state: { connection: "not paired" }, setup: { phase: "token", has_token: false, gadget_name: "MuseGadgetA1B2C3", error: null, advertisement: null, started_at: 0 } });
  const help = sheet.querySelector("button.help");
  results.push({ name: "unpaired shows the token form in place of the chat", ok: visible(sheet) && !visible(thread) && !visible(document.querySelector(".composer")) && !!sheet.querySelector("input[type=password]") && sheet.textContent.includes("Meta とは無関係の非公式アプリ"), detail: { sheet: visible(sheet), thread: visible(thread), status: document.querySelector(".status-text").textContent } });
  help?.click();
  await sleep(50);
  const opened = __mock.calls.filter((c) => c.cmd === "plugin:opener|open_url").map((c) => c.args.url);
  results.push({ name: "help button is labelled and opens the SDK token page", ok: !!help && help.getAttribute("aria-label") === "SDK トークンの取り方を開く" && help.offsetWidth >= 24 && opened.includes("https://gadgets.muse.ai/settings/sdk-tokens"), detail: { label: help?.getAttribute("aria-label"), width: help?.offsetWidth, opened } });

  // Token saved: the disclosure comes before pairing; the start button waits for the checkbox.
  await update({ setup: { ...snap.setup, phase: "disclose", has_token: true } });
  const start = [...sheet.querySelectorAll("button")].find((b) => b.textContent === "ペアリングを始める");
  const disabledFirst = !!start?.disabled;
  sheet.querySelector(".check input[type=checkbox]:not(:checked)") && [...sheet.querySelectorAll(".check input")].pop().click();
  [...sheet.querySelectorAll("button.seg")].find((b) => b.textContent === "Android")?.click();
  await sleep(50);
  const start2 = [...sheet.querySelectorAll("button")].find((b) => b.textContent === "ペアリングを始める");
  start2?.click();
  await sleep(50);
  const pair = calls("start_pairing").pop();
  results.push({ name: "disclosure precedes pairing and picks the advertisement", ok: disabledFirst && !start2.disabled && pair?.args.advertisement === "name-and-service" && sheet.textContent.includes("history.json"), detail: { disabledFirst, pair: pair?.args } });

  // Pairing: the gadget name to pick in the phone app, and progress from /state.
  await update({ state: { connection: "ready to pair", bluetooth: "advertising" }, setup: { ...snap.setup, phase: "pairing", advertisement: "name-and-service", started_at: Date.now() } });
  const name = sheet.querySelector(".gadget-name")?.textContent;
  results.push({ name: "pairing shows the gadget name and progress", ok: name === "MuseGadgetA1B2C3" && sheet.textContent.includes("Bluetooth でスマートフォンを待っています") && /あと \d+:\d\d/.test(sheet.textContent), detail: { name, status: document.querySelector(".status-text").textContent } });

  // Paired and connected: chat again. Losing the connection says "再接続中", not the form.
  await update({ backend: "running", state: { connection: "connected" }, setup: { ...snap.setup, phase: "none" } });
  const chatBack = visible(thread) && !visible(sheet);
  await update({ state: { connection: "connecting" } });
  const label = document.querySelector(".status-text").textContent;
  results.push({ name: "paired shows chat; a lost connection says 再接続中", ok: chatBack && !visible(sheet) && label === "再接続中", detail: { chatBack, label } });

  // Settings: official app data toggle, off by default for a fresh install.
  document.querySelector(".settings-button").click();
  await sleep(50);
  const toggle = sheet.querySelector(".check input");
  const offByDefault = !!toggle && !toggle.checked;
  toggle?.click();
  await sleep(50);
  const set = calls("set_settings").pop();
  document.querySelector(".settings-button").click();
  await sleep(50);
  results.push({ name: "settings toggles reading the official app's data", ok: offByDefault && set?.args.settings.official_app_data === true && !visible(sheet), detail: { offByDefault, set: set?.args } });

  // ---------- Right side: activity, approvals, unread ----------
  const rightLabel = () => document.querySelector(".status-text").textContent;
  close();
  await sleep(600);
  await update({ state: { connection: "connected" }, activity_code: "waiting_for_subagents", pending_approvals: 0 });
  const activityLabel = rightLabel();
  const busy = island.dataset.status;
  await update({ activity_code: "online", activity: "online", activity_at: Date.now() });
  const idleLabel = rightLabel();
  const idleMark = island.dataset.status;
  results.push({ name: "right side shows Muse's activity", ok: activityLabel === "サブエージェント待ち" && busy === "thinking" && idleLabel === "待機中" && idleMark === "idle", detail: { activityLabel, busy, idleLabel, idleMark } });

  // A reply that reached another device marks unread; approvals take priority over it.
  snap.messages = [...snap.messages, { key: "t:other", role: "muse", text: "ほかの端末への返事", status: "done", at: 200, mine: false }];
  await update({});
  const unreadStatus = island.dataset.status;
  await update({ pending_approvals: 2 });
  const approvalStatus = island.dataset.status;
  const approvalLabel = rightLabel();
  const badge = document.querySelector(".status").dataset.count;
  const before = calls("open_muse").length;
  const st = document.querySelector(".status-text");
  st.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
  st.click();
  await sleep(50);
  results.push({ name: "approvals outrank unread and open Muse", ok: unreadStatus === "unread" && approvalStatus === "approval" && approvalLabel === "承認待ち 2件" && badge === "2" && calls("open_muse").length === before + 1, detail: { unreadStatus, approvalStatus, approvalLabel, badge } });

  // Opening the panel at the bottom clears unread.
  await update({ pending_approvals: 0 });
  const stillUnread = island.dataset.status;
  open();
  await sleep(600);
  const afterOpen = island.dataset.status;
  // A reply to this Mac does not mark unread.
  close();
  await sleep(600);
  snap.messages = [...snap.messages, { key: "t:mine", role: "muse", text: "この Mac への返事", status: "done", at: 300, mine: true }];
  await update({});
  results.push({ name: "unread clears when seen; this Mac's replies do not mark it", ok: stillUnread === "unread" && afterOpen !== "unread" && island.dataset.status !== "unread", detail: { stillUnread, afterOpen, now: island.dataset.status } });

  // The open panel lists each pending approval: what Muse asks (with its name in
  // place of {assistant}), the app, and the time left. A row opens Muse.
  const list = document.querySelector(".approvals");
  const now = Date.now();
  await update({
    state: { connection: "connected", muse_name: "Mia" },
    pending_approvals: 2,
    approvals: [
      { id: "apr-1", title: "Allow {assistant} to place a trade with Robinhood?", app: "Robinhood", expires_at: now + 8.5 * 60000, requested_at: now - 60000 },
      { id: "apr-2", title: null, app: null, expires_at: now - 1000, requested_at: now - 700000 },
    ],
  });
  open();
  await sleep(600);
  const rows = [...list.querySelectorAll(".approval")];
  const rowRead = rows.map((r) => ({ id: r.dataset.approvalId, expired: r.dataset.expired, title: r.querySelector(".approval-title")?.textContent, meta: r.querySelector(".approval-meta")?.textContent ?? null }));
  const listShown = visible(list) && list.getBoundingClientRect().height > 0;
  const threadBelow = list.getBoundingClientRect().bottom <= document.querySelector(".thread").getBoundingClientRect().top + 1;
  const opensBefore = calls("open_muse").length;
  rows[0]?.querySelector("button").dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
  rows[0]?.querySelector("button").click();
  await sleep(50);
  const rowOpened = calls("open_muse").length === opensBefore + 1;
  const stillOpen = island.dataset.mode === "expanded";
  await update({ pending_approvals: 0, approvals: [] });
  const listGone = !visible(list) && list.querySelectorAll(".approval").length === 0;
  close();
  await sleep(600);
  results.push({
    name: "panel lists pending approvals with app and time left; a row opens Muse",
    ok: listShown && threadBelow && rows.length === 2 &&
      rowRead[0].id === "apr-1" && rowRead[0].title === "Allow Mia to place a trade with Robinhood?" && rowRead[0].meta === "Robinhood · 残り 8分" && rowRead[0].expired === "false" &&
      rowRead[1].title === "承認のお願い" && rowRead[1].meta === "期限切れ" && rowRead[1].expired === "true" &&
      rowOpened && stillOpen && listGone,
    detail: { listShown, threadBelow, rowRead, rowOpened, stillOpen, listGone },
  });

  // ---------- Peek ----------
  // A reply shows one line under the notch for the snapshot's peek_ms, counted from
  // the moment the island is in peek, and asking again while it shows starts the time over.
  {
    const PEEK = 1000;
    const modeNow = () => island.dataset.mode;
    const setModes = (from) => __mock.calls.slice(from).filter((c) => c.cmd === "set_mode").map((c) => c.args.mode);
    const reply = (key, text) => {
      snap.messages = [...snap.messages, { key, role: "muse", text, status: "done", at: Date.now(), mine: true }];
      __mock.emit("muse://update", snap);
    };
    await update({ peek_ms: PEEK });

    const c0 = __mock.calls.length;
    reply("t:peek-1", "のぞきの1行");
    await sleep(150);
    const entered = modeNow();
    await sleep(PEEK + 300);
    results.push({ name: "a peek goes back to collapsed after its time", ok: entered === "peek" && modeNow() === "collapsed" && setModes(c0).join() === "peek,collapsed", detail: { entered, end: modeNow(), setModes: setModes(c0), peekMs: PEEK } });

    // The display is off: WebKit runs no frame, so the page asks for peek only once frames run again.
    const realRaf = window.requestAnimationFrame;
    const heldFrames = [];
    const c1 = __mock.calls.length;
    let whileStopped, modeWhileStopped;
    window.requestAnimationFrame = (cb) => { heldFrames.push(cb); return 0; };
    try {
      reply("t:peek-2", "画面が消えている間に届いた1行");
      await sleep(PEEK + 500);
      whileStopped = setModes(c1);
      modeWhileStopped = modeNow();
    } finally {
      window.requestAnimationFrame = realRaf;
    }
    for (const cb of heldFrames) realRaf(cb);
    await sleep(150);
    const enteredLate = modeNow();
    const afterFrames = setModes(c1);
    await sleep(PEEK / 2);
    const halfway = modeNow();
    await sleep(PEEK / 2 + 300);
    results.push({
      name: "a peek that starts late (frames were stopped) still goes back after its time",
      ok: whileStopped.length === 0 && modeWhileStopped === "collapsed" && heldFrames.length > 0 && enteredLate === "peek" && afterFrames.join() === "peek" && halfway === "peek" && modeNow() === "collapsed" && setModes(c1).join() === "peek,collapsed",
      detail: { heldFrames: heldFrames.length, whileStopped, modeWhileStopped, enteredLate, afterFrames, halfway, end: modeNow(), setModes: setModes(c1), peekMs: PEEK },
    });
    if (modeNow() !== "collapsed") { close(); await sleep(600); }

    const c2 = __mock.calls.length;
    reply("t:peek-3", "1通目");
    await sleep(150 + PEEK * 0.6);
    reply("t:peek-4", "2通目");
    await sleep(PEEK * 0.7);
    const pastTheFirst = modeNow();
    const shown = document.querySelector(".peek-text").textContent;
    await sleep(PEEK * 0.3 + 300);
    results.push({ name: "a second reply while peeking shows for its full time", ok: pastTheFirst === "peek" && shown === "2通目" && modeNow() === "collapsed" && setModes(c2).join() === "peek,peek,collapsed", detail: { pastTheFirst, shown, end: modeNow(), setModes: setModes(c2), peekMs: PEEK } });
    if (modeNow() !== "collapsed") { close(); await sleep(600); }
  }

  // ---------- Key hint and IME ----------
  const field = document.querySelector(".composer [name=text]");
  const chip = document.querySelector(".hotkey");
  close();
  await sleep(600);
  open();
  await sleep(600);
  field.focus();
  const widthBefore = field.getBoundingClientRect().width;
  const emptyHint = chip.classList.contains("typing");
  // Composing Japanese: the hint stays, and the confirming Return does not send.
  const sendsBefore = calls("send_chat").length;
  field.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  field.value = "こんにちは";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  const hintWhileComposing = chip.classList.contains("typing");
  const enter = new KeyboardEvent("keydown", { key: "Enter", keyCode: 229, isComposing: true, bubbles: true, cancelable: true });
  field.dispatchEvent(enter);
  field.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
  await sleep(50);
  const hintAfterCommit = chip.classList.contains("typing");
  const widthAfter = field.getBoundingClientRect().width;
  const sentDuringIme = calls("send_chat").length - sendsBefore;
  field.value = "";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  const hintCleared = !chip.classList.contains("typing");
  results.push({ name: "key hint switches to Return after typing, not while composing", ok: !emptyHint && !hintWhileComposing && hintAfterCommit && hintCleared && enter.defaultPrevented && sentDuringIme === 0 && Math.abs(widthAfter - widthBefore) < 0.5, detail: { emptyHint, hintWhileComposing, hintAfterCommit, hintCleared, prevented: enter.defaultPrevented, sentDuringIme, widthBefore, widthAfter, label: chip.getAttribute("aria-label") } });

  // The confirming Return after compositionend (keyCode 229 only) neither sends nor adds a line, with or without Shift.
  const late = [false, true].map((shiftKey) => {
    const e = new KeyboardEvent("keydown", { key: "Enter", keyCode: 229, isComposing: false, shiftKey, bubbles: true, cancelable: true });
    field.dispatchEvent(e);
    return e.defaultPrevented;
  });
  results.push({ name: "a late IME Return (229) never sends, with or without Shift", ok: late.every(Boolean) && calls("send_chat").length === sendsBefore, detail: { prevented: late, sent: calls("send_chat").length - sendsBefore } });

  // The field grows with its lines, stops at six and scrolls inside; the conversation
  // keeps its bottom in view; after sending it is one line again.
  {
    const oneLine = field.offsetHeight;
    const bodyBottom = () => Math.round(document.querySelector(".body").getBoundingClientRect().bottom);
    const composerTop = () => Math.round(document.querySelector(".composer").getBoundingClientRect().top);
    const setText = (text) => { field.value = text; field.dispatchEvent(new Event("input", { bubbles: true })); };
    setText("1\n2\n3");
    await frame();
    const three = field.offsetHeight;
    const gapThree = gap();
    setText(Array.from({ length: 12 }, (_, i) => `行 ${i + 1}`).join("\n"));
    await frame();
    const twelve = field.offsetHeight;
    const scrollsInside = field.scrollHeight > field.clientHeight;
    const gapTwelve = gap();
    const clear = composerTop() - bodyBottom();
    const before = calls("send_chat").length;
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await sleep(50);
    await frame();
    const sentText = calls("send_chat").slice(before).map((c) => c.args.text);
    const after = field.offsetHeight;
    results.push({ name: "multi-line input grows to six lines, then scrolls; back to one line after sending", ok: oneLine === 28 && three === 68 && twelve === 128 && scrollsInside && gapThree <= 2 && gapTwelve <= 2 && clear >= 0 && after === 28 && sentText.length === 1 && sentText[0].split("\n").length === 12 && gap() <= 2, detail: { oneLine, three, twelve, scrollsInside, gapThree, gapTwelve, clear, after, sentLines: sentText[0]?.split("\n").length } });
  }
  return results;
};

window.__runEnglishTests = async function () {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const snap = __mock.snap;
  const update = async (patch) => { Object.assign(snap, patch); __mock.emit("muse://update", snap); await sleep(150); };
  const results = [];
  const label = () => document.querySelector(".status-text").textContent;
  const sheet = document.querySelector(".sheet");
  await update({ activity_code: "waiting_for_subagents" });
  const activity = label();
  await update({ pending_approvals: 3 });
  const approvals = label();
  await update({ pending_approvals: 0, backend: "setup", state: { connection: "not paired" }, setup: { phase: "token", has_token: false, gadget_name: "MuseGadgetA1B2C3", error: "token_shape", advertisement: null, started_at: 0 } });
  const help = sheet.querySelector("button.help");
  const formText = sheet.textContent;
  const placeholder = document.querySelector(".composer [name=text]").placeholder;
  results.push({ name: "English labels, form and errors", ok: activity === "Waiting for subagents" && approvals === "3 to approve" && label() === "Not connected" && help?.getAttribute("aria-label") === "How to get an SDK token" && formText.includes("Connect NotchMuse") && formText.includes("not affiliated with Meta") && formText.includes("starts with mgst_") && placeholder === "Message Muse" && !/[ぁ-んァ-ヶ一-龠]/.test(formText), detail: { activity, approvals, status: label(), help: help?.getAttribute("aria-label"), placeholder, sample: formText.slice(0, 80) } });
  await update({ setup: { ...snap.setup, phase: "disclose", has_token: true, error: null } });
  results.push({ name: "English disclosure", ok: sheet.textContent.includes("What NotchMuse does") && sheet.textContent.includes("Start pairing") && !/[ぁ-んァ-ヶ一-龠]/.test(sheet.textContent), detail: { sample: sheet.textContent.slice(0, 120) } });
  return results;
};

// Read by ui-test.sh between real key presses (agent-browser), which a synthetic
// KeyboardEvent cannot stand in for: only real keys insert a line break or submit.
window.__composerProbe = function () {
  const field = document.querySelector(".composer [name=text]");
  const rect = (el) => { const r = el.getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map((n) => Math.round(n * 10) / 10); };
  return {
    value: field.value,
    focused: document.activeElement === field,
    sent: __mock.calls.filter((c) => c.cmd === "send_chat").map((c) => c.args.text),
    rects: [...document.querySelector(".composer").children].map(rect).concat([rect(document.querySelector(".composer"))]),
  };
};
