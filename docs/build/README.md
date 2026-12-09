# Helox OS: Building and running

What is in the repository and what is not, how to build the image and run it in a virtual machine, and how to run the desktop alone on the host.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

## What is in the repository

Inside the code the desktop is still called by its working name, "webdesk" (`webdesk-bridge`,
`websession`, `/usr/share/webdesk`).

| Path | What it is |
|---|---|
| `shell/` | The web desktop: a strip at the top with a tab for each window, a dock at the bottom whose icons float over a digital fabric, windows, and a few sample apps, all in a head-up-display look (cyan light in the dark). React, Tailwind, shadcn/ui components and Lucide icons, the same base as the Andarilho app, bundled into one script and one stylesheet (no server, no Next.js). `npm run build` writes `shell/dist/` |
| `bridge/` | The service bridge, in Rust: a small program beside the desktop that reaches the system for it (settings, the machine's figures, the session) over connections on the loopback address, behind a token made at each start |
| `wayland/` | `webdesk-wayland`, in Rust: runs one Wayland program in a window of Orbital, which does not speak Wayland. Firefox runs in it (see "Firefox") |
| `recipe/`, `config/` | The Redox cookbook recipes (the desktop's window in C, the bridge, the Wayland window), our patches to Redox's own packages (`recipe/base/`, `bootloader/`, `gtk3/`, `kernel/`, `orbital/`, `pkgutils/`, `redoxfs/`, `relibc/`) and the image configuration; `build-image.sh` copies them into `redox/` and builds the image |
| `installer/` | `helox-install`, in Rust: puts the running system on a disk beside what is already there (a partition of its own and its boot loader in the EFI partition). Runs on Redox for real and on Linux against an image file for checking |
| `vmtest/` | For trying an image without a window: `boot.sh` starts a headless VM on a throwaway copy of the built image and signs in on its serial console, `ser.sh 'command'` runs a line there, `qmp.py shot NAME` / `click X Y` / `text '...'` / `key ret` take a screenshot and drive the mouse and keyboard (the default PS/2 keyboard and the "vmmouse" pointer; add `-device usb-kbd -device usb-tablet` to `start.sh` for USB ones), `killview.sh` kills the desktop's window again and again to see whether the system survives |
| `images/` | Built images kept by hand under a dated name (`helox-live-DATE-HHMM.iso`), several gigabytes each; not kept in this repository |
| `redox/` | Checkout of the Redox build system, not kept in this repository (see "What is not in the repository"). `build-image.sh` writes our recipes and configuration into it and leaves the image at `redox/build/x86_64/my-webdesk/harddrive.img` |
| `make-stick.sh` | Writes the live image to a USB stick: finds the stick, asks before it writes, reads it back to compare (see "Put Helox on a USB stick" in `docs/real-hardware/`) |
| `read-stick-logs.py` | Reads back, on Linux, what a session started from the stick recorded on it |
| `theme/` | Helox's colours for the COSMIC apps and the pictures of Orbital's title-bar buttons |
| `firmware/` | Intel's firmware for the one wireless card Helox drives, with its licence |
| `docs/` | This documentation, a folder for each subject, and the pictures the README shows |

## What is not in the repository

- `redox/`: Redox's build system. Get it with
  `git clone https://gitlab.redox-os.org/redox-os/redox.git redox` beside this file; the image described
  here was built with it at commit `550159880a5b2e8b4cc72925f932c48d2ee7918e` (2026-11-30).
- `images/`: built images kept by hand under a dated name, several gigabytes each.
- What builds leave behind: `shell/node_modules`, `shell/dist`, `bridge/target`, `build.log`, and the
  disk, sockets, logs and screenshots the tools in `vmtest/` write beside themselves.

## Run the web desktop in the browser of the host

```bash
cd shell && npm install && npm run build
xdg-open dist/index.html
```

## Run it on Redox

```bash
./build-image.sh        # needs podman; WebKit and the rest come prebuilt; ours and the packages we patch are compiled
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp 4 -m 4096 \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -vga std \
  -device e1000,netdev=net0 -netdev user,id=net0 \
  -drive file=redox/build/x86_64/my-webdesk/harddrive.img,format=raw,if=none,id=drv0 -device nvme,drive=drv0,serial=NVME_SERIAL \
  -serial mon:stdio
```

The sign-in screen is there a few seconds later: sign in as `user` (no password is set for it; Settings
gives it one). The apps work on Redox's own files through the bridge, as that user; the menu at the right
of the top strip locks the screen, signs out, restarts or shuts down. The serial console takes `root` (password `password`); start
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

Settings and the System monitor then show the host's own figures, as the user who started the bridge; there, in an
ordinary browser, their pages are framed in windows the desktop's page draws, and the apps that are
programs of their own do not open.

`bridge/e2e.mjs` checks the bridge from end to end on the host: the token, the figures of the machine,
the session's requests, and with `LINES=1` the window
program's two connections, with `GREETER=1` the sign-in mode, with `ROOT=path/to/webdesk-bridge` what
goes through root (passwords, settings), the script playing root. How to start the bridge for each is at
the top of the file.
