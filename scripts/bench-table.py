#!/usr/bin/env python3
"""Prints p50/p95/max/dropped per operation for bench JSON files. Usage: bench-table.py FILE..."""
import json, sys
ops = ['open', 'close', 'hover', 'hotkey', 'send', 'stream']
for path in sys.argv[1:]:
    d = json.load(open(path))
    print(f"== {d['label']} (render={d.get('render')}, spring={d.get('spring_ms')}ms)")
    print(f"{'op':8}{'frames':>7}{'p50':>7}{'p95':>7}{'max':>7}{'drop':>6}  latency_ms / focus_ms")
    for op in ops:
        v = d['summary'][op]
        lat = [round(x) if x is not None else None for x in v['latency_ms']]
        foc = v.get('focus_ms')
        extra = f" focus={[round(x) if x is not None else None for x in foc]}" if foc else ''
        print(f"{op:8}{v['frames']:>7}{v['p50_ms']:>7.1f}{v['p95_ms']:>7.1f}{v['max_ms']:>7.1f}{v['dropped']:>6}  {lat}{extra}")
