# Helox OS: Helox beside Redox as it comes

What Helox's desktop costs, measured against Redox's own desktop in the same virtual machine.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation).

## The figures

Measured on the evening of 2026-12-15, with nothing else running on the machine: Helox three starts, Redox
two, the middle value (the starts of each differed by less than a second, and the memory by a few megabytes).
In brackets, what Helox took on 2026-12-10, before its disk and file system were made faster. (The same image
measured that afternoon, while other things ran, took three seconds more to the sign-in screen.)

| | Redox as it comes | Helox |
|---|---|---|
| From power-on to the sign-in screen | 2.5 s | 7.2 s (13.2 s) |
| From signing in to the desktop | under 1 s | 3.9 s (11.2 s) |
| Memory in use at the sign-in screen | 221 MB | 1297 MB (1084 MB) |
| Memory in use at the desktop, nothing open | 299 MB | 1351 MB (1146 MB) |
| Processor time of a desktop left alone, of one processor | 0.8% | 57.6% (58.8%) |
| The system on its disk | 382 MB | 1293 MB (1256 MB) |
| The image to download, compressed | 151 MB (hard-drive image) | about 460 MB (live image) |

Helox costs more in every line, and the cause is one: its desktop is a web page, drawn by a web engine
(WebKit) without a graphics card to help, where Redox's is a small native program.

- **The start** waits for the engine: three processes to load, then the page. The sign-in screen's things
  also come in one after another over about two and a half seconds, by design, and that is in the figure.
  Signing in starts the engine a second time, for the desktop's page (the sign-in page runs as a user of
  its own and is ended).
- **The memory** is the engine's: about 800 MB of the difference is WebKit with one page.
- **The processor** is the desktop's animation: the dock's cloth of light and the rings of the gauges are
  painted in software, a few times a second each (a page that stood still took an eighth of it when that
  was measured, on 2026-12-09). On the 24
  processors of the machine Helox is tried on, that is two to three parts in a hundred of the machine.
- **The disk** holds WebKit, GTK and Firefox, which Redox's desktop image leaves out.

What the figures do not show is what each has: Redox's desktop image has NetSurf for a browser (Firefox,
which Redox publishes as a package, does not start on it); Helox has Firefox with sound, a session record, an installer, and the patches listed in
[docs/redox](../redox/README.md), several of which mend things both systems share (the terminal's size,
waits with a time limit, the network stack's ports).

## How it was measured

`vmtest/bench.py` starts one system in a virtual machine and prints the figures:

```bash
RIG=/tmp/bench vmtest/bench.py helox redox/build/x86_64/my-webdesk/harddrive.img
RIG=/tmp/bench vmtest/bench.py redox redox_desktop.img
```

- **The machine**: QEMU with KVM, 4 processors, 4 GB of memory, a screen of 1920x1080, the disk as NVMe,
  on a host with 24 processors and nothing else running.
- **Redox as it comes** is the desktop image of Redox's own server of 2026-12-09
  (`redox_desktop_x86_64_2026-12-09_613_harddrive.img`), the day Helox's prebuilt packages are from.
  **Helox** is the hard-drive image of the same build as the live image.
- **"There"** is the first moment from which the screen stays as it is at the end of the wait; the screen
  is looked at twice a second, so the times are good to half a second. For the sign-in screen the field
  for the name must be there. Looked at more often than that, the guest's own drawing is held back and
  the figures are wrong: Helox's sign-in page then seemed never to come.
- **Redox's boot loader waits** at a list of screen sizes for a key; the key is pressed as soon as the
  list is there, so its figure is that of a person who answers at once. Helox's boot loader does not ask.
- **Memory** is what `free` says is in use, eight seconds after the sign-in screen and a minute after the
  desktop. **Processor time** is what all programs took in 30 seconds, from two readings of `ps`, a
  desktop with nothing open and nothing touched.
- Redox was given the PS/2 keyboard: with a USB keyboard its sign-in screen took the key in one start
  of three.

Not measured: starting an app, the network, a real machine.
