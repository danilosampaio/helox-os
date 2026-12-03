# Helox OS

An operating system that keeps the Redox OS kernel and base tools and draws its whole interface, desktop
environment included, with web technology. Experimental: it runs in a virtual machine.

Inside the code the desktop is still called by its working name, "webdesk" (`webdesk-bridge`,
`websession`, `/usr/share/webdesk`).

| Path | What it is |
|---|---|
| `shell/` | The web desktop: a strip at the top with a tab for each window, a dock at the bottom whose icons float over a digital fabric, windows, and a few sample apps, all in a head-up-display look (cyan light in the dark). React, Tailwind, shadcn/ui components and Lucide icons, the same base as the Andarilho app, bundled into one script and one stylesheet (no server, no Next.js). `npm run build` writes `shell/dist/` |
| `bridge/` | The service bridge, in Rust: a small program beside the desktop that reaches the system for it (files, terminals) over a WebSocket on the loopback address, behind a token made at each start |
| `recipe/`, `config/` | The Redox cookbook recipes (the desktop's window in C, the bridge), our patches to Redox's own `base` package (`recipe/base/`) and the image configuration; `build-image.sh` copies them into `redox/` and builds the image |
| `vmtest/` | For trying an image without a window: `boot.sh` starts a headless VM on a throwaway copy of the built image and signs in on its serial console, `ser.sh 'command'` runs a line there, `qmp.py shot NAME` / `click X Y` / `text '...'` / `key ret` take a screenshot and drive the mouse and keyboard (the default PS/2 keyboard and the "vmmouse" pointer; add `-device usb-kbd -device usb-tablet` to `start.sh` for USB ones), `killview.sh` kills the desktop's window again and again to see whether the system survives |
| `stage0/` | Probe page, the small server that hands files to the guest, and the measurements (`RESULTS.md`) |
| `images/` | Redox disk images from stage 0 and 1: `redox_demo.img` is the official demo image; `redox_web.img` is that image changed by hand to boot into the web desktop (WebKit's MiniBrowser, no bridge) |
| `redox/` | Checkout of the Redox build system, not kept in this repository (see below). `build-image.sh` writes our recipes and configuration into it and leaves the image at `redox/build/x86_64/my-webdesk/harddrive.img` |

## What is not in the repository

- `redox/`: Redox's build system. Get it with
  `git clone https://gitlab.redox-os.org/redox-os/redox.git redox` beside this file; the image described
  here was built with it at commit `550159880a5b2e8b4cc72925f932c48d2ee7918e` (2026-11-30).
- `images/`: disk images of the first stages (Redox's official demo image and a copy changed by hand),
  several gigabytes; `stage0/RESULTS.md` says where the demo image came from.
- What builds leave behind: `shell/node_modules`, `shell/dist`, `bridge/target`, `build.log`, and the
  disk, sockets, logs and screenshots the tools in `vmtest/` write beside themselves.

## Run the web desktop in the browser of the host

```bash
cd shell && npm install && npm run build
xdg-open dist/index.html
```

## Run it on Redox

```bash
./build-image.sh        # needs podman; GTK, WebKit and the rest come prebuilt, only our two recipes are compiled
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp 4 -m 4096 \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -vga std \
  -device e1000,netdev=net0 -netdev user,id=net0 \
  -drive file=redox/build/x86_64/my-webdesk/harddrive.img,format=raw,if=none,id=drv0 -device nvme,drive=drv0,serial=NVME_SERIAL \
  -serial mon:stdio
```

The sign-in screen is there a few seconds later: sign in as `user` (no password is set for it). The Files
and Terminal apps work on Redox's own files through the bridge, as that user; the menu at the right of the
top strip signs out, restarts or shuts down. The serial console takes `root` (password `password`); start
`bash` there for a POSIX shell.

To try a change to the shell without building the image again, serve `shell/dist` packed as a tar from the
host (the guest reaches it at `10.0.2.2`), and on the serial console:

```bash
curl -s -o /tmp/webdesk.tar http://10.0.2.2:8765/webdesk.tar
cd /usr/share/webdesk && tar xf /tmp/webdesk.tar
kill <pid of /usr/bin/webdesk-view>      # the session starts it again with the new files
```

## Run the desktop with the bridge on the host

```bash
cd bridge && cargo build --release
./target/release/webdesk-bridge --token dev &
xdg-open "file://$PWD/../shell/dist/index.html#token=dev"
```

The Files and Terminal apps then work on the host's own files, as the user who started the bridge.

`bridge/e2e.mjs` checks the bridge from end to end on the host: the token, files, a terminal that speaks
first, job control, the session's requests, and (with `GREETER=1`) the sign-in mode. How to start the
bridge for each is at the top of the file.

## How apps reach the system

An app is a page in a frame and cannot reach the bridge. It asks the shell by `postMessage`
(`shell/src/apps/client.ts`); the shell knows which app is asking by the window the message came
from, checks the permissions listed for that app in `shell/src/apps.ts`, and only then passes the
request to the bridge (`shell/src/broker.ts`). The token never leaves the shell: it arrives after
the `#` of the address the session opens, and is removed from the address at once.

## How the session works

`/usr/lib/init.d/20_orbital` starts Orbital, Redox's display server, with `/usr/bin/websession` in
the place of its login screen and launcher. That script is the only part that runs as root. It loops:

1. **Sign-in screen.** `shell/dist/login.html` in the desktop's window, as the user `greeter` (an account
   of its own, whose password is made up at each build). Beside it the bridge runs as root in its
   `--greeter` mode, where it reaches nothing but the check of a name and a password against Redox's user
   files, and the orders to restart or shut down. Root itself is refused. What is settled it prints, and ends.
2. **Desktop.** `websession-user`, as whoever signed in: the bridge (`--control-fd 3`) and the window on
   `index.html`. The desktop cannot sign itself out or shut the system down; the menu in its top strip
   asks the bridge, which writes `logout`, `shutdown` or `reboot` on the line `websession` reads. At a
   sign-out every process of that user is ended and the loop starts over.

The window is `/usr/bin/webdesk-view` (`recipe/webdesk/webdesk-view.c`), with nothing but a WebKit view,
kept on screen by `websession-window`, which starts it again if it exits. Orbital only owns the screen
and the input; everything visible is a web page. Logs are in `/tmp/webdesk-session.log` (root's part) and
`/tmp/webdesk-NAME/` (a session's).

The window covers the screen by being created with the screen's size, moved to the origin once shown and
then put full screen. Each step is needed with GTK's Orbital back end: a window without a size starts at
200x200 and a later resize never reaches the page; Orbital centres a new window; and a window put full
screen keeps the place it had.

## From power-on to the sign-in screen

No text is shown, and nothing is asked. One picture (the backdrop's rings on its dark ground) is drawn in
three places, each taking over from the one before:

- the boot loader, which also no longer stops at its list of resolutions when the screen says its own
  (`recipe/bootloader/quiet-boot.patch`);
- Redox's boot log program, `fbbootlogd`, in the place of the log, which still goes to the serial console
  (`recipe/base/fbbootlogd-splash.patch`);
- `webdesk-splash`, a window that stays at the back for as long as the system is up, so that the moments
  with no page on screen show it. The desktop's window is see-through until its page has painted.

In the VM the sign-in screen is there about five and a half seconds after power-on
(`stage3-boot-frames-on-redox.png`, one frame every half second).

## What Redox made necessary

- **The window** (see above): size before showing, move after, then full screen.
- **The bridge never waits on its socket.** On Redox a read that waits holds back every write to the same
  socket, even from another thread, and a socket cannot be told to give up a read after a while. The
  connection takes what has arrived, waits ten milliseconds for its terminals, and repeats
  (`bridge/src/connection.rs`).
- **The shell and the bridge keep sending each other empty messages** (twenty a second from
  `shell/src/bridge.ts`, fifty from `bridge/src/connection.rs`). WebKit on Redox notices late that something
  arrived on a WebSocket; without them a terminal's output appears one keystroke late. They help and do
  not cure (see the known problems).
- **The session runs as `user`, not root.** The system starts `websession` as root and it starts itself
  again through `webdesk-as` (`recipe/webdesk/webdesk-as.c`; Redox's `su` only gives an interactive shell).
  The whole script changes user, not only the programs it starts: a root parent is not told when a child
  of another user ends. It also matters when memory runs out: the kernel then kills the newest process
  that is not root's, and when everything was root's it had nothing to kill and panicked.
- **The Terminal's shell is named the terminal's foreground group, and the terminal is not made its
  controlling one** (`bridge/src/pty.rs`). A new pseudo-terminal on Redox has no foreground group, so the
  shell thought itself in the background and gave up job control; and the call that makes a terminal the
  controlling one, which Redox's own login terminal leaves out, stopped Ctrl+C from reaching the command.
- **The Terminal takes the keyboard at its first key** (`shell/src/apps/terminal/main.ts`). Apps are pages
  of another origin in frames, and WebKit does not let such a page focus anything by itself before the
  person has used it. The shell hands the keyboard to the frame; the page does the rest when a key comes.
- **The fabric under the dock is drawn on a 2D canvas**, with the perspective computed in
  `shell/src/fabric.ts`: no WebGL there, and CSS 3D transforms are not painted. It is drawn 12 times a second
  at rest and 25 while something on it is changing; at rest the desktop takes about 30% of one core in the VM.
- **The session watches the start of the window** (`recipe/webdesk/websession`) and starts it again if
  WebKit's helper processes are not there after fifteen seconds. It cannot help when it is the session's own
  shell that hangs (see the known problems).

## Changes we keep to Redox's own code

Redox takes no contributions written with a language model, so what we fix in its code stays here, as
patches applied when the image is built. Today that is two packages, `base` and `bootloader`, each with a
folder in `recipe/`:

| File | What it does |
|---|---|
| `base/rev`, `bootloader/rev` | The revision of Redox's repository the patches are made for: the one the prebuilt package came from |
| `bootloader/quiet-boot.patch` | The boot loader takes the screen's own resolution without showing its list, and paints the boot picture |
| `fbbootlogd-splash.patch` | The boot log program shows a still picture instead of the log |
| `procmgr-eintr.patch` | The process manager waits again when a signal interrupts it, instead of dying |
| `xhcid-usb-input.patch` | The USB controller driver no longer loses an event that arrives before its reader is ready, nor trusts a wake-up that a fork can lose: USB keyboards and pointers keep working |

`build-image.sh` pins each package to its `rev`, applies every `*.patch` of its folder in the order of
their names, and throws the fetched source away when either changes. A new folder with a `rev` file is
all it takes to change another of Redox's packages (they are looked for in `redox/recipes/core/`), plus
marking it `"source"` in `config/my-webdesk.toml`. To move to a newer Redox: put the new revision in `rev`,
run `git apply --check` for each patch against that revision, and mend the ones that no longer apply. The
rest of Redox (kernel, C library, GTK, WebKit) comes prebuilt from Redox's package server, which serves
only its latest build: a build of ours made on another day gets other versions of those.

## Known problems

- The boot loader no longer offers its list of resolutions, live mode or the editing of the boot
  environment when the screen reports its own resolution. To get them back, build without
  `recipe/bootloader/quiet-boot.patch`.
- When the desktop's window appears, its title bar shows for about half a second at the top of the screen
  before the window goes full screen.
- An account whose password was never set is entered with any password, as Redox's own login does; `user`
  is such an account in this image.
- With more than one processor, processes sometimes hang right after being forked, before they run their
  program, and stay so: the desktop does not come up or come back (black screen), or a shell stops
  answering, until a reboot. `ps` shows the child with the parent's name and about 65 KB, and `kill -9`
  says "No such process" for it. Measured with `vmtest/killview.sh` (kill the desktop's window, let the
  session start it again, 25 rounds): with four processors a shell hung at about round 8 in both runs;
  with one processor (`-smp 1`) all 25 rounds passed. A lead, not checked: the kernel keys a futex's
  waiters by physical address, which a fork's copy-on-write changes, so a wake-up can be lost across a fork.
  Until that is found, `-smp 1` is the way to a VM that stays up.
- Redox's process manager could die of an interrupted read (`panicked at src/procmgr.rs:102:40: failed to
  get next event: Interrupted system call` on the serial console, three times in one test run), after which
  nothing could start a process. `recipe/base/procmgr-eintr.patch` makes it wait again. The panic could not
  be provoked on purpose afterwards, with or without the patch, so the patch is backed by reading the code
  and not by a test; it does not cure the hangs above.
- The bridge's answers reach the desktop late. TCP on the loopback address is not the cause (a Rust
  program with blocking reads there took 0 to 12 ms per round trip); WebKit is what notices late that data
  arrived. With the empty messages both ways, thirty questions asked one after another took 24 ms each (63
  at worst), against one in three taking two to ten seconds without the bridge's; but an app's first
  questions still often take two seconds each. By the page's own clock the Terminal's prompt is there 0.6
  to 2.4 s after the click and the Files listing 2.7 to 5 s after, nearly all of it waiting for answers.
  The way out is to stop using a socket that WebKit reads: questions and answers through the window program
  (WebKit's own message channel to its embedder), with the bridge on a pipe. Not done.
- Programs that wait on sockets with `poll` can hang: Python did, with a time-out set on a socket.
  `vmtest`-style checks inside the guest are better written with plain blocking calls.
- Starting a fourth or fifth copy of WebKit in a 4 GB guest runs it out of memory. Since the session is
  `user`'s, the kernel then kills the newest process (`OUT OF MEMORY! Killing PID` on the serial console)
  and the rest goes on. A second copy costs about 0.9 GB.
- A session with only the web desktop uses about 1.4 GB of memory, against about 200 MB for Redox
  idle. The cost is the engine's: it was the same before and after the desktop moved to React, and
  with no window or three windows open.
- WebGL: `getContext("webgl")` gives nothing. It is compiled into Redox's WebKit, and Mesa's software
  renderer loads in the web process; what refuses is WebKit's copy of ANGLE, whose Redox port left three
  Linux-only conditions in `Display.cpp` (lines 471, 2142, 2189 of ANGLE's `src/libANGLE/`). Adding Redox
  to them means building WebKit ourselves: 2.5 to 4 hours and 10 to 20 GB by estimate, with jobs limited
  to four so that it does not take the machine's memory. Not tried.
- Service Workers work, but only for a page served from `http://127.0.0.1` (seen: registered, in control,
  answering a fetch; `stage2-service-worker-probe-on-redox.png`). The desktop is opened from a file, where
  no engine allows them; serving it from the loopback address would change how the token reaches it.
- No `backdrop-filter` and no perspective in CSS 3D transforms: Redox's WebKit has accelerated compositing
  switched off.
- Timers measured inside an app's frame run at 30 frames per second, against 60 for the desktop
  page itself; probably WebKit's throttling of frames from another origin, not yet confirmed.
