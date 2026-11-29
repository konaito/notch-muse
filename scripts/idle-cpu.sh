#!/bin/sh
# CPU used while idle, per process, over N seconds (default 60): NotchMuse, its
# gadget, and the WebKit helper pids given as arguments. Uses cumulative CPU
# time from ps, so short spikes between samples are counted.
set -eu
SECS=${SECS:-60}
APP=$(pgrep -f "Applications/NotchMuse.app/Contents/MacOS/notchmuse" | head -1)
GADGET=$(cat "$HOME/Library/Application Support/jp.konaito.macmuse/gadget.pid")
cpu() { ps -o time= -p "$1" | awk -F'[:.]' '{ if (NF==3) print ($1*60+$2)+$3/100; else print ($1*3600+$2*60+$3)+$4/100 }'; }
names="notchmuse:$APP gadget:$GADGET"
for p in "$@"; do names="$names webkit-$p:$p"; done
for item in $names; do eval "start_$(echo ${item%%:*} | tr - _)=\$(cpu ${item#*:})" 2>/dev/null || true; done
sleep "$SECS"
total=0
for item in $names; do
  name=${item%%:*}; pid=${item#*:}
  eval "s=\$start_$(echo $name | tr - _)" 2>/dev/null || s=0
  e=$(cpu "$pid")
  awk -v n="$name" -v s="$s" -v e="$e" -v t="$SECS" 'BEGIN { printf "%-16s %6.2f%%  (%.2fs CPU in %ss)\n", n, (e-s)/t*100, e-s, t }'
done
