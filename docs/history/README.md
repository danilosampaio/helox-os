# Stage 0 results: WebKit on Redox in QEMU

Where Helox began: the first trial, before any code of its own, of whether Redox's WebKit could carry a
desktop. Kept as it was written; part of the documentation of [Helox OS](../../README.md). The probe page,
its server, the raw reports and the screenshot named below were in `stage0/` and were taken out of the
repository on 2026-12-09: they are in its history.

Measured on 2026-12-02 on a Fedora 44 host (24 cores, 26 GB RAM, KVM), with the official prebuilt
image `redox_demo_x86_64_2026-11-30_605_harddrive.img` and QEMU 10.2.2. Nothing was compiled.

## What was run

- **VM 1** (2 GB RAM, 4 vCPUs, window): the stock demo image, driven by hand.
- **VM 2** (4 GB RAM, 4 vCPUs, headless): the same image with the graphical session replaced, so
  that it boots straight into WebKit.
- **Probe page** (`index.html`, served by `server.py` at `http://10.0.2.2:8765/` as seen from the
  guest): a mock web desktop with two draggable windows, a bottom bar and a CSS animation. It
  measures frames per second, JavaScript and layout time, lists engine features, and posts the
  numbers back to the host (`reports.jsonl`).

## Numbers

| Measurement | Value |
|---|---|
| Boot menu to login screen | about 2 s |
| Boot menu to the web page on screen (VM 2) | between 8 and 14 s (screenshots at those two marks) |
| Memory used, login screen, nobody signed in (VM 2) | 204 MB |
| Memory used, stock desktop idle (VM 1) | about 380 MB |
| Memory used, session running only WebKit with the probe page (VM 2) | 1,524 MB |
| Frames per second, page idle with one CSS animation, 1280×800 | 61 (worst frame 88 ms) |
| Frames per second while a window is moved by script, 1280×800 | 122 (worst frame 22 ms) |
| JavaScript loop of 30 million iterations | 23 to 31 ms |
| Building 5,000 DOM nodes | 6 to 7 ms |
| Laying out a 2,000-item list | 57 ms at 1024×714, 143 ms at 1280×800 |
| Host CPU used by the VM while the page animates | 64% to 85% of one core |

Engine features reported by the page: WebAssembly, WebSocket, IndexedDB, container queries and
`:has()` are available; WebGL, Service Workers and `backdrop-filter` are not. User agent:
`AppleWebKit/605.1.15 ... (X11; Redox x86_64)`.

## Booting straight into the web page

Two changes inside the guest, made as root over the serial console, no rebuild:

1. `/usr/bin/websession`: a script that runs
   `/usr/libexec/webkit2gtk-4.1/MiniBrowser --full-screen http://10.0.2.2:8765/`.
2. `/usr/lib/init.d/20_orbital`: `nowait VT=3 orbital orblogin launcher` became
   `nowait VT=3 orbital websession`.

After a reset the machine shows the probe page with no browser chrome and no Redox desktop
(`boot-to-web-session.png`).

## Problems seen

- **Memory:** about 1.3 GB above the idle baseline for one simple page. Not broken down by process:
  Redox's `ps` reports 5.4 GB "private" per WebKit process, which is reserved address space, not
  use.
- **Window position:** in the web session the page is drawn offset by about 128 px from the left
  and 28 px from the top, with black bands, and is cut on the right and bottom.
- **Name resolution:** WebKit failed with "Error resolving www.webkitgtk.org: Try again" on the
  same machine where NetSurf opened google.com. Not investigated; the probe uses an IP address.
- **Launching from outside the session:** GUI programs need `ORBITAL_DISPLAY`, which only exists
  for processes started inside the Orbital session.
- **Frame pacing:** 122 frames per second on a 60 Hz mode suggests `requestAnimationFrame` is not
  tied to the display's refresh.

## Not measured

- How dragging a window feels by hand (only script-driven movement was timed).
- A real, heavy web app, video, or several pages at once.
- Stability over time: each run lasted a few minutes.
- A build from source: whether the `webkitgtk3` package can be rebuilt locally, and how long it
  takes.
- Whether the session survives a WebKit crash (nothing restarts it).

## How to repeat

```bash
cd ~/github/redox-lab/stage0 && python3 server.py        # probe page on port 8765
cd ~/github/redox-lab/images
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp 4 -m 4096 \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -vga std \
  -device e1000,netdev=net0 -netdev user,id=net0 \
  -drive file=redox_web.img,format=raw,if=none,id=drv0 -device nvme,drive=drv0,serial=NVME_SERIAL \
  -serial mon:stdio
```

`redox_web.img` already has the web session; `redox_demo.img` is the stock image. In the stock
image, WebKit is started from a terminal inside the desktop with `webkit <url>` (it has no menu
entry). Serial login: `root` / `password`, or `user` with no password.
