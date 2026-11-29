#!/usr/bin/env python3
"""Pools bench JSON files per side and prints a before/after table.
Usage: bench-compare.py DIR before after"""
import glob, json, statistics, sys
d, sides = sys.argv[1], sys.argv[2:]
ops = ['open', 'close', 'hover', 'hotkey', 'send', 'stream']
def pct(xs, p):
    s = sorted(xs); return s[min(len(s) - 1, int(p / 100 * len(s)))] if s else None
rows = {}
for side in sides:
    files = sorted(glob.glob(f'{d}/{side}-[0-9]*-*.json'))
    runs = [json.load(open(f)) for f in files]
    for op in ops:
        iv, lat, foc, rmax, nat = [], [], [], [], []
        for r in runs:
            for run in r['raw'][op]:
                iv += run['intervals']
                key = 'mode_ms' if 'mode_ms' in run else 'latency_ms'
                if run.get(key) is not None: lat.append(run[key])
                if run.get('focus_ms') is not None: foc.append(run['focus_ms'])
                rmax += run.get('render_ms', [])
        rows[(side, op)] = dict(files=len(files), n=len(iv), p50=pct(iv, 50), p95=pct(iv, 95), max=max(iv),
            dropped=sum(x > 1000 / 120 * 1.5 for x in iv), long50=sum(x > 50 for x in iv),
            lat_med=statistics.median(lat) if lat else None, lat_max=max(lat) if lat else None,
            focus_med=statistics.median(foc) if foc else None, render_max=max(rmax) if rmax else None)
    nat = [r.get('native_ms') for r in runs if r.get('native_ms')]
    if nat: print(side, 'native spring commit ms:', nat)
print(f"{'op':7}{'side':8}{'files':>6}{'frames':>7}{'p50':>6}{'p95':>6}{'max':>7}{'drop':>6}{'>50ms':>6}{'lat med':>8}{'lat max':>8}{'focus':>7}{'render':>7}")
f = lambda v: '-' if v is None else (f'{v:.0f}' if isinstance(v, float) else str(v))
for op in ops:
    for side in sides:
        r = rows[(side, op)]
        print(f"{op:7}{side:8}{r['files']:>6}{r['n']:>7}{f(r['p50']):>6}{f(r['p95']):>6}{f(r['max']):>7}{r['dropped']:>6}{r['long50']:>6}{f(r['lat_med']):>8}{f(r['lat_max']):>8}{f(r['focus_med']):>7}{f(r['render_max']):>7}")
