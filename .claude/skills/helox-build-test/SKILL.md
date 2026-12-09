---
name: helox-build-test
description: Build the Helox image and try it in a virtual machine shaped like the real PC before handing it over. Use after any change to the shell, the bridge, a recipe or a patch, when asked for an image to test on the real machine, or when something must be reproduced, measured or photographed in the VM.
---

# Build the image and try it in the VM

## Build

```bash
PINNED=1 ./build-image.sh live > "$SCRATCH/build.log" 2>&1; echo "build exit $?" >> "$SCRATCH/build.log"
```

- About ten minutes; run it in the background and read the last line. The exit code of a pipeline or a
  subshell hides a failure: look for `build exit 0`.
- `PINNED=1` takes nothing newer from Redox's package server than what is already under `redox/`. Leave
  it out only when moving to a newer Redox on purpose.
- The image is `redox/build/x86_64/my-webdesk/redox-live.iso`. When it is good, keep it by hand as
  `images/helox-live-$(date +%F-%H%M).iso` and name that file to the user.
- A failed compile is in the log a few lines above `cook <package> - failed`.
- Never give a big build more than three jobs on this machine (Firefox: see `helox-firefox-build`).

## The VM

`vmtest/live/` starts a headless VM like the PC (24 processors, 1920x1080, USB keyboard and tablet), from
the image as from a stick:

```bash
export RIG="$SCRATCH/big"; cd vmtest/live
./start.sh /path/to/image.iso        # returns when the system is up and root is signed in on the serial line
./ser.sh 'command' [seconds [lines]]  # runs a line as root on the serial console
python3 -c 'import qmp; qmp.key("ret")'   # also shot(name), click(x, y), move(x, y), text("..."), key("ctrl", "c")
kill "$(cat "$RIG/qemu.pid")"
```

- Sign in: Enter, two seconds, Enter. The desktop is ready about 25 seconds later.
- Dock icons at y 1038: files 680, terminal 760, editor 840, browser 920, settings 1000. Firefox's address
  bar when maximized: (900, 96).
- Screenshots land in `$RIG/NAME.png`. Crop or shrink before looking; to catch something brief, take
  shots in a loop (about 12 a second) and keep the ones that differ.
- Sound: `EXTRA="-audiodev wav,id=snd0,path=FILE.wav -device ich9-intel-hda -device hda-output,audiodev=snd0"`.
- The serial log is `$RIG/serial.log`; `helox-report` writes the system's figures there.
- Files into the guest: `python3 -m http.server 8765` on the host, `curl -s -o FILE http://10.0.2.2:8765/NAME`
  in the guest.

## What trips the tests

- In COSMIC Term the keys sent by `qmp.text` come out in another layout (`/` is typed as `;`): put what
  the terminal must run in a script in `/home/user` through the serial line and type `bash name.sh`.
- Redox's tools: `tar xf` (no `z`), no `sed -i`, no `stty`; `ps` prints a line per thread.
- Orbital shows what it redraws with Super+F10 and a frame counter with Super+F12.
- A foreground `sleep` is refused by the harness: `python3 -c 'import time; time.sleep(N)'`.
- In zsh, `"$1:s..."` is a modifier: write `"${1}:..."`. A glob that matches nothing stops the line.

## Before handing over

1. Sign-in, desktop, terminal, Settings, power menu and Firefox with a YouTube video look right in the VM.
2. `grep -a -n "panic\|Invalid opcode\|UNHANDLED" "$RIG/serial.log"` shows nothing new (without the sound
   device of `EXTRA`, `audiod` aborts at start: one `Invalid opcode fault`).
3. Say plainly what was checked only in the VM. The user writes the stick: `./make-stick.sh IMAGE`
   (no sudo here). Nothing is committed or pushed unless asked.
4. After the user's session on the PC: `/helox-logs`.
