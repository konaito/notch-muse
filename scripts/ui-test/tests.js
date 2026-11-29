// UI tests run inside the page. Each returns { name, ok, detail }.
window.__runTests = async function () {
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
  return results;
};
