#!/usr/bin/env bash
# on a booted VM: kill the desktop's window process (many threads) again and again, as the session restarts it,
# and count how often the process manager dies; argument: rounds
S="$(cd "$(dirname "$0")" && pwd)"; panics() { tr -d '\000' < "$S/serial.log" | grep -a -c 'panicked at src/procmgr'; }
for r in $(seq 1 "${1:-8}"); do
  "$S/ser.sh" 'for p in $(ps | grep -E "bin/webdesk-view|4.1/WebK" | grep -v grep | cut -d" " -f1 | sort -u); do kill -9 $p; done' 24 1 >/dev/null
  python3 -I "$S/qmp.py" shot kv >/dev/null
  up=$(python3 -I -c "
from PIL import Image
print(Image.open('$S/kv.png').convert('RGB').getpixel((640,18)) != (0,0,0))")
  echo "round $r: desktop back=$up panics=$(panics)"
  [ "$(panics)" -gt 0 ] && break
done
"$S/ser.sh" 'echo alive-$((40+2))' 4 2 | grep -a -o 'alive-42' | head -1
