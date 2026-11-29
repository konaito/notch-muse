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
  return results;
};
