#!/usr/bin/env bash
# send one line to the VM's serial console and print what came out after it
S="$(cd "$(dirname "$0")" && pwd)"; before=$(stat -c %s "$S/serial.log")
printf '%s\n' "$1" | socat -t 1 - UNIX-CONNECT:"$S/serial.sock" >/dev/null 2>&1
t=0; while [ "$t" -lt "${2:-3}" ]; do t=$((t+1)); python3 -c 'import time; time.sleep(1)'; done
tail -c +$((before+1)) "$S/serial.log" | tr -d '\000' | sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g' | tail -n "${3:-40}"
