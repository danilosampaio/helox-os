#!/usr/bin/env bash
# fresh VM from the built image, with a root shell (bash) on the serial console
S="$(cd "$(dirname "$0")" && pwd)"
[ -f "$S/qemu.pid" ] && kill "$(cat "$S/qemu.pid")" 2>/dev/null
python3 -c 'import time; time.sleep(2)'
"$S/start.sh" "${1:-$S/../redox/build/x86_64/my-webdesk/harddrive.img}"
until grep -a -q 'redox login' "$S/serial.log" 2>/dev/null; do python3 -c 'import time; time.sleep(0.5)'; done
"$S/ser.sh" root 2 1 >/dev/null; "$S/ser.sh" password 3 1 >/dev/null; "$S/ser.sh" 'bash' 2 1 >/dev/null; "$S/ser.sh" 'set +H; echo ready-$((40+2))' 2 2 | grep -a -o 'ready-42' | head -1
