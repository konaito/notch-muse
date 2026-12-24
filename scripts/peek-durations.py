#!/usr/bin/env python3
"""Counts how long each peek stayed, from ui-events.log, and lists the ones that outstayed their time.
Usage: peek-durations.py [--over SECONDS] [--since YYYY-MM-DD] [FILE]

A peek's duration runs from its mode:peek line to the next mode: line. The page writes
the log, so a peek that ended while the display was off is logged only when the page
runs again: read "ended by" and "hover" before calling a long row a peek that stuck.
The app deletes the log once it passes 256KB, so the period covered is printed first."""
import argparse, datetime, os

DEFAULT = os.path.expanduser("~/Library/Application Support/jp.konaito.macmuse/ui-events.log")
BUCKETS = [(0, 10), (10, 25), (25, 60), (60, 600), (600, None)]

parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
parser.add_argument("file", nargs="?", default=DEFAULT)
parser.add_argument("--over", type=float, default=25.0, help="list peeks longer than this many seconds (default 25: the 20s a peek shows, plus slack)")
parser.add_argument("--since", help="only peeks that started on or after this local date")
args = parser.parse_args()

events = []
for line in open(args.file):
    parts = line.split()
    if len(parts) == 2 and parts[0].isdigit():
        events.append((int(parts[0]), parts[1]))
if not events:
    raise SystemExit(f"no events in {args.file}")

def at(ms):
    return datetime.datetime.fromtimestamp(ms / 1000)

since = datetime.datetime.strptime(args.since, "%Y-%m-%d") if args.since else None
peeks = []
for i, (ms, name) in enumerate(events):
    if name != "mode:peek" or (since and at(ms) < since):
        continue
    hovered = False
    for later_ms, later in events[i + 1:]:
        if later == "hover:in":
            hovered = True
        if later.startswith("mode:"):
            peeks.append((ms, (later_ms - ms) / 1000, later[5:], hovered))
            break
    else:
        peeks.append((ms, (events[-1][0] - ms) / 1000, "(still showing at the end of the log)", hovered))

print(f"log: {at(events[0][0]):%Y-%m-%d %H:%M} to {at(events[-1][0]):%Y-%m-%d %H:%M}, {len(events)} events")
print(f"peeks: {len(peeks)}" + (f" since {args.since}" if args.since else ""))
for low, high in BUCKETS:
    n = sum(1 for _, d, _, _ in peeks if d >= low and (high is None or d < high))
    label = f"{low}s or more" if high is None else f"{low}-{high}s"
    print(f"  {label:>12}  {n:>4}")
long = [p for p in peeks if p[1] > args.over]
print(f"longer than {args.over:g}s: {len(long)}")
if long:
    print(f"  {'started':<20}{'seconds':>10}  {'ended by':<10} hover")
    for ms, d, ended, hovered in long:
        print(f"  {at(ms):%Y-%m-%d %H:%M:%S} {d:>10.1f}  {ended:<10} {'yes' if hovered else 'no'}")
