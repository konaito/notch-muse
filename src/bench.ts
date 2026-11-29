// Bench mode (MUSE_NOTCH_BENCH=<label>): scripted, mouse-free measurements while
// the real panel opens, closes and streams. Results go to
// <app data>/bench/<label>-<ms>.json and the app quits.
//
// What is measured:
// - requestAnimationFrame intervals: how often WebKit's main thread draws.
//   Opening and closing are native CoreAnimation springs, so these frames are
//   not the island's motion; they show whether the page janks meanwhile.
// - native_ms: from a mode request reaching Rust to the spring being committed.
// - mode_ms: from the trigger in the page to the page hearing the new mode.
// - focus_ms: from the hotkey to the input having focus (the panel is not made
//   key in bench mode, so the user's focus is never taken).
// - render_ms: time spent applying each streamed update (Markdown included).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { apply, form, input, requestMode, setBenchSend, ui, type Message, type Mode } from "./main";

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

type Run = { intervals: number[]; mode_ms?: number | null; focus_ms?: number | null; render_ms?: number[] };

let lastMode: { mode: Mode; at: number } | null = null;

async function measure(trigger: () => unknown, ms: number, opts: { waitFocus?: boolean; expect?: Mode } = {}): Promise<Run> {
  const t0 = performance.now();
  lastMode = null;
  let focusAt: number | null = null;
  const onFocus = () => (focusAt = performance.now());
  if (opts.waitFocus) input.addEventListener("focus", onFocus, { once: true });
  const framesP = recordFrames(ms);
  await trigger();
  const stamps = await framesP;
  input.removeEventListener("focus", onFocus);
  const seen = lastMode as { mode: Mode; at: number } | null;
  return {
    intervals: stamps.slice(1).map((t, i) => t - stamps[i]),
    mode_ms: opts.expect ? (seen && seen.mode === opts.expect ? seen.at - t0 : null) : undefined,
    focus_ms: opts.waitFocus ? (focusAt === null ? null : focusAt - t0) : undefined,
  };
}

let seq = 0;
function fakeSend(text: string) {
  const s = ui.snapshot;
  if (!s) return;
  seq += 1;
  const m: Message = { key: `bench:${seq}`, role: "you", text, status: "sent", at: Date.now() };
  apply({ ...s, messages: [...s.messages, m] });
}

function streamChunk(key: string, text: string, done: boolean): number {
  const s = ui.snapshot;
  if (!s) return 0;
  const others = s.messages.filter((m) => m.key !== key);
  const m: Message = { key, role: "muse", text, status: done ? "done" : "streaming", at: Date.now(), mine: true };
  const t = performance.now();
  apply({ ...s, activity: done ? "" : "考え中", messages: [...others, m] });
  return performance.now() - t;
}

const REPLY = [
  "## 今日の予定\n\n",
  "- 10時 **定例**\n- 14時 デザインの確認\n\n",
  "メモは `notes.md` にまとめました。\n\n",
  "| 時刻 | 内容 |\n|---|---|\n| 10:00 | 定例 |\n| 14:00 | 確認 |\n\n",
  "```\nopen notes.md\n```\n\n",
  "詳しくは [カレンダー](https://example.com) を見てください。",
].join("");

export async function runBench(label: string, runs = 5) {
  setBenchSend(fakeSend);
  await listen<Mode>("notch://mode", (event) => (lastMode = { mode: event.payload, at: performance.now() }));
  const ops: Record<string, Run[]> = { open: [], close: [], hover: [], hotkey: [], send: [], stream: [] };
  const settle = async () => {
    input.blur();
    requestMode("collapsed");
    await sleep(900);
  };
  const motion = 600;
  await sleep(1500);
  for (let run = 0; run < runs; run++) {
    await settle();
    ops.open.push(await measure(() => requestMode("expanded"), motion, { expect: "expanded" }));
    await sleep(300);
    ops.close.push(await measure(() => requestMode("collapsed"), motion, { expect: "collapsed" }));
    await sleep(500);
    ops.hover.push(await measure(() => invoke("bench_emit", { event: "hover_in" }), motion + 120, { expect: "expanded" }));
    await sleep(300);
    await invoke("bench_emit", { event: "hover_out" });
    await sleep(900);
    input.blur();
    ops.hotkey.push(await measure(() => invoke("bench_emit", { event: "hotkey" }), motion, { waitFocus: true, expect: "expanded" }));
    await settle();
    requestMode("expanded");
    await sleep(800);
    ops.send.push(
      await measure(() => {
        input.value = `計測 ${run}`;
        form.requestSubmit();
      }, 400),
    );
    const key = `bench-reply:${run}`;
    const renderMs: number[] = [];
    const streamRun = await measure(async () => {
      // About one update per poll (400ms) in real use; here every 120ms, harder.
      const steps = 20;
      for (let i = 1; i <= steps; i++) {
        renderMs.push(streamChunk(key, REPLY.slice(0, Math.ceil((REPLY.length * i) / steps)), i === steps));
        await sleep(120);
      }
    }, 2600);
    streamRun.render_ms = renderMs;
    ops.stream.push(streamRun);
  }
  await settle();
  const native = (await invoke<number[]>("bench_emit", { event: "latency" })) ?? [];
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
      long_over_50ms: all.filter((x) => x > 50).length,
      latency_ms: list.map((r) => r.mode_ms ?? null),
      focus_ms: list.some((r) => r.focus_ms !== undefined) ? list.map((r) => r.focus_ms ?? null) : undefined,
      render_ms_max: list.some((r) => r.render_ms) ? Math.max(...list.flatMap((r) => r.render_ms ?? [])) : undefined,
      render_ms_p50: list.some((r) => r.render_ms) ? pct(list.flatMap((r) => r.render_ms ?? []), 50) : undefined,
    };
  }
  const body = JSON.stringify({
    label,
    at: new Date().toISOString(),
    refresh_hz: 120,
    native_ms: { p50: pct(native, 50), max: native.length ? Math.max(...native) : null, n: native.length },
    summary,
    raw: ops,
  });
  await invoke("bench_done", { label, body });
}
