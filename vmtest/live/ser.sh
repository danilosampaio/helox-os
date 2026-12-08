#!/usr/bin/env bash
# One line to the VM's serial shell, and what came out after it:  RIG=folder ser.sh 'command' [SECONDS [LINES]]
S="${RIG:?RIG: the folder for the state of the VM}"; before=$(stat -c %s "$S/serial.log")
printf '%s\n' "$1" | socat -t 1 - UNIX-CONNECT:"$S/serial.sock" >/dev/null 2>&1
python3 -c "import time; time.sleep(${2:-3})"
tail -c +$((before+1)) "$S/serial.log" | tr -d '\000' | sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g' | grep -v 'setsockopt\|getsockopt' | tail -n "${3:-40}"
