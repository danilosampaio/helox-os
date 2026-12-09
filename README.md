# Helox OS

An operating system that keeps the kernel and base of [Redox OS](https://www.redox-os.org/) (a microkernel
system written in Rust) and draws its whole interface, sign-in screen and desktop included, with web
technology. It starts from a USB stick on a real machine and in a virtual machine. Experimental.

![Helox starting: the boot animation, the sign-in screen, the desktop, then a terminal that installs htop with pkg and runs it](docs/media/helox-tour.gif)

*Recorded in a virtual machine and speeded up: the boot animation while the system loads, the sign-in
screen, the desktop, then a terminal where `sudo pkg install htop` takes htop from Redox's package server
and htop runs.*

## Install: a bootable USB stick

Starting a machine from the stick changes nothing on it: the whole system is read into memory and runs
from there. No disk of the machine is touched unless the Install app is used.

What the machine needs: UEFI firmware with Secure Boot off, 4 GB of memory or more, and a stick of 8 GB or
more, **whose contents are lost**.

On Linux, one line downloads the published image (about 540 MB), checks it, lists the USB disks it fits
on, writes only after the disk's name is typed, and reads the stick back to compare:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/danilosampaio/helox-os/main/make-stick.sh | bash
```

(That line works once this repository is public and has a release tagged `live`. Until then, from a copy
of the repository: `./build-image.sh live`, which needs podman, and then `./make-stick.sh`, which asks the
same questions and writes the image just built.)

Then restart the machine with the stick in, press the key of the firmware's boot menu at power-on (often
F12, F10, F8 or Esc) and choose the stick. A moon comes out of an eclipse while the system loads, then the
sign-in screen: sign in as `user`, with no password.

Every step by hand, the record a session leaves on the stick, installing Helox on a disk beside another
system, and the wireless network: [docs/real-hardware](docs/real-hardware/README.md). In a virtual machine
instead: [docs/build](docs/build/README.md).

## How Helox is built on Redox

Redox comes with a desktop of its own: Orbital, its display server and window manager, starts a sign-in
program (`orblogin`) and a panel with an app menu (`launcher`), and the apps are native programs that each
open windows on Orbital. Helox keeps Orbital, changed a little, and the apps that exist for Redox, and puts
a desktop of its own in the place of the sign-in program and the panel. One line of the system's start-up
is what changes hands:

```
Redox:  nowait VT=3 orbital orblogin launcher
Helox:  nowait VT=3 orbital websession
```

The desktop is a web page in one full-screen window that stays behind every other. What belongs to the
desktop is written as web pages: the strip at the top, the dock, the app list, the meters, Settings, the
System monitor, the sign-in and the locked screen. An app that already exists for Redox is used as it is
(the file manager, the terminal and the text editor of the COSMIC desktop, and Firefox), in a window that
Orbital manages, with Helox's colours on its title bar.

```mermaid
flowchart TB
  hNative["Apps that exist for Redox<br/>COSMIC Files, Term, Edit, in Helox's colours;<br/>Firefox, through webdesk-wayland"]
  hApps["The desktop's own apps: web pages<br/>Settings, System monitor, installer<br/>a window each"]
  hShell["Web desktop, one page (React)<br/>top strip with a tab for each window, dock,<br/>app list, locked screen;<br/>and the sign-in page"]
  hView["webdesk-view<br/>the desktop's window, kept at the back,<br/>and the windows of the desktop's apps"]
  hBridge["webdesk-bridge<br/>settings, figures of the machine, the session"]
  hSession["websession<br/>sign-in loop, starts the apps,<br/>the only part that is root"]
  hOrb["Orbital, with our changes<br/>windows, title bars, focus;<br/>tells the desktop which windows there are"]
  hBase["Kernel, drivers, RedoxFS, relibc<br/>with our patches"]
  hApps -->|"ask"| hShell
  hShell -->|"is the page of"| hView
  hApps -->|"are pages of"| hView
  hShell -.->|"asks"| hBridge
  hSession -->|"starts"| hView
  hSession -->|"starts"| hBridge
  hSession -->|"starts"| hNative
  hView -->|"windows"| hOrb
  hNative -->|"a window each"| hOrb
  hOrb --> hBase
  hBridge --> hBase
```

| Redox's own | In Helox |
|---|---|
| `orblogin` | a sign-in page, checked by the bridge |
| `launcher` (panel, app menu) | the desktop page's top strip, dock and app list |
| Orbital as window manager | still Orbital, which now keeps the desktop's window behind the others, leaves the strip and the dock free, and tells the desktop which windows there are |
| Native apps, a process and a window each | the same, started by the session, in Helox's colours; the desktop's own apps are pages, each in a window of its own |
| Each app reaching the system by itself | native apps still do; the desktop's own apps ask the desktop, and the desktop asks the bridge |

The desktop is not root. What needs root goes, a line at a time, to `websession`, which looks at each
request again before doing it. The whole picture, with who runs as whom and one request followed end to
end: [docs/architecture](docs/architecture/README.md).

### What Helox adds to Redox

- **A desktop made of web pages**, animated (a dock whose icons float over a cloth of light, gauges, a
  ring of windows for Alt+Tab), with the sign-in screen, Settings, a System monitor and an installer.
- **A start on real hardware from a USB stick**, with a script that makes the stick, a boot animation, and
  a record of each session written to the stick itself (the system's log, screenshots, screen recordings),
  read back on Linux with `read-stick-logs.py`. Tried on one machine so far, a Beelink SER9 (Ryzen AI 9 HX
  370): screen at 1920x1080, wired network, sound, restart.
- **An installer** that puts Helox on a disk beside the system already there.
- **Firefox that runs, with sound**: Redox publishes the package, but it does not start on Redox as it
  comes. Helox gives it a window (`webdesk-wayland`, since Orbital does not speak Wayland), builds it with
  a sound back end and gives that a `libpulse` of its own over Redox's mixer. YouTube plays.
- **A first wireless driver**, for one card (Intel AX200), with its own WPA2 handshake.
- **Fixes to Redox itself**, 66 patches so far to the kernel, the C library, the file system, the drivers,
  the boot loader, Orbital, GTK's Orbital back end and the package tool, each kept as a file under
  `recipe/` with what it mends and how it was seen: [docs/redox](docs/redox/README.md).
- **Images that can be built again**: the prebuilt part of Redox is pinned by a list in the repository and
  a kept copy of the packages.

### The stack

| Layer | What it is made with |
|---|---|
| Kernel, drivers, file system, C library | Redox OS: its microkernel, user-space drivers, RedoxFS and relibc, in Rust, with our patches |
| Windows | Orbital, Redox's display server and window manager (Rust), with our patches |
| Desktop | React 19 and TypeScript, Tailwind, shadcn/ui components, Lucide icons, bundled by esbuild into one script and one stylesheet; no server |
| The desktop's window | `webdesk-view`, in C: GTK 3 and WebKitGTK (Redox's port), one window for the desktop and one for each of its apps |
| Reaching the system | `webdesk-bridge`, in Rust: lines of JSON on the loopback address, behind a token made at each start |
| The session | `websession`, a bash script, the only part that runs as root: sign-in loop, starts the apps as the person signed in |
| Native apps | COSMIC Files, Term and Edit (Rust, Redox's ports); Firefox 150, built by Helox from Redox's port |
| Wayland programs | `webdesk-wayland`, in Rust: runs one Wayland program in a window of Orbital |
| Sound | Redox's mixer `audiod` and its Intel HDA driver; a `libpulse.so.0` of our own, in C, for Firefox |
| Installer | `helox-install`, in Rust |
| Build and tests | Redox's cookbook in podman, driven by `build-image.sh`; QEMU with KVM, driven from scripts in `vmtest/` |

Inside the code the desktop is still called by its working name, "webdesk" (`webdesk-bridge`,
`websession`, `/usr/share/webdesk`).

## Documentation

| Page | What is there |
|---|---|
| [docs/architecture](docs/architecture/README.md) | What takes the place of what; who runs as whom, and how they talk; from power-on to the desktop; one request, end to end; how apps reach the system; how the session works; from power-on to the sign-in screen |
| [docs/build](docs/build/README.md) | What is in the repository and what is not; running the desktop in the browser of the host; building the image and running it in a virtual machine; running the desktop with the bridge on the host |
| [docs/real-hardware](docs/real-hardware/README.md) | The USB stick step by step; the record of a session; installing Helox beside another system; the wireless network; testing a driver on a real card |
| [docs/desktop](docs/desktop/README.md) | What is on the desktop; the apps that are programs of their own |
| [docs/firefox](docs/firefox/README.md) | What it took to make Firefox run on Redox: a window, sound, YouTube |
| [docs/redox](docs/redox/README.md) | What Redox made necessary; every change we keep to Redox's own code; installing and updating packages with `pkg`; the rest of Redox, which comes ready-made |
| [docs/redox-pitfalls](docs/redox-pitfalls/README.md) | What Redox does differently from what a Linux program expects, with the tests that show it; where Redox's own book answers which question |
| [docs/known-problems](docs/known-problems/README.md) | What does not work, or not well |
| [docs/history](docs/history/README.md) | The first trial of WebKit on Redox, with its measurements |

For work on Helox with Claude Code there are skills in `.claude/skills/`: changing one of Redox's packages, building the image and trying it in the VM, reading YouTube's verdict on a browser, rebuilding Firefox.
