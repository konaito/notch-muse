#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# ///
"""Records the NotchMuse demo (docs/demo-scenario.md) by driving this Mac and an Android phone.

    uv run scripts/demo/record.py all       # prepare, send the warm-up turns, record, export
    uv run scripts/demo/record.py warmup    # prepare and send the warm-up turns only
    uv run scripts/demo/record.py take      # prepare, record and export (warm-up already sent)
    uv run scripts/demo/record.py prep      # prepare, take a screenshot, restore; sends nothing

Options:
    --keep-desktop       record the desktop as it is: bring the Space of DEMO_DESKTOP_APP (default
                         Google Chrome) forward and leave windows, the Dock and other apps alone
    --no-phone           leave out scene 2 and never touch the phone
    --warmup TEXT        a warm-up turn to send instead of the scenario's four (repeatable)

It takes over the mouse and keyboard while it runs. Without --keep-desktop, other apps are hidden
and come back at the end.
Needs: Dia, ffmpeg, adb with one phone attached (or ANDROID_SERIAL) showing the Muse app,
the Android SDK (ANDROID_HOME, default ~/Library/Android/sdk) for the clipboard helper, and the
Screen Recording and Accessibility permissions for the terminal. Set DEMO_FOCUS_SHORTCUT to the
name of a Shortcuts shortcut that toggles a Focus to silence notifications while recording.
Output goes to ~/Movies/notch-muse-demo/ (override with DEMO_OUT).
With --keep-desktop, Dia is not needed; with --no-phone, adb, javac and the Android SDK are not needed.
"""

import base64
import datetime
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
OUT = Path(os.environ.get("DEMO_OUT", Path.home() / "Movies" / "notch-muse-demo"))
DATA = Path.home() / "Library" / "Application Support" / "jp.konaito.macmuse"
LP_URL = "https://konaito.github.io/notch-muse/?lang=ja"
DIA = "company.thebrowser.dia"
NOTCHMUSE = "jp.konaito.macmuse"
OFFICIAL_MUSE = "com.meta.endo"
DESKTOP_APP = os.environ.get("DEMO_DESKTOP_APP", "com.google.Chrome")
PHONE_MUSE = "com.facebook.aura"

WARMUP = [
    'この英文を自然な日本語にして: "Small steps every day."',
    "「頭をすっきりさせる」って英語で言うと？",
    "夕方の作業に戻る前に、席でできるストレッチを1つだけ",
    "ありがとう、助かった",
]
SCENE1 = "今週末、雨でも楽しめる都内の過ごし方を3つ、短く教えて"
SCENE2 = "さっきの2つめって予約いる？"
SCENE3 = "これから25分集中するから、ノッチに『集中タイム』って出しておいて"

WORK = Path(tempfile.mkdtemp(prefix="notchmuse-demo-"))
DESK = WORK / "desk"
events: list[tuple[float, str]] = []
t0 = 0.0


def log(msg: str) -> None:
    stamp = f"{time.monotonic() - t0:7.2f}s" if t0 else "  prep  "
    print(f"[{stamp}] {msg}", flush=True)
    if t0:
        events.append((round(time.monotonic() - t0, 2), msg))


def run(*cmd: str, check: bool = True, capture: bool = True) -> str:
    r = subprocess.run(cmd, capture_output=capture, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"{' '.join(cmd[:3])}… failed: {(r.stderr or r.stdout).strip()[:300]}")
    return (r.stdout or "").strip()


def desk(*args: object) -> str:
    return run(str(DESK), *map(str, args))


def osa(script: str, check: bool = True) -> str:
    return run("osascript", "-e", script, check=check)


# ---------- NotchMuse state ----------


def gadget_state() -> dict:
    return json.loads(run("sh", str(ROOT / "scripts" / "gadget-state.sh")))


def history() -> list[dict]:
    try:
        return json.loads((DATA / "history.json").read_text())["messages"]
    except (OSError, ValueError, KeyError):
        return []


def wait_reply(since_ms: int, timeout: float, quiet: float = 3.0, label: str = "reply") -> dict:
    """Waits until the newest message is a finished Muse reply newer than since_ms and nothing changed for `quiet` s."""
    deadline = time.monotonic() + timeout
    last_sig, stable_since = None, time.monotonic()
    while time.monotonic() < deadline:
        msgs = history()
        sig = json.dumps(msgs[-3:], ensure_ascii=False)
        if sig != last_sig:
            last_sig, stable_since = sig, time.monotonic()
        last = msgs[-1] if msgs else {}
        if (
            last.get("role") == "muse"
            and last.get("status") == "done"
            and last.get("at", 0) >= since_ms
            and time.monotonic() - stable_since >= quiet
        ):
            log(f"{label} done ({len(last.get('text', ''))} chars)")
            return last
        time.sleep(0.25)
    raise TimeoutError(f"{label}: no finished reply within {timeout:.0f}s")


def now_ms() -> int:
    return int(time.time() * 1000)


# ---------- Phone ----------


class Phone:
    def __init__(self) -> None:
        serial = os.environ.get("ANDROID_SERIAL")
        if not serial:
            lines = [l.split("\t")[0] for l in run("adb", "devices").splitlines()[1:] if l.endswith("\tdevice")]
            if len(lines) != 1:
                raise RuntimeError(f"attach exactly one phone or set ANDROID_SERIAL (found {len(lines)})")
            serial = lines[0]
        self.serial = serial

    def sh(self, *args: str, check: bool = True) -> str:
        return run("adb", "-s", self.serial, "shell", *args, check=check)

    def focus(self) -> str:
        return next((l.strip() for l in self.sh("dumpsys", "window").splitlines() if "mCurrentFocus" in l), "")

    def require_muse(self) -> None:
        # The phone is someone's everyday phone: never type into anything but Muse.
        f = self.focus()
        if f"{PHONE_MUSE}/" not in f:
            raise RuntimeError(f"the phone is not showing Muse, stopping: {f}")

    def open_muse(self) -> None:
        if f"{PHONE_MUSE}/" not in self.focus():
            self.sh("monkey", "-p", PHONE_MUSE, "-c", "android.intent.category.LAUNCHER", "1")
            time.sleep(3)
        self.require_muse()

    def nodes(self) -> list[dict]:
        self.sh("uiautomator", "dump", "/sdcard/notchmuse-demo-ui.xml")
        local = WORK / "ui.xml"
        run("adb", "-s", self.serial, "pull", "/sdcard/notchmuse-demo-ui.xml", str(local))
        self.sh("rm", "-f", "/sdcard/notchmuse-demo-ui.xml", check=False)
        return [n.attrib for n in ET.parse(local).iter("node")]

    def find(self, resource_id: str) -> dict | None:
        return next((n for n in self.nodes() if n.get("resource-id") == resource_id), None)

    @staticmethod
    def center(node: dict) -> tuple[int, int]:
        a, b = node["bounds"][1:-1].split("][")
        x1, y1 = map(int, a.split(","))
        x2, y2 = map(int, b.split(","))
        return (x1 + x2) // 2, (y1 + y2) // 2

    def tap(self, node: dict) -> None:
        self.require_muse()
        x, y = self.center(node)
        self.sh("input", "tap", str(x), str(y))

    def install_clipboard_helper(self) -> None:
        sdk = Path(os.environ.get("ANDROID_HOME", Path.home() / "Library" / "Android" / "sdk"))
        platform = max((sdk / "platforms").glob("android-*/android.jar"), key=lambda p: p.parent.name)
        d8 = max((sdk / "build-tools").glob("*/d8"), key=lambda p: [int(x) for x in p.parent.name.split(".") if x.isdigit()])
        build = WORK / "setclip"
        build.mkdir()
        run("javac", "--release", "11", "-cp", str(platform), "-d", str(build), str(HERE / "android" / "SetClip.java"))
        run(str(d8), "--min-api", "26", "--lib", str(platform), "--output", str(build), str(build / "SetClip.class"))
        run("adb", "-s", self.serial, "push", str(build / "classes.dex"), "/data/local/tmp/notchmuse-setclip.dex")

    def keep_awake(self) -> None:
        self.stay_on = self.sh("settings", "get", "global", "stay_on_while_plugged_in")
        print(f"phone stay_on_while_plugged_in was {self.stay_on}")
        self.sh("svc", "power", "stayon", "usb")

    def restore(self) -> None:
        if getattr(self, "stay_on", None) not in (None, ""):
            self.sh("settings", "put", "global", "stay_on_while_plugged_in", self.stay_on, check=False)
            now = self.sh("settings", "get", "global", "stay_on_while_plugged_in", check=False)
            print(f"phone stay_on_while_plugged_in restored to {now} (was {self.stay_on})")

    def stage(self, text: str) -> None:
        """Types the message without sending it, so the take only has to tap send."""
        field = self.find("hatch-message-input")
        if not field:
            raise RuntimeError("Muse's message field not found on the phone")
        self.tap(field)
        time.sleep(0.8)
        if field.get("text"):  # left over from an earlier run: empty the field first
            self.require_muse()
            self.sh("input", "keycombination", "113", "29")  # Ctrl+A
            self.sh("input", "keyevent", "67")  # DEL
            time.sleep(0.3)
        b64 = base64.b64encode(text.encode()).decode()
        out = self.sh(f"CLASSPATH=/data/local/tmp/notchmuse-setclip.dex app_process / SetClip {b64}")
        if out.strip() != "ok":
            raise RuntimeError(f"clipboard helper: {out}")
        self.require_muse()
        self.sh("input", "keyevent", "279")  # KEYCODE_PASTE
        time.sleep(0.6)
        self.check_staged(text)

    def check_staged(self, text: str) -> None:
        self.require_muse()
        field = self.find("hatch-message-input")
        if not field or field.get("text") != text:
            raise RuntimeError(f"the phone's message field does not hold the text: {field and field.get('text')!r}")
        # The send button shows only while the field has focus; tap the field again if it went away.
        for _ in range(3):
            if self.find("hatch-send-button"):
                return
            self.tap(field)
            time.sleep(0.8)
        raise RuntimeError("Muse's send button not found on the phone")

    def send_staged(self) -> None:
        button = self.find("hatch-send-button")
        if not button:
            field = self.find("hatch-message-input")
            if not field:
                raise RuntimeError("Muse's message field not found on the phone")
            self.tap(field)
            time.sleep(0.8)
            button = self.find("hatch-send-button")
        if not button:
            raise RuntimeError("Muse's send button not found on the phone")
        self.tap(button)

    def check_sent(self) -> None:
        field = self.find("hatch-message-input")
        if field and field.get("text"):
            raise RuntimeError("the message is still in the phone's field after tapping send")


# ---------- Mac ----------


class Mac:
    def __init__(self) -> None:
        self.screen = json.loads(desk("screen"))
        self.notch = ((self.screen["notch_left"] + self.screen["notch_right"]) / 2, self.screen["menu_height"] / 2 - 3)
        # The face sits left of the notch, both collapsed and open.
        self.face = (self.screen["notch_left"] - 23, self.screen["menu_height"] / 2)
        self.rest = (self.screen["width"] * 0.74, self.screen["height"] * 0.62)
        self.hidden: list[str] = []
        self.input_source = ""
        self.dock_autohide = ""
        self.dia_window = ""
        self.dia_autohide_tabs = None
        self.focus_on = False
        self.front_before = ""
        self.waypoint: tuple[float, float] | None = None

    def prepare_keep_desktop(self) -> None:
        """Shows the desktop the person arranged without moving, hiding or closing anything."""
        self.front_before = desk("front")
        self.input_source = desk("ascii-input")
        shortcut = os.environ.get("DEMO_FOCUS_SHORTCUT")
        if shortcut:
            run("shortcuts", "run", shortcut)
            self.focus_on = True
        # Activating the app switches to the Space its window is on; the window itself stays put.
        osa(f'tell application id "{DESKTOP_APP}" to activate')
        time.sleep(1.5)
        if desk("front") != DESKTOP_APP:
            raise RuntimeError(f"{DESKTOP_APP} did not come to the front; stopping before recording")
        # Rest high on the right, so the way to the notch does not cross a browser window on the left.
        self.rest = (self.screen["width"] * 0.83, self.screen["height"] * 0.34)
        self.waypoint = (self.screen["width"] * 0.64, self.screen["menu_height"] * 2.8)
        desk("glide", *self.rest, 300)

    def prepare(self) -> None:
        self.input_source = desk("ascii-input")
        self.dock_autohide = osa('tell application "System Events" to get autohide of dock preferences')
        self.set_dock_autohide("true")
        shortcut = os.environ.get("DEMO_FOCUS_SHORTCUT")
        if shortcut:
            run("shortcuts", "run", shortcut)
            self.focus_on = True
        self.dia_window = osa(
            f'tell application "Dia"\n make new window\n delay 1\n'
            f' set URL of active tab of front window to "{LP_URL}"\n activate\n return id of front window\nend tell'
        )
        time.sleep(3)
        desk("fill", DIA)
        # Auto-Hide Tabs folds the sidebar, whose pinned tabs belong to the person, not the demo.
        mark = osa(self._dia_menu('get value of attribute "AXMenuItemMarkChar" of'))
        self.dia_autohide_tabs = mark == "✓"
        if not self.dia_autohide_tabs:
            osa(self._dia_menu("click"))
        self.hidden = [l for l in desk("hide-others", DIA, NOTCHMUSE).splitlines() if l]
        print(f"hid: {', '.join(self.hidden) or 'none'}")
        time.sleep(1)
        # The Dock setting does not always take; measure it on the desktop and retry once with a Dock restart.
        if json.loads(desk("screen"))["dock_height"] > 10:
            run("defaults", "write", "com.apple.dock", "autohide", "-bool", "true")
            run("killall", "Dock")
            time.sleep(3)
            desk("fill", DIA)
        dock = json.loads(desk("screen"))["dock_height"]
        if dock > 10:
            raise RuntimeError(f"the Dock is still shown ({dock} pt); stopping before recording")
        desk("glide", *self.rest, 300)

    def set_dock_autohide(self, value: str) -> None:
        osa(f'tell application "System Events" to set autohide of dock preferences to {value}')
        time.sleep(0.5)
        if osa('tell application "System Events" to get autohide of dock preferences') != value:
            run("defaults", "write", "com.apple.dock", "autohide", "-bool", value)
            run("killall", "Dock")
            time.sleep(2)

    @staticmethod
    def _dia_menu(verb: str) -> str:
        return (
            'tell application "Dia" to activate\ndelay 0.3\n'
            f'tell application "System Events" to tell process "Dia" to {verb} '
            'menu item "Auto-Hide Tabs" of menu "View" of menu bar 1'
        )

    def restore(self) -> None:
        steps = [
            ("show hidden apps", lambda: self.hidden and desk("unhide", *self.hidden)),
            (
                "Dia sidebar",
                lambda: self.dia_autohide_tabs is False
                and osa(self._dia_menu('get value of attribute "AXMenuItemMarkChar" of')) == "✓"
                and osa(self._dia_menu("click")),
            ),
            (
                "Dia demo window",
                lambda: self.dia_window
                and osa(f'tell application "Dia" to close (first window whose id is "{self.dia_window}")', check=False),
            ),
            ("Dock", lambda: self.dock_autohide and self.set_dock_autohide(self.dock_autohide)),
            ("input source", lambda: self.input_source and desk("input-source", self.input_source)),
            ("Focus", lambda: self.focus_on and run("shortcuts", "run", os.environ["DEMO_FOCUS_SHORTCUT"])),
            # Back to the app that was in front (the terminal), which also brings its Space back.
            ("front app", lambda: self.front_before and osa(f'tell application id "{self.front_before}" to activate')),
        ]
        for name, step in steps:
            try:
                step()
            except Exception as e:  # keep restoring the rest
                print(f"restore {name} failed: {e}", file=sys.stderr)

    def open_panel(self) -> None:
        desk("glide", *self.notch, 800)
        time.sleep(0.45)  # hover opens the panel after 120 ms, then it springs open
        desk("click", *self.notch)
        time.sleep(0.35)
        self.require_panel()

    def require_panel(self) -> None:
        # Keys typed while the panel is not key would land in the app behind it (GitHub has
        # single-key shortcuts). The panel is non-activating, so ask for its focused field, not the front app.
        deadline = time.monotonic() + 1.5
        while (role := desk("focused-role", NOTCHMUSE)) not in ("AXTextField", "AXTextArea"):
            if time.monotonic() > deadline:
                break
            time.sleep(0.1)
        else:
            return
        raise RuntimeError(f"NotchMuse's input does not have the keyboard (focused: {role!r}); stopping")

    def type_and_send(self, text: str) -> int:
        desk("type", text, 65)
        time.sleep(0.35)
        sent = now_ms()
        desk("key", "return")
        return sent

    def close_panel(self) -> None:
        desk("key", "escape")
        time.sleep(0.2)
        desk("glide", *self.rest, 700)


# ---------- Recording ----------


class Recorder:
    def __init__(self, path: Path) -> None:
        self.path = path
        self.proc: subprocess.Popen | None = None

    def start(self) -> None:
        self.proc = subprocess.Popen(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "avfoundation", "-capture_cursor", "1",
             "-framerate", "60", "-i", "Capture screen 0:none", "-c:v", "h264_videotoolbox", "-b:v", "60M",
             "-pix_fmt", "yuv420p", "-video_track_timescale", "60000", str(self.path)],
            stdin=subprocess.PIPE,
        )
        deadline = time.monotonic() + 10
        while not (self.path.exists() and self.path.stat().st_size > 0):
            if time.monotonic() > deadline or self.proc.poll() is not None:
                raise RuntimeError("screen recording did not start (Screen Recording permission?)")
            time.sleep(0.05)

    def stop(self) -> None:
        if self.proc and self.proc.poll() is None:
            self.proc.stdin.write(b"q")
            self.proc.stdin.flush()
            self.proc.wait(timeout=30)
        self.proc = None


# ---------- Flow ----------


def warmup(mac: Mac, texts: list[str]) -> None:
    mac.open_panel()
    for i, text in enumerate(texts, 1):
        sent = mac.type_and_send(text)
        wait_reply(sent, 120, label=f"warm-up {i}")
        time.sleep(1)
    time.sleep(1)
    shot = OUT / f"warmup-{stamp}.png"
    run("screencapture", "-x", str(shot))
    print(f"panel after warm-up: {shot}")
    mac.close_panel()


def take(mac: Mac, phone: Phone | None, raw: Path) -> None:
    global t0
    rec = Recorder(raw)
    if phone:
        phone.stage(SCENE2)
    time.sleep(7)  # let any peek from the warm-up close
    if phone:
        phone.check_staged(SCENE2)
    # Asking for the caption the notch already shows changes nothing on screen.
    if gadget_state().get("caption") == "集中タイム":
        raise RuntimeError("the notch already shows 集中タイム; clear it before recording")
    rec.start()
    t0 = time.monotonic()
    try:
        log("scene 0: idle")
        time.sleep(4)

        log("scene 1: hover, click, ask")
        mac.open_panel()
        sent = mac.type_and_send(SCENE1)
        log("scene 1: sent")
        wait_reply(sent, 60, label="scene 1")
        time.sleep(2.5)
        mac.close_panel()

        if phone:
            log("scene 2: send from the phone")
            time.sleep(0.8)
            sent = now_ms()
            phone.send_staged()
            log("scene 2: sent from the phone")
            wait_reply(sent, 60, label="scene 2")
            phone.check_sent()
            time.sleep(2.5)  # the unread mark and the peek
            desk("glide", *mac.notch, 800)
            log("scene 2: hover opens the panel")
            time.sleep(3.5)

        log("scene 3: ask for the caption")
        before = gadget_state()
        if phone:  # the cursor already hovers over the open panel
            desk("click", *mac.notch)
            time.sleep(0.3)
            mac.require_panel()
        else:
            time.sleep(1.0)
            mac.open_panel()
        sent = mac.type_and_send(SCENE3)
        time.sleep(1.2)
        mac.close_panel()
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            s = gadget_state()
            if s.get("commands_received", 0) > before.get("commands_received", 0) and s.get("caption"):
                log(f"scene 3: caption arrived: {s['caption']}")
                break
            time.sleep(0.25)
        else:
            log("scene 3: no caption within 45 s")
        try:
            wait_reply(sent, 30, quiet=2.0, label="scene 3")
        except TimeoutError as e:
            log(str(e))
        time.sleep(3)

        log("scene 4: click the face")
        if mac.waypoint:
            desk("glide", *mac.waypoint, 450)
            desk("glide", *mac.face, 450)
        else:
            desk("glide", *mac.face, 700)
        time.sleep(0.5)
        desk("click", *mac.face)
        deadline = time.monotonic() + 6
        while time.monotonic() < deadline and desk("front") != OFFICIAL_MUSE:
            time.sleep(0.05)
        log(f"scene 4: front app {desk('front')}")
        time.sleep(0.4)  # the window starts to appear; the conversation inside must not
    finally:
        rec.stop()
        log("recording stopped")


def export(raw: Path) -> Path:
    light = raw.with_name(raw.name.replace("-raw.mov", ".mp4"))
    run("ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(raw),
        "-vf", "fps=60,scale=1800:-2:flags=lanczos", "-c:v", "libx264", "-preset", "slow", "-crf", "26",
        "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(light))
    return light


def main() -> None:
    args = sys.argv[1:]
    mode = args.pop(0) if args else ""
    keep_desktop = no_phone = False
    warmup_texts: list[str] = []
    while args:
        a = args.pop(0)
        if a == "--keep-desktop":
            keep_desktop = True
        elif a == "--no-phone":
            no_phone = True
        elif a == "--warmup" and args:
            warmup_texts.append(args.pop(0))
        else:
            sys.exit(f"unknown option: {a}\n{__doc__}")
    if mode not in ("all", "warmup", "take", "prep"):
        sys.exit(__doc__)
    tools = ("ffmpeg", "swiftc") if no_phone else ("ffmpeg", "adb", "swiftc", "javac")
    for tool in tools:
        if not shutil.which(tool):
            sys.exit(f"missing: {tool}")
    OUT.mkdir(parents=True, exist_ok=True)
    run("swiftc", "-O", "-o", str(DESK), str(HERE / "desk.swift"))
    state = gadget_state()
    if state.get("connection") != "connected":
        sys.exit(f"NotchMuse's gadget is not connected: {state.get('connection')}")
    phone = None if no_phone else Phone()
    # A kill must still give the screen back: turn the signals into an exception for `finally`.
    def stop(signum, _frame):
        raise KeyboardInterrupt(f"signal {signum}")
    for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
        signal.signal(sig, stop)
    mac = Mac()
    raw = OUT / f"take-{stamp}-raw.mov"
    try:
        if phone:
            phone.keep_awake()
            if mode in ("all", "take"):
                phone.install_clipboard_helper()
                phone.open_muse()
        if keep_desktop:
            mac.prepare_keep_desktop()
        else:
            mac.prepare()
        if mode == "prep":
            time.sleep(1)
            shot = OUT / f"prep-{stamp}.png"
            run("screencapture", "-x", str(shot))
            print(f"prepared screen: {shot}")
        if mode in ("all", "warmup"):
            warmup(mac, warmup_texts or WARMUP)
        if mode in ("all", "take"):
            take(mac, phone, raw)
    finally:
        mac.restore()
        if phone:
            phone.restore()
        shutil.rmtree(WORK, ignore_errors=True)  # holds the phone's screen dump
        if events:
            (OUT / f"take-{stamp}-events.json").write_text(json.dumps(events, ensure_ascii=False, indent=1))
    if raw.exists():
        light = export(raw)
        print(f"raw:   {raw}\nlight: {light}")


stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")

if __name__ == "__main__":
    main()
