# /// script
# requires-python = ">=3.11"
# dependencies = ["playwright", "pillow"]
# ///
"""Measure whether the notch avatar is clipped to a circle.

usage: uv run scripts/lp/avatar-round.py site <out_dir> [label]   (first: uv run --with playwright python -m playwright install chromium webkit)
For each browser x DPR x state, screenshots the avatar box and counts bright device pixels
outside the inscribed circle (inside the avatar box). On a round avatar
those pixels show the black notch; the image itself is a rounded square, so
5% or more bright pixels means it is not clipped to a circle.
Exit code 1 when any case fails.
"""
import http.server
import io
import socketserver
import sys
import threading
from functools import partial
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

site, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
label = sys.argv[3] if len(sys.argv) > 3 else "run"
out.mkdir(parents=True, exist_ok=True)

handler = partial(http.server.SimpleHTTPRequestHandler, directory=str(site))
handler.log_message = lambda *a, **k: None
httpd = socketserver.TCPServer(("127.0.0.1", 0), handler)
port = httpd.server_address[1]
threading.Thread(target=httpd.serve_forever, daemon=True).start()
URL = f"http://127.0.0.1:{port}/index.html?lang=en"

BAD = []


def measure(page, name, browser, dpr, extra=""):
    # Freeze running transitions so the box and the screenshot see the same frame.
    page.evaluate("document.getAnimations().forEach(a => a.pause())")
    page.evaluate("new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")
    page.wait_for_timeout(50)
    box = page.locator(".notch-avatar").bounding_box()
    pad = 3
    png = page.screenshot(clip={"x": box["x"] - pad, "y": box["y"] - pad, "width": box["width"] + 2 * pad, "height": box["height"] + 2 * pad})
    page.evaluate("document.getAnimations().forEach(a => a.play())")
    im = Image.open(io.BytesIO(png)).convert("RGB")
    s = im.width / (box["width"] + 2 * pad)
    cx, cy, r = pad + box["width"] / 2, pad + box["height"] / 2, box["width"] / 2
    bright = 0
    for py in range(im.height):
        for px in range(im.width):
            x, y = (px + 0.5) / s, (py + 0.5) / s
            if not (pad <= x <= pad + box["width"] and pad <= y <= pad + box["height"]):
                continue
            if ((x - cx) ** 2 + (y - cy) ** 2) ** 0.5 <= r + 0.6:
                continue
            p = im.getpixel((px, py))
            if 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2] > 60:
                bright += 1
    # Share of device pixels outside the circle (inside the box) that are bright.
    outside = sum(1 for py in range(im.height) for px in range(im.width)
                  if pad <= (px + .5) / s <= pad + box["width"] and pad <= (py + .5) / s <= pad + box["height"]
                  and (((px + .5) / s - cx) ** 2 + ((py + .5) / s - cy) ** 2) ** 0.5 > r + 0.6)
    ratio = bright / outside if outside else 0
    ok = ratio < 0.05
    tag = f"{browser}-dpr{dpr}-{name}{extra}"
    k = max(1, round(8 / s))
    im.resize((im.width * k, im.height * k), Image.NEAREST).save(out / f"{label}-{tag}.png")
    print(f"{'OK  ' if ok else 'BAD '} {tag:40s} box={box['width']:.1f} bright_outside_circle={bright}/{outside} ({ratio:.0%})")
    if not ok:
        BAD.append(tag)
    return ok


with sync_playwright() as p:
    for bname in ["chromium", "webkit"]:
        browser = getattr(p, bname).launch(headless=True)
        for dpr in [1, 2, 3]:
            for motion in ["no-preference", "reduce"]:
                ctx = browser.new_context(viewport={"width": 1280, "height": 800}, device_scale_factor=dpr, reduced_motion=motion)
                page = ctx.new_page()
                page.goto(URL)
                page.wait_for_load_state("networkidle")
                page.wait_for_timeout(300)
                sfx = "" if motion == "no-preference" else "-reduced"
                measure(page, "closed", bname, dpr, sfx)
                if motion == "no-preference":
                    page.hover("#notch")
                    for t in [60, 140, 260]:
                        page.wait_for_timeout(60 if t == 60 else t - (60 if t == 140 else 140))
                        measure(page, f"opening{t}ms", bname, dpr)
                    page.wait_for_timeout(600)
                    measure(page, "open", bname, dpr)
                else:
                    page.hover("#notch")
                    page.wait_for_timeout(200)
                    measure(page, "open", bname, dpr, sfx)
                ctx.close()
        # Page zoom 200%: CSS px doubled on a half-width viewport (what browser zoom does to layout).
        ctx = browser.new_context(viewport={"width": 640, "height": 400}, device_scale_factor=4)
        page = ctx.new_page()
        page.goto(URL)
        page.wait_for_load_state("networkidle")
        measure(page, "closed", bname, 4, "-zoom200")
        ctx.close()
        # Image fails to load: the plain dot must still be round.
        ctx = browser.new_context(viewport={"width": 1280, "height": 800}, device_scale_factor=2)
        page = ctx.new_page()
        page.route("**/muse-avatar-*.png", lambda r: r.abort())
        page.goto(URL)
        page.wait_for_load_state("networkidle")
        hidden = page.eval_on_selector(".notch-avatar img", "e => e.hidden")
        print(f"     {bname} broken image: img.hidden={hidden}")
        measure(page, "closed", bname, 2, "-broken")
        ctx.close()
        browser.close()

httpd.shutdown()
print("BAD:", BAD)
sys.exit(1 if BAD else 0)
