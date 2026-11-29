# /// script
# requires-python = ">=3.11"
# dependencies = ["playwright", "pillow"]
# ///
"""Reproduce a stale style.css after a deploy.

usage: uv run scripts/lp/avatar-stale-css.py <old_site> <new_site> <out_dir> <label>
Serves <old_site> with Cache-Control: max-age=600 (as GitHub Pages does), loads the page,
swaps the served files to <new_site>, then comes back to the page twice: a fresh
navigation (new tab) and a reload. Measures the avatar as avatar-round.py does.
Give <new_site> newer mtimes than <old_site> (touch), or the server answers 304 to the reload.
Exit 1 when the avatar is not round in any case.
"""
import http.server, io, socketserver, sys, threading
from pathlib import Path
from PIL import Image
from playwright.sync_api import sync_playwright

old, new, out, label = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve(), sys.argv[4]
out.mkdir(parents=True, exist_ok=True)
state = {"root": old}
log = []

class H(http.server.SimpleHTTPRequestHandler):
    def translate_path(self, path):
        self.directory = str(state["root"])
        return super().translate_path(path)
    def end_headers(self):
        self.send_header("Cache-Control", "max-age=600")
        super().end_headers()
    def log_message(self, fmt, *args):
        log.append(f"{state['root'].parent.name}:{args[0]} {args[1]}")

httpd = socketserver.ThreadingTCPServer(("127.0.0.1", 0), H)
port = httpd.server_address[1]
threading.Thread(target=httpd.serve_forever, daemon=True).start()
URL = f"http://127.0.0.1:{port}/index.html?lang=en"
BAD = []

def measure(page, tag):
    page.wait_for_timeout(300)
    if page.locator(".notch-avatar img").count() == 0:
        print(f"SKIP {tag}: no avatar img (old HTML)"); return
    box = page.locator(".notch-avatar").bounding_box(); pad = 3
    im = Image.open(io.BytesIO(page.screenshot(clip={"x": box["x"]-pad, "y": box["y"]-pad, "width": box["width"]+2*pad, "height": box["height"]+2*pad}))).convert("RGB")
    s = im.width / (box["width"] + 2*pad); cx = cy = pad + box["width"]/2; r = box["width"]/2
    bright = outside = 0
    for py in range(im.height):
        for px in range(im.width):
            x, y = (px+.5)/s, (py+.5)/s
            if not (pad <= x <= pad+box["width"] and pad <= y <= pad+box["height"]): continue
            if ((x-cx)**2 + (y-cy)**2) ** .5 <= r + .6: continue
            outside += 1
            p = im.getpixel((px, py))
            if .299*p[0] + .587*p[1] + .114*p[2] > 60: bright += 1
    ratio = bright / outside
    ok = ratio < .05
    im.resize((im.width*4, im.height*4), Image.NEAREST).save(out / f"{label}-{tag}.png")
    css = page.evaluate("getComputedStyle(document.querySelector('.notch-avatar')).overflow")
    print(f"{'OK  ' if ok else 'BAD '} {tag:30s} avatar overflow={css} bright_outside_circle={bright}/{outside} ({ratio:.0%})")
    if not ok: BAD.append(tag)

with sync_playwright() as p:
    for bname in ["chromium", "webkit"]:
        for how in ["navigate", "reload"]:
            state["root"] = old
            b = getattr(p, bname).launch(headless=True)
            ctx = b.new_context(viewport={"width": 1280, "height": 800}, device_scale_factor=2)
            page = ctx.new_page(); page.goto(URL); page.wait_for_load_state("networkidle")
            state["root"] = new
            log.clear()
            if how == "navigate":
                page = ctx.new_page(); page.goto(URL)
            else:
                page.reload()
            page.wait_for_load_state("networkidle")
            measure(page, f"{bname}-{how}")
            print("     requests after deploy:", ", ".join(log))
            b.close()
httpd.shutdown()
print("BAD:", BAD)
sys.exit(1 if BAD else 0)
