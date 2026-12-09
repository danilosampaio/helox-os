# Helox OS

An operating system that keeps the Redox OS kernel and base tools and draws its whole interface, desktop
environment included, with web technology. Experimental: it runs in a virtual machine.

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
| `stage0/` | Probe page, the small server that hands files to the guest, and the measurements (`RESULTS.md`) |
| `images/` | Redox disk images from stage 0 and 1: `redox_demo.img` is the official demo image; `redox_web.img` is that image changed by hand to boot into the web desktop (WebKit's MiniBrowser, no bridge) |
| `redox/` | Checkout of the Redox build system, not kept in this repository (see below). `build-image.sh` writes our recipes and configuration into it and leaves the image at `redox/build/x86_64/my-webdesk/harddrive.img` |

## Architecture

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
desktop is written here, as web pages: the strip, the dock, the app list, the meters, Settings, the System
monitor, the sign-in and the locked screen. An app that already exists for Redox is used as it is (the
file manager, the terminal and the text editor of the COSMIC desktop, and Firefox), in a window that
Orbital manages, with Helox's colours on its title bar.

### What takes the place of what

Redox as it comes:

```mermaid
flowchart TB
  sApps["Native apps<br/>COSMIC Files, Terminal, Edit, NetSurf"]
  sUi["orblogin: sign-in screen<br/>launcher: panel and app menu"]
  sOrb["Orbital<br/>display server and window manager:<br/>title bars, placing, focus"]
  sBase["Kernel, drivers, RedoxFS, relibc"]
  sApps -->|"a window each"| sOrb
  sUi -->|"windows"| sOrb
  sOrb --> sBase
```

Helox:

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
| `orblogin` | `shell/dist/login.html`, checked by the bridge in its sign-in mode |
| `launcher` (panel, app menu) | the page's top strip, dock and app list |
| Orbital as window manager | still Orbital, which now keeps the desktop's window behind the others and still gives it the keyboard, leaves the strip and the dock free, lists the windows for the strip's tabs and hands the desktop its key combinations (`recipe/orbital/`) |
| Native apps, a process and a window each | the same, started by the session, in Helox's colours; the desktop's own apps are pages, each in a window `webdesk-view` opens for it |
| Each app reaching the system by itself | native apps still do; the desktop's own apps ask the desktop, and the desktop asks the bridge |

### Who runs as whom, and how they talk

```mermaid
flowchart TB
  subgraph rootSide["root"]
    direction LR
    init["init<br/>20_orbital"] --> orbital["orbital"] --> websession["websession"]
  end
  subgraph userSide["the person signed in"]
    direction TB
    subgraph view["webdesk-view (WebKit)"]
      direction LR
      apps["App pages<br/>a window each"]
      shell["Desktop page<br/>index.html"]
      apps -->|"through webdesk-view;<br/>permissions checked"| shell
    end
    bridge["webdesk-bridge"]
    native["cosmic-files, cosmic-term,<br/>cosmic-edit, firefox"]
    shell -->|"lines of JSON on 127.0.0.1,<br/>behind a token"| bridge
  end
  system[("Redox: files,<br/>processes, network")]

  websession -->|"starts, as that person"| view
  websession -->|"starts, as that person"| bridge
  websession -->|"starts, as that person,<br/>when the desktop asks"| native
  view -.->|"windows; reads the list<br/>of all windows"| orbital
  native -.->|"windows"| orbital
  bridge -.->|"control line:<br/>logout, check, set, start"| websession
  bridge --> system
  native --> system
```

Two walls follow from this picture. The page of one of the desktop's apps has one channel, to the window
program, which hands what it says to the desktop's page: the desktop knows what each app is allowed. And
the desktop itself is not root: what
needs root goes, a line at a time, to `websession`, which looks at each request again before doing it. The
apps that are programs of their own are outside these walls: they are ordinary programs of the person
signed in, as on Redox.

### From power-on to the desktop

```mermaid
sequenceDiagram
  participant K as Boot loader,<br/>kernel, init
  participant O as Orbital
  participant W as websession<br/>(root)
  participant G as Sign-in page<br/>(user "greeter")
  participant R as Bridge at sign-in<br/>(root)
  participant D as Desktop page<br/>(the person)
  participant S as Bridge in session<br/>(the person)

  K->>O: the ring picture, drivers, then "orbital websession"
  O->>W: runs it in the place of orblogin and launcher
  loop until shutdown
    W->>G: opens login.html in webdesk-view
    W->>R: starts the bridge with --greeter
    G->>R: name and password
    R-->>W: prints "login NAME" and ends
    W->>D: opens index.html in webdesk-view, as NAME
    W->>S: starts the bridge with a line back to itself
    D->>S: everything the desktop needs
    S-->>W: "logout" (or shutdown, reboot)
    W->>W: ends every process of NAME
  end
```

### One request, end to end

```mermaid
sequenceDiagram
  participant A as Settings (a page in its own window)
  participant V as webdesk-view
  participant P as Desktop page
  participant S as Bridge (the person)
  participant W as websession (root)

  Note over A,S: Reading the settings: no root involved
  A->>V: settings.get, on its one channel
  V->>P: handed to the desktop's page
  P->>P: is this Settings? may it read settings?
  P->>V: the request, as a line
  V->>S: over its connection to the bridge
  S-->>V: the settings
  V-->>P: handed to the page
  P-->>A: the answer, through webdesk-view

  Note over A,W: Changing the keyboard layout: root's to do
  A->>P: settings.set keymap br, as above
  P->>S: through webdesk-view, as above
  S->>W: "set keymap br" on the control line
  W->>W: is "br" a layout the system has?
  W-->>S: ok (file written, layout applied)
  S-->>A: the answer, back the same way

  Note over P,W: Opening the file manager from the dock
  P->>S: app.start files
  S->>W: "start files" on the control line
  W->>W: one of the four names it knows?
  W->>W: runs cosmic-files as the person
```

The sections below say how each of these parts works and what Redox made necessary.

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

## Put Helox on a USB stick and start a real machine from it

Starting a machine from the stick changes nothing on it: the whole system is read into memory and runs
from there, and no disk of the machine is touched unless the Install app is used (next section). Nothing
done in such a session is kept, except its record: what the system says while it runs, and screenshots and
recordings of its screen, are written to the stick itself, into files of a partition made for that ("The
record of a session", below).

What the machine needs: UEFI firmware with Secure Boot off (`mokutil --sb-state` on Linux tells), about
4 GB of memory or more (2.5 GB for the image, 1.5 GB for a session), and a stick of 8 GB or more, **whose
contents are lost**.

**Without the repository**, on Linux, one line does it all with the image of the latest release: it
downloads the image (about 540 MB), checks it, lists the USB disks it fits on, writes only after the
disk's name is typed, and reads the stick back to compare:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/danilosampaio/helox-os/main/make-stick.sh | bash
```

(That line works once this repository is public and has a release: until then, `./make-stick.sh` in a
copy of the repository, as below. A release carries two files, made from a built image with
`zstd -T0 -19 redox-live.iso -o helox-live.iso.zst` and `sha256sum helox-live.iso.zst >
helox-live.iso.zst.sha256`; the script asks for them under those names.)

**With the repository**, step by step:

1. **Build the image.** It is `redox/build/x86_64/my-webdesk/redox-live.iso`, 3.9 GB, of which 1.1 GB is
   the partition for the session's record.

   ```bash
   ./build-image.sh live
   ```

   Steps 2 to 4 are what `./make-stick.sh` does by itself: it lists the USB disks the image fits on,
   shows what is on the one chosen, writes only after the disk's name is typed, reads the stick back to
   compare, and says how to start from it (`--dry-run` shows the commands and runs none; an image may be
   named, a file or an address to download; with none it takes the newest under `images/`, else the one
   just built). By hand:

2. **Find the stick.** Plug it in and list the disks, one line each. The stick is the one with `usb` under
   TRAN and `1` under RM, of the size you expect; its name is in the first column (`sda`, `sdb`, ...). Be
   sure of it: the next step erases whatever disk is named.

   ```bash
   lsblk -d -o NAME,SIZE,TRAN,RM,MODEL
   ```

   Then see whether anything of the stick is mounted, with its name in the place of `sdX`. A path under
   MOUNTPOINTS means it is: unmount it first, with `sudo umount /dev/sdX*`.

   ```bash
   lsblk -o NAME,SIZE,MOUNTPOINTS /dev/sdX
   ```

3. **Write the image to it**, with the stick's name in the place of `sdX` (the whole disk, `sdX`, not a
   partition like `sdX1`). It takes several minutes (4 GB at the stick's own pace, about 10 MB/s on a
   USB 2 stick) and ends by itself. `oflag=direct` makes the count it shows the bytes that are on the
   stick: without it the count runs to the end in seconds, and the command then stands still for all
   those minutes while the writing really happens, which looks like a hang and is not one.

   ```bash
   sudo dd if=redox/build/x86_64/my-webdesk/redox-live.iso of=/dev/sdX bs=4M oflag=direct conv=fsync status=progress
   ```

4. **Check what was written.** This reads the stick back and compares it with the image; it prints
   `written correctly` when they are the same.

   ```bash
   sudo cmp -n "$(stat -c %s redox/build/x86_64/my-webdesk/redox-live.iso)" \
     redox/build/x86_64/my-webdesk/redox-live.iso /dev/sdX && echo "written correctly"
   ```

   To see the stick start before restarting anything, a VM can be started from it. The first line lets
   your user read the stick (until it is unplugged); the VM is given it read-only, so this start leaves
   no log on it.

   ```bash
   sudo setfacl -m "u:${USER}:r" /dev/sdX
   qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -m 6144 \
     -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -device usb-tablet -vga std \
     -device e1000,netdev=net0 -netdev user,id=net0 \
     -drive file=/dev/sdX,format=raw,if=none,id=stick,readonly=on \
     -device usb-storage,drive=stick,bootindex=0
   ```

   The same command with the image's path in the place of `/dev/sdX` (and without the first line) starts
   the image itself as if it were a stick.

5. **Start the machine from the stick.** Restart with the stick in, and at power-on press the key of the
   firmware's boot menu (often F12, F10, F8 or Esc; F2 or Del open the setup, where the boot order is)
   and choose the stick, listed by its maker's name or as "UEFI: USB".

6. **What should be seen:** a few lines of the boot loader's text for a moment, then rings of light on a
   dark ground while the system loads, with a thin line under them that fills as the stick is read (2 GB:
   from half a minute to a few minutes), then the sign-in screen with a clock. Sign in as `user` with no password. The desktop has a strip at the top and a dock at the
   bottom; the session menu at the top right shuts the machine down.

### The record of a session

A machine started from the stick has no serial line to read, so the system keeps its own account of the
start on the stick: text, pictures of the screen and recordings of it, tied together by numbers so that a
moment of the text leads to its picture and a picture to its moment of the text.

**Where.** The image has a fourth partition, FAT32, named `Helox logs` (`HELOX LOGS` as a volume), written block by block by
`build-image.sh` with three files of a fixed size: `helox.map` (where the other two lie), `helox.log`
(96 MB, made full of empty lines) and `media.tar` (1000 MB, an archive with only a note in it). Helox has
no FAT: `helox-logs` (root, from start-up; `recipe/webdesk/helox-logs.c`) finds the blocks of those files
through the map and writes over them. On any other system they are an ordinary text file and an ordinary
archive.

**The text**, `helox.log`, gets once a second what is new in

- the console, as the kernel keeps it (`/scheme/sys/log`): the kernel's own lines and those of every
  driver and service, which is what a serial line would show, crashes of programs with their registers
  and stack included;
- the log files of the session: `/tmp/webdesk-session.log` (the session script, the sign-in screen,
  Firefox, the apps), `/tmp/webdesk-NAME/session.log` and `bridge.log` (a person's desktop, with what its
  page says on its console and each load of the page), and any other `/tmp/*.log`;
- which programs started and which ended (`programs`), and the list of the windows on the screen whenever
  it changes (`windows`);
- a line for every picture and recording (`capture`).

Each piece is headed by the time (UTC) and where it is from. On top of that:

- `helox-report` (root, from start-up) says on the console, 20 seconds and 3 minutes after the start and
  then every 5 minutes, how the network stands (addresses, routes, name servers, the router and 1.1.1.1
  pinged, a name looked up and two files fetched from Redox's package server, with the times each step
  took), which interrupts came, the disks and schemes there are, and what is running; `helox-report now`
  says it on demand;
- the RTL8125 driver says every ten seconds in which anything changed how many interrupts it got and for
  what causes, how many packets it received (and how many of them damaged) and sent (and gave up), and the
  state of the link with its speed; `helox-net` says what the DHCP client answered, in full;
- before the kernel is told to shut down or restart, the session script says so in its log and has the log
  written out (`helox-logs flush`): a machine that then stays on shows in its log that it got that far.

**The pictures.** Screenshots and recordings of the screen are a thing of every Helox system, with or
without such a stick: `helox-logs` takes them, of the whole screen, every program's windows and the pointer
included, and keeps each as a file of whoever is signed in.

| Asked for with | What is kept |
|---|---|
| Ctrl+Alt+S, Print Screen, or the camera in the strip | A screenshot: `Captura de tela DATE TIME UTC.png` in the person's Pictures folder |
| Ctrl+Alt+R, or the button beside the camera | Starts a recording of the screen, and ends it: `Gravação de tela DATE TIME UTC.avi` in the Videos folder, an AVI file of JPEG frames, about three a second, any player's fare. While it runs the button is red and a red bar lies along the top of the screen. It ends by itself after ten minutes, or when the system is shut down |

A notice on the desktop says where the file is, and a small panel at the top of the screen ("E012: captura
guardada", "O que aconteceu? (opcional)") takes a few words about what went wrong: Enter or "Guardar"
keeps them in a text file beside the picture or the recording, under the same name ending in `.txt`;
"Pular", Escape, or leaving the panel alone for 45 seconds adds nothing. The panel is drawn over whatever
window is in use, which keeps the keyboard until the panel is clicked. The keys work wherever the keyboard is, with the desktop's
page dead as well: Orbital counts them (`recipe/orbital/7-screen-capture.patch`) and gives the screen to
`helox-logs`. The session tells it who is signed in (`/tmp/helox-session-user`); it tells the desktop
whether a recording runs (`/tmp/helox-logs.status`) and what it kept (`/tmp/helox-logs.event`).

On a system that keeps its record on the stick, each of them also goes to `media.tar`, in a folder named
after the start of the system (`20261207-132431/`), as an event with a number: `E012` when a person asked
for it, `A012` when nobody did. The number is in the file's name (`E012-screenshot-132459.png`), drawn
with the time in the picture's bottom left corner (in every frame of a recording too), and in the line the
log has at that moment (`[13:24:59 capture]` / `E012 screenshot ...: kept as
20261207-132431/E012-screenshot-132459.png`). There, besides:

- the keys work on the sign-in screen too, where nobody's folders are to be had;
- nobody asking, a screenshot is kept when the console reports a crash (a program's exception, a panic),
  and one a minute while the screen changes;
- with each screenshot a person asked for, at both ends of a recording and with the screenshot of a crash,
  `helox-report`'s account of the system goes to the log by itself, and the log says every 5 seconds how
  far a recording is;
- what a person writes about a screenshot or a recording (below) reaches the log as
  `E012 description: ...`. (The window program writes the words to `/tmp/webdesk-NAME/notes.log`, one of
  the files the log follows.)

A bar flashes blue along the top when a screenshot was kept. Each start adds to the ones before; a log
three quarters full, or an archive seven eighths full, is started over at the next start.

**To read it**, back on Linux with the stick in (no root needed):

```bash
./read-stick-logs.py
```

It mounts the partition read-only through udisks, and writes under `stick-logs/<now>/` (beside the script)
a folder for each start of the system: `log.txt` (the log of that start), the pictures and recordings, for each recording a
folder with one frame of it every two seconds (when `ffmpeg` is installed), and `events.md`, the list of
the events with the time, the file, the line of `log.txt` each one happened at and what the person wrote
about it, followed by the lines of the log that look like trouble (crashes, panics, errors, things that
failed), each with its line number. By hand:
`udisksctl mount -b /dev/sdX4`, then `cat -s "/run/media/$USER/HELOX LOGS/helox.log"` and
`tar -xf "/run/media/$USER/HELOX LOGS/media.tar"`.

The stick then holds what the session printed and showed: names of the networks around, the machine's
addresses, titles of windows, what programs wrote to their error output, whatever was on the screen when a
picture was taken. Passwords typed are not in the text, and the wireless passphrase is not either; a
recording shows what the screen showed. Writing the image to the stick again empties it. On a system
installed to a disk, or started from an image without that partition, `helox-logs` finds no such files and
keeps no record, only the person's own screenshots and recordings; it only ever looks at USB disks, never
at a disk inside the machine. For Helox to reach the stick it runs from, Redox's USB storage driver had to be
switched on and mended (`usbscsid-real-sticks.patch` under "Changes we keep to Redox's own code"); as a
side effect any USB stick now shows up as a disk scheme (`/scheme/disk.usb-...`), though nothing mounts it.

In a VM this works with the image as a read-only USB stick and no other disk (sign-in screen about 20 s
after power-on). On a real PC (AMD, 24 processors) it has been started five times so far (2026-12-03 and 04).
The first two times the USB keyboard and mouse stopped answering within seconds of the sign-in screen:
both causes were in Redox's USB controller driver and are mended
(`recipe/base/xhcid-usb-quiet-devices.patch`). The third time keyboard and mouse worked and the desktop
was used, and after a few minutes the whole screen stood still: the kernel's clock went wrong each time
the machine's 32-bit timer started again from zero, which a VM never shows
(`recipe/kernel/hpet-counter-rollover.patch`). The fourth time (2026-12-04) the sign-in screen was alive
and neither keyboard nor mouse answered: the USB controller driver starts each device's driver with a
fork, and now and then the new process hung on a lock that another thread held at that instant, before
any device was set up. With the machine's USB controller handed to a VM that happened in 2 starts of 9
(`recipe/base/xhcid-usb-starter.patch`; all three under "Changes we keep to Redox's own code"). The
fifth time, with that fix, keyboard and mouse worked and the system was used for 20 to 25 minutes without
standing still; told to shut down, it stayed on the picture of the rings for ever. Redox's ACPI driver
wrote the power-off state into the wrong bits of the machine's power register, which only a VM takes for
"power off", and a restart would have hung as well, the kernel waiting for a PS/2 controller that this PC
does not have (`recipe/base/acpid-shutdown-sleep-type.patch`, `recipe/kernel/reset-without-8042.patch`).
The image with these two has not been on the real PC yet. On a real machine it is Redox's own hardware
support that decides, and these are the things worth noting when trying one:

| Check | If it fails |
|---|---|
| The rings appear after choosing the stick | The firmware did not start the boot loader: Secure Boot on, or the machine starts by BIOS, not UEFI |
| The sign-in screen appears | The system did not come up: note what is on screen and how long it was left |
| The keyboard types and the pointer moves | Redox has drivers for USB and PS/2 input; a laptop's touchpad on I2C has none. A Bluetooth keyboard or mouse does nothing (Redox has no Bluetooth); a wireless set works through its own USB receiver. Plug into the machine itself, not into a hub |
| The top strip shows a network address (the last meter) | Wired network on a few Intel and Realtek cards (the RTL8125 among them); wireless on the Intel AX200 only, joined in Settings |
| The Install app lists the machine's disk | NVMe and SATA (AHCI) disks are known to Redox; a disk it does not list cannot be installed to |
| Programs open and the Terminal answers | All the machine's processors are in use since 2026-12-03; until then the kernel was built for one (see the known problems) |

To use the stick for something else afterwards, give it a new partition table and file system with the
system's disk tool (on Fedora, "Disks": Format Disk).

## Install Helox beside another system

A session started from the stick has one more app, **Install Helox**. It copies the running system to a
disk of the machine and leaves everything else on that disk as it was.

What it needs:

- **A machine that starts by UEFI**, and a disk with a GPT partition table and an EFI partition, which is
  what any system installed on such a machine has made. A machine that starts by BIOS has no place to add
  a second system without changing the first one's boot loader, and is not handled.
- **Free space on the disk, 3 GB at least, that belongs to no partition**, or a partition that may be
  erased. Helox cannot shrink another system's partition: nothing on Redox knows how to resize ext4, btrfs
  or NTFS. The space has to be freed beforehand, from the other system or with a tool such as GParted.
  Shrinking a partition is the one risky step of the whole thing, and it is not done by us: have a copy
  of what matters before doing it.

The steps:

1. Start from the stick, sign in, open the app list (Alt+Space) and choose **Install Helox**.
2. The app lists each disk with its partitions, what each holds, and its free stretches. Choose **Install
   here** on a free stretch and say how many gigabytes Helox gets, or **Use this partition** on one that
   may be erased (it asks to be told so). USB disks are listed and not offered.
3. **Install**. A partition is made in the free space, the system is copied into it, and Helox's boot
   loader is put in the disk's EFI partition as `\EFI\helox\bootx64.efi`, beside the others. It takes
   under a minute on an SSD.
4. **Restart with the stick still in**, and start from the stick once more. At that start Helox's boot
   loader finds the loader that was installed and adds a boot entry named "Helox" to the firmware, at the
   end of its list. (Redox itself cannot reach the firmware's settings; its boot loader can.)
5. Shut down, take the stick out, turn the machine on. **The system that was there starts as before.**
   To start Helox, open the firmware's boot menu at power-on and choose "Helox".

What is written, and nothing else: the partition table (one entry added, when a partition is made), the
new partition, and one new file in the EFI partition. `installer/` is the program (`helox-install`); the
session's root script runs it when the app asks. It also runs on Linux against an image file, which is how
it is checked: on a test disk with another system's boot files, two ext4 partitions with files and free
space, after an installation made from the app in a VM, every byte outside those three places was the
same as before, both ext4 file systems were sound with their files unchanged, the other system's loader
was identical, and the machine then started Helox from the firmware's "Helox" entry without the stick.

It has not been used on a real machine. Firmware differs between makers in how it keeps boot entries;
if "Helox" does not show in the boot menu after step 4, the firmware's own "boot from file" (in its setup
or boot menu) can start `\EFI\helox\bootx64.efi` directly. To remove Helox again: delete its partition
and the `EFI/helox` folder of the EFI partition from the other system, and the "Helox" entry with
`efibootmgr` (`sudo efibootmgr` lists the entries, `sudo efibootmgr -b NNNN -B` deletes one).

## The wireless network

Redox has no wireless networking. Helox has a first one, for one card: the Intel Wi-Fi 6 AX200.

- **The driver** is `wifi/iwlwifid`, in Rust, after OpenBSD's `iwx(4)`: it loads the card's firmware
  (`firmware/iwlwifi-cc-a0-77.ucode`, Intel's, with its licence beside it; installed to
  `/usr/lib/firmware/`), scans, joins a network and carries Ethernet frames for the network stack as
  `network.<card>_iwlwifi`, which the stack names `wlan0`. With it go `wifi/wpa` (the WPA2 key handshake,
  with its own SHA-1, HMAC, PBKDF2 and AES: no outside code) and `wifi/ieee80211` (the frames). The three
  are built inside Redox's base package: `build-image.sh` copies them in and `recipe/base/wifi-crates.patch`
  names them there. `cargo test` runs on the host in `wifi/wpa`, `wifi/ieee80211` and
  `wifi/iwlwifid/hosttest`.
- **What it can do:** open networks and WPA2 with a passphrase (CCMP), on 2.4 and 5 GHz, at the plain
  802.11a/g rates: about 12 Mb/s measured on the real card. Not yet: the faster modes (HT, VHT, HE), WPA3,
  WPA1/TKIP, hidden networks, roaming between access points, power saving.
- **The driver's own files**, in the scheme `wifi`: `status` (`state=idle|scanning|connecting|connected|failed`,
  the network, the signal, the reason of a failure), `networks` (a line a network heard: address, signal,
  channel, `open`, `wpa2` or `unsupported`, the name in hexadecimal), both for anyone to read, and
  `control`, for root to write: `scan`, `connect NAME-HEX [PASSPHRASE-HEX]`, `disconnect`.
- **Choosing a network** is in Settings. The desktop asks the session's root script, which keeps the
  choice in `/etc/webdesk/wifi` (root's alone: the passphrase is in it) and tells the driver.
  `helox-net`, root's too and started with the system, joins that network again whenever the card is
  idle, and asks for an address (`dhcpd wlan0`) once it is on.

## Test a driver on a real card of this machine

A PCI card can be handed to a VM while Linux goes on using the machine's other cards, so a driver for
it is tried with the serial console at hand and no restart. The card must be alone in its IOMMU group
(`ls /sys/bus/pci/devices/0000:63:00.0/iommu_group/devices`), and QEMU must be allowed to lock the
VM's memory:

```bash
sudo prlimit --pid $$ --memlock=unlimited:unlimited      # the shell that will start the VM
sudo vmtest/pci-to-vm.sh take 0000:63:00.0               # Linux lets go of the card
NET="-nic none -device vfio-pci,host=0000:63:00.0,x-no-mmap=on" vmtest/boot.sh
sudo vmtest/pci-to-vm.sh give 0000:63:00.0               # afterwards: Linux's driver takes it back
```

`x-no-mmap=on` is needed: Redox's PCI daemon measures a 64-bit region with the card still decoding it,
which for a moment puts the region at an address beyond what KVM can map, and QEMU ends. After
`make r.base` in `redox/` (seconds, from the edited source tree), the new programs can be fetched into
a VM that has the emulated card and the VM started again on the real one with `KEEP=1`.

A USB controller is handed over the same way, with everything plugged into it (`lsusb -t` and
`readlink /sys/bus/usb/devices/usb3` tell which controller a keyboard is on). If that is the keyboard
and mouse in use, Linux has neither meanwhile, so the give-back has to be timed in the same command:
`sudo sh -c 'vmtest/pci-to-vm.sh take 0000:66:00.0 && sleep 780; kill "$(cat qemu.pid)"; sleep 5;
vmtest/pci-to-vm.sh give 0000:66:00.0'`, with the VM started by a script that was already waiting for
the card. That is how the driver-start hang of 2026-12-04 was caught, which no emulated device showed.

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

## What is on the desktop

| | |
|---|---|
| Files | COSMIC Files, Redox's port of the file manager of the COSMIC desktop: a program of its own, in a window of its own over the desktop (see "Apps that are programs of their own") |
| Terminal | COSMIC Term, likewise, with bash as its shell (started through `webdesk-shell`, see below) |
| Text editor | COSMIC Edit, likewise |
| Web browser | Firefox, Redox's port of it: a program of its own, in a window of its own (see "Firefox") |
| Settings | Keyboard layout, language (Portuguese or English), time zone, and the password of the person signed in |
| System monitor | Processor, memory and disk in use, how the first two went over the last two minutes, and the processes |
| Meters | At the right of the top strip: processor, memory, disk and network, each a small drawing that opens into its figures; made of the same parts as the System monitor (`shell/src/meters.tsx`) |
| Notices | Short messages at the top right, from the desktop or from an app (`shell.notify`), gone after a few seconds |
| Screenshot and recording | Print Screen, Ctrl+Alt+S or the camera in the strip: a picture of the whole screen, the windows of every program included, in the Pictures folder. Ctrl+Alt+R or the button beside the camera: a recording of the screen, started and ended, in the Videos folder ("The record of a session") |
| Volume | A button in the strip, on machines whose sound the system can play: a slider from 0 to 100 and a mute button; a short note is played at the loudness chosen. The bridge reads and writes Redox's mixer (`/scheme/audio/volume`; `sound.status`, `sound.volume`) |
| App list | Alt+Space or the mark at the left of the top strip: type part of a name, Enter opens it |
| Shortcuts | Alt+Tab goes round the windows, Alt+F4 closes the one in front, Ctrl+Alt+T opens a terminal, Ctrl+Alt+L locks the screen, Ctrl+Alt+S takes a screenshot |
| Locked screen | Everything stays open behind it; the password of the person signed in opens it |

What is copied can be pasted inside the same program, and among the desktop's own pages; not yet from
one program into another (Orbital has a clipboard, but neither GTK nor the COSMIC apps use it on Redox:
the terminal says "error writing to clipboard: unimplemented").

## Apps that are programs of their own

Since 2026-12-04 the desktop no longer tries to be every app. What belongs to the desktop itself stays a
web page (the strip, the dock, the app list, the meters, the System monitor, Settings, the locked screen);
an app that already exists for Redox is used as it is, in a window of its own that Orbital manages, and
only its colours are ours. Today those are the file manager, the terminal and the text editor of the
COSMIC desktop (`cosmic-files`, `cosmic-term`, `cosmic-edit`), which Redox's desktop image already has,
and Firefox, which has a section of its own below.

- **Starting one.** The dock and the app list know these apps by a name (`native` in `shell/src/apps.ts`).
  The desktop asks the bridge (`app.start`), the bridge asks the session's root script on its line
  (`start files|terminal|editor|browser`), and the script, which knows the four names and no others, runs
  the program as the person signed in, in the desktop's language. The script starts it, not the bridge,
  because the script has one thread (see the fork defect under "Known problems").
- **The terminal's shell.** COSMIC Term starts the shell named by `SHELL`, which the session sets to
  `webdesk-shell`: it names the shell's group as the terminal's foreground group and becomes bash. On
  Redox a new pseudo-terminal has no foreground group, and bash, finding itself in the background, gave up
  job control. Ctrl+C needed a change to Redox as well (`recipe/base/ptyd-foreground-signal.patch`). It
  also names the terminal in `TTY`, where Redox's `sudo`, `su` and `passwd` look for the terminal to ask
  the password on; without it `sudo` said "a terminal is required to authenticate".
- **The desktop stays behind.** Its window is marked as a desktop (`GDK_WINDOW_TYPE_HINT_DESKTOP`), which
  our change to GTK's Orbital back end turns into a window Orbital keeps at the back
  (`recipe/gtk3/desktop-window.patch`); Orbital, changed, still gives it the keyboard when it is clicked
  (`recipe/orbital/1-back-window-focus.patch`). For what the desktop shows over everything (the app list,
  the locked screen) the page asks to be in front (`program.front` in `shell/src/program.ts`), and goes
  back behind when an app is opened. A menu or a meter's panel of the strip does not bring the desktop in
  front, which would hide the window in use: the page says where the menu is (`program.over`; in its own measure, which `webdesk-view` turns
  into the screen's dots: GTK's Orbital back end enlarges a page on a dense screen, 1920 by 1080 being
  1634 of the page's units wide), and Orbital,
  changed, draws the desktop over the other windows at that place only and hands it the pointer there
  (`recipe/orbital/6-desktop-over-windows.patch`). A click on another window closes the menu (the page
  sees its window lose the keyboard); when the menu or the app list closes otherwise, the window that had
  the keyboard gets it back.
- **The strip and the dock stay free.** Orbital, changed, keeps new and maximized windows out of the rows
  named in `/usr/share/ui/orbital.toml` (`work_area_top`, `work_area_bottom`: 36 and 124 pixels;
  `recipe/orbital/2-work-area.patch`).
- **Colours.** COSMIC apps read their theme from files, one to a setting. `theme/cosmic-theme-gen` (a
  program for the host, built against the revision of libcosmic the apps were built with) writes them
  from Helox's colours into `theme/cosmic/`, which the image has as `/usr/share/cosmic`. To change a
  colour: edit `theme/cosmic-theme-gen/src/main.rs`, then
  `cargo +nightly build --release && ./target/release/cosmic-theme-gen ..` in that folder.
  The same folder holds one setting of the terminal that is not a colour, written by hand: its ground is
  see-through (`com.system76.CosmicTerm/v1/opacity`, 75 of 100), so the backdrop shows behind what is
  typed; its header stays solid.

- **Tabs and key combinations.** Orbital, changed, lists the windows (`/scheme/orbital/windows`: a line
  for each, and it takes `focus N`, `hide N`, `close N`; `recipe/orbital/3-window-list.patch`). The window
  program reads the list a few times a second and tells the desktop's page of each change; the strip
  shows a tab for each window, of either kind (`shell/src/outside.ts`, `Taskbar.tsx`): a press brings the
  window up, a press on the tab of the one in use puts it out of sight. The desktop's key combinations
  (Alt+Tab, Alt+F4, Alt+Space, Ctrl+Alt+T, Ctrl+Alt+L, Ctrl+Alt+S) go to the desktop's window whichever
  window has the keyboard (`desktop_keys` in `orbital.toml`; `recipe/orbital/4-desktop-keys.patch`), and
  the desktop acts on the window in use: Alt+Tab brings up the one left alone the longest.
- **The desktop's own apps** (Settings, the System monitor, the installer, About) are pages, each in a
  window the window program opens for it (`webdesk-view.c`, "Windows outside the desktop's page"), with
  the title bar Orbital draws, in Helox's colours (`orbital.toml` and the buttons in `theme/orbital/`).
  So one of them and a program's window can be seen side by side.

Not there yet: the dock does not mark the COSMIC programs as running. Nothing opens a picture: the
desktop's picture viewer went with its file manager, and COSMIC Files has no app to hand one to. The window
list is read by asking again and again (every 300 ms), since Orbital has no way yet to tell of a change.

## Firefox

The web browser is Firefox: Redox's port of it (Firefox 150, the package Redox's server has), started from
the dock like the other programs. Until 2026-12-06 the desktop had a browser of its own, sites shown by
the desktop's engine inside one of the desktop's windows; it is gone, with the "sites kept as apps" that
were made of it.

Redox publishes the package, but on Redox as it comes Firefox does not start (it stands still before its
first line, tried 2026-12-04 with every package up to date). What it took to make it run, and run well:

- **A window.** This Firefox draws through Wayland only, and Orbital does not speak Wayland. Redox has a
  small Wayland server to put in between (`smallvil`, an example of the Smithay library, drawing with
  OpenGL through winit), which as packaged serves no program at all. Helox has its own, `wayland/`
  (`webdesk-wayland COMMAND`): the same library without winit or OpenGL. It opens one Orbital window,
  starts the program with that window as the place for its windows (the screen it names to the program
  is the real one, see "Its screen" below), copies what the program draws into the window
  with the processor (the program hands over plain memory), and hands on the window's keys, mouse and
  wheel. The program's main window always fills the Orbital window and is told so, and told that someone
  else draws its title bar: what the person sees is an Orbital window like any other, with Helox's title
  bar, named after the page. A dialog of the program is drawn in the middle of the same window. Closing
  the window asks the program to close (so it can ask about what is unsaved); a second press does not
  wait. Keys go by the layout chosen in Settings (the session passes its name on, `XKB_DEFAULT_LAYOUT`).
  `WEBDESK_WAYLAND_LOG=1` makes it print what Orbital tells it.
- **The C library.** Twelve patches to Redox's (`recipe/relibc/`, the table below): one is Redox's own fix,
  newer than the library the packages are built with; the others are ours. Without the first four
  Firefox does not get to a window. Without the fifth and sixth it does, slowly and at a price: four to
  eight of its threads span for ever at full speed, and the page took 70 to 90 seconds to show in a VM
  with four processors, where it now takes about ten.
  Without the ninth, and the second as it is since 2026-12-07, Firefox fell in its first half minute about
  every other time it opened a page that starts OpenGL (YouTube): its heap was written over, in two ways,
  both from Mesa being loaded (the table tells them).
- **The kernel**, two patches. `recipe/kernel/event-poll-leftovers.patch`: `poll` came back at once for
  ever in any program built on GLib's main loop, Firefox's page process among them, and the kernel ran
  out of memory after some fifteen minutes of that. `recipe/kernel/lock-notice-kept.patch` is one of
  the three under "Its databases" below.
- **The file system**, two patches. `recipe/redoxfs/mapped-pages.patch`: not Firefox's fault, but Firefox
  is what makes it bite: it creates, maps into memory and deletes files all the time, and after that a
  new file could be read as the bytes of a deleted one. `recipe/redoxfs/sync-directory.patch` is the
  second of the three below.
- **Its databases.** Firefox keeps nearly everything in SQLite databases (history, cookies, what pages
  store), and three defects, each small, made them fail: pages got errors from `localStorage` and
  IndexedDB (YouTube gave up on a video after half a minute), and from its second start on Firefox said
  its bookmarks and history would not work. `fsync` on a directory was refused, which SQLite takes for
  a failed transaction when it is asked to make the removal of its journal last
  (`redoxfs/sync-directory.patch`). The locks of a program that ended without unlocking were kept for
  ever, so the next Firefox found its own databases locked (`kernel/lock-notice-kept.patch`). And a
  refused lock was reported with a number SQLite does not know as "locked", so it said the disk had
  failed (`relibc/9a-lock-refused-errno.patch`). `vmtest/fslocks.c` shows the three, and says "ok" on
  Linux.
- **Its time zone.** A browser whose time zone is called "UTC" is taken for a machine by YouTube: the
  video plays for half a minute and then the player says "Something went wrong" (its error
  `ump.spsrejectfailure`: the server stops sending, because its check of the browser, BotGuard, did not
  pass). Fedora's own Firefox does the same when started with `TZ=UTC`, and plays under any other zone,
  London's included, whose time is the same. Redox gives programs no zone, so Firefox said UTC. The
  session now tells Firefox, and the other programs that are not pages, the zone chosen in Settings
  (`TZ`, in `recipe/webdesk/websession`), which needed the C library mended first: it ended any program
  told a zone that has numbers for a name, as "-03", which is every zone of Brazil
  (`relibc/9b-zone-without-letters.patch`). Found by making Fedora's Firefox like this one a setting at
  a time until it failed too; shown on the way not to matter: WebAssembly and the JavaScript compilers
  (missing here), a sound output, WebRTC, the list of media devices, software drawing, few fonts,
  HTTP/3, the cookies, and `Math.pow` (the C library's `pow`, which here rounds the last digit
  otherwise than Linux's).
- **Its screen.** The Wayland server told Firefox that the screen was as large as its window, 1920x1047
  on a 1920x1080 monitor, and Firefox tells pages. YouTube holds a screen no monitor has against the
  browser: not enough to refuse it, but with it one more small thing did (a cold start, a busy machine),
  and the video stopped after half a minute as above, about two times in three in a VM. The server now
  announces the whole screen (`wayland/src/state.rs`), and windows are still made as large as the Orbital
  window. How it was found, for the next time: YouTube's answer to the browser check carries its
  verdict in the open, as the length of the "integrity token" (the answer to `api/jnn/v1/GenerateIT`, or
  to `youtubei/v1/att/log`, whichever the page uses): 80 characters for a browser it has nothing
  against, 84 with one thing against it (plays), 88 refused (UTC gives that by itself, and so does a
  Firefox 150 that says it has no mouse), 92 seen once. A Firefox Nightly 150 on Linux can be made to
  record those answers (a `firefox.cfg` with `general.config.sandbox_enabled` false; release builds
  refuse that) and then be given Helox's traits in groups: of some thirty, alone or together, only the
  odd screen size counted, and only on a connection over TCP and IPv4 (with HTTP/3 or IPv6, which Helox
  has not, it did not). Many new sessions at once from one IPv4 address are held against each other
  too, which is a trap for such tests: two at a time, not six. With the screen right, the video played
  8 times of 8 in a VM (two starts of the system, the first Firefox and three more each). What is
  left: the first Firefox after a start of the system still gets one mark more often than not (84,
  which plays; once 88, which played too), and a restarted one none; in 190 things a page can ask, the
  two differ only in speed.
- **Its sound.** Redox builds Firefox with no output for sound at all (`--disable-audio-backends`; the
  `libpulse.so.0` that package looks for when it runs is only asked its version). Helox builds Firefox
  itself, from Redox's recipe with that one option changed to `--enable-audio-backends=pulseaudio`
  (`recipe/firefox-helox/`: about an hour at three jobs, which is the most it is given: ten took all
  26 GB of memory; `build-image.sh` copies the recipe only when it differs, so the build is kept). That
  backend looks up PulseAudio's client library by name when Firefox runs, and Helox has one of its own
  under that name: `recipe/webdesk/libpulse-helox.c`, the 78 functions the backend asks for, played
  through Redox's mixer (`/scheme/audio`, 44100 Hz; Firefox hands over 48000 Hz, brought to it by a line
  between neighbouring samples), installed as `/usr/lib/libpulse.so.0`. Firefox is told to play from the
  page's process (`media.cubeb.sandbox` off). In a VM with a sound card a YouTube video played with its
  sound from the first Firefox after a start of the system: 106 s of sound in the VM's recorded output
  without a gap of 20 ms, and the video 100 s on after 100 s. `HELOX_PULSE_LOG=1` (or a path) in
  Firefox's environment makes the library say what it does. The mixer's volume, which the strip's
  control sets, is Firefox's too.
- **Two things its package leaves out**, which the desktop's package adds: `/usr/lib/firefox/dummy`, the
  name under which the port starts its own helper processes (a link to `firefox`), and Helox's settings
  (`recipe/webdesk/firefox-helox.js`, installed where Firefox reads its packager's): few processes, no
  title bar of its own, pages drawn by the processor, no updates or reports by itself.
- **A limit on open files** (`recipe/base/procmgr-open-files-limit.patch`): Redox said "no limit", and a
  helper of Firefox's that closes every descriptor up to the limit never got to its work.

The session starts it (`start browser` in `recipe/webdesk/websession`) as
`webdesk-wayland /usr/bin/firefox`. A second press on the dock's icon brings its window up instead of
starting it again. `firefox` and `nspr` are held back from `pkg`'s updates, with the C library they were
tried with.

What is not right yet: the menus and words of Firefox are in English whatever the desktop's language
(the package has no other); the pointer keeps Orbital's arrow over links and text (Orbital has one
pointer for every window); there is no sound; once a page is open Firefox says, in a bar under its address field, that its
bookmarks and history will not work because one of its files is in use (why is not found yet; the
pages themselves work); what is copied in Firefox cannot be pasted in another program, nor the other
way round; and with Firefox open a session uses about 3 GB of memory, so 4 GB is the least a machine
should have.
None of this has been tried on a real machine yet.

## How apps reach the system

This is about the desktop's own apps (Settings, the System monitor, the installer); the apps that are
programs of their own reach the system as any program does. A page of the desktop's has its own window
and cannot reach the bridge. It asks the desktop (`shell/src/apps/client.ts`) on the one channel it has,
to the window program, which hands the request to the desktop's page with the number of the window it
came from; the desktop knows which app has that window (`shell/src/outside.ts`), checks the permissions
listed for that app in `shell/src/apps.ts`, and only then passes the request to the bridge
(`shell/src/broker.ts`). The answer goes back the same way. The token never leaves the desktop's page: it
arrives after the `#` of the address the session opens, and is removed from the address at once. In an
ordinary browser the pages are framed by the desktop's page instead and ask it by `postMessage`; the
desktop then knows the app by the frame the message came from.

Two requests are answered by the desktop itself: `window.title` (what the window's title bar says besides
the app's name) and `shell.key` (one of the desktop's key combinations was pressed while the app had the
keyboard, which only happens in an ordinary browser now: on Redox, Orbital hands those to the desktop).

## How the session works

`/usr/lib/init.d/20_orbital` starts Orbital, Redox's display server, with `/usr/bin/websession` in
the place of its login screen and launcher. That script is the only part that runs as root. It loops:

1. **Sign-in screen.** `shell/dist/login.html` in the desktop's window, as the user `greeter` (an account
   of its own, whose password is made up at each build). Beside it the bridge runs as root in its
   `--greeter` mode, where it reaches nothing but the check of a name and a password against Redox's user
   files, and the orders to restart or shut down. Root itself is refused. What is settled it prints, and ends.
2. **Desktop.** `websession-user`, as whoever signed in: the bridge (`--control-fd 3 --answers-fd 4`) and
   the window on `index.html`. What only root can do, the desktop asks the bridge for, and the bridge
   writes it, a line at a time, on the line `websession` reads: `logout`, `shutdown`, `reboot`; `check
   PASSWORD` (the locked screen) and `password OLD NEW`, each password as an `h` and the hexadecimal of its
   bytes, which `websession` hands to `webdesk-bridge --verify` or `--set-password`; and `set keymap|
   timezone|language VALUE`, which it looks at again before writing the file in `/etc/webdesk/`; and
   `install list` and `install start DISK free FIRST SECTORS` (or `partition NUMBER`), for which it runs
   `helox-install`, leaving the list of disks and the installer's progress in files the bridge reads.
   All but the first three are answered, `ok` or `no`, on the bridge's other line. At a sign-out every process of that
   user is ended and the loop starts over, reading the settings again.

The window is `/usr/bin/webdesk-view` (`recipe/webdesk/webdesk-view.c`), with nothing but a WebKit view,
kept on screen by `websession-window`, which starts it again if it exits; and it exits by itself when its
page has not loaded twenty seconds after it started (now and then, once in six starts of the system on
24 processors, the engine's helper for the page stops for good before the page is there, and the
picture behind the window, the rings, stayed on screen for ever). Orbital only owns the screen
and the input; everything visible is a web page. Logs are in `/tmp/webdesk-session.log` (root's part) and
`/tmp/webdesk-NAME/` (a session's).

The window covers the screen by being created with the screen's size, moved to the origin once shown and
then put full screen. Each step is needed with GTK's Orbital back end: a window without a size starts at
200x200 and a later resize never reaches the page; Orbital centres a new window; and a window put full
screen keeps the place it had.

## From power-on to the sign-in screen

Nothing is asked, and the only text is the boot loader's first lines, there for the moment it takes to
find the system. The screen is drawn in three places, each taking over from the one before, and tells
how far the start has come by the backdrop's moon, which sits where the backdrop has it and comes
out of an eclipse as the start goes on:

- the boot loader, which also no longer stops at its list of resolutions when the screen says its own. It
  draws the dark ground, the dock's mesh of light along the bottom and the moon in a total eclipse (dim
  and red) before it reads anything long; from a stick, where it copies the whole system to memory, the
  mesh moves and the Earth's shadow leaves the moon as the copy goes, nearly all the way
  (`recipe/bootloader/quiet-boot.patch`);
- the kernel, which draws nothing and no longer writes its log across the picture
  (`recipe/kernel/quiet-screen.patch`);
- Redox's boot log program, `fbbootlogd`, in the place of the log, which still goes to the serial console:
  the same mesh, moving, and the moon brought the rest of the way out of the shadow
  (`recipe/base/fbbootlogd-splash.patch`);
- `webdesk-splash`, a window that stays at the back for as long as the system is up, so that the moments
  with no page on screen show the backdrop's picture, whose moon is the clear one. The desktop's window is see-through until its page has painted.

In the VM the sign-in screen is there about five and a half seconds after power-on
(`stage3-boot-frames-on-redox.png`, one frame every half second).

## What Redox made necessary

- **The window** (see above): size before showing, move after, then full screen.
- **The clock of Redox's network stack is made to run** (`recipe/base/netstack-tcp-timing.patch`). It stood
  still: the stack handed its TCP library the moment it had started as the time of every look, so nothing
  that waits for a time ever happened, an acknowledgement that is held back for a moment least of all.
  With the usual rule that a small piece is not sent while an earlier one is unacknowledged, the second
  small piece on a connection waited until the other side had something to say. Seen from a page: answers
  arriving one question late, a terminal one keystroke behind, apps taking 9 to 14 s to open. The patch
  also turns that rule off for every connection, since programs cannot here (`TCP_NODELAY` is unknown to
  Redox's C library) and the stack looks at its clock only every half second when nothing else stirs it.
- **The network stack starts without a network adapter** (`recipe/base/netstack-two-adapters.patch`).
  Redox's gave up when it found none, and with it went `127.0.0.1`: the sign-in screen's bridge could not
  listen, and the session started the sign-in screen over every two seconds behind the boot picture. That
  is what a real machine showed whose adapters (Realtek RTL8125, Intel AX200 Wi-Fi) Redox has no driver
  for: the rings and a pointer, for ever. `-nic none` on a VM shows the same.
  After it: twenty questions over the bridge's connections answered in under a millisecond each, the
  desktop there 2 s after signing in, Terminal and Files open 0.2 to 0.7 s after the click.
- **The desktop's page speaks to the bridge through the window program**, not through a WebSocket of its
  own: `webdesk-view` keeps two connections of lines to the bridge (requests up, answers down) and passes them to and from the top page only, so the pages of apps cannot reach the bridge at all.
  In a browser on the host the page uses the WebSocket (`shell/src/bridge.ts` picks). That path still has
  what was built against the late answers before their cause was found: it never waits on its socket and
  both ends send empty messages. Not yet taken out, nor tried on Redox without them.
- **The keyboard layout is set in two places from one name** (`/etc/webdesk/keymap`, `br` in this image):
  Redox's input daemon, for what is typed outside the desktop, which got a Brazilian ABNT2 table with its
  dead keys (`recipe/base/inputd-keymap-br.patch`); and GTK, which ignores the daemon's characters and
  reads key numbers against the keyboard tables of X, where it had the American layout written in
  (`recipe/gtk3/keyboard-layout.patch` makes it take `XKB_DEFAULT_LAYOUT`, which `websession` sets).
- **The time zone travels in the page's address** (`/etc/webdesk/timezone`, then `tz=` after the `#`), and
  the pages format times with it. Setting `TZ` for the session made WebKit's web process abort.
- **`/etc/inputrc` tells bash to keep eight-bit characters**, or accented letters typed in the Terminal
  were taken byte by byte as commands.
- **GTK's hidden clipboard window is made before the desktop's window** (`webdesk-view.c`). Orbital gives
  the keyboard to every new window, and GTK makes that one the first time anything is selected or copied:
  the first accent typed after the desktop came up (its composition counts) took the keyboard away until
  a click. For the same reason nothing of the engine's that is a window apart is used: its menu on the
  right button and its hints (what a `title` shows when the pointer rests) are off, and Settings draws its
  own lists, since a `select`'s list is such a window there, with a title bar and out of place.
- **The language is a setting of the desktop**, passed to the pages in their address like the time zone:
  the engine there always says English.
- **The session runs as `user`, not root.** The system starts `websession` as root and it starts itself
  again through `webdesk-as` (`recipe/webdesk/webdesk-as.c`; Redox's `su` only gives an interactive shell).
  The whole script changes user, not only the programs it starts: a root parent is not told when a child
  of another user ends. It also matters when memory runs out: the kernel then kills the newest process
  that is not root's, and when everything was root's it had nothing to kill and panicked.
- **The fabric under the dock is drawn on a 2D canvas**, with the perspective computed in
  `shell/src/fabric.ts`: no WebGL there, and CSS 3D transforms are not painted. It is drawn 12 times a second
  at rest and 25 while something on it is changing; at rest the desktop takes about 30% of one core in the VM.
- **The session watches the start of the window** (`recipe/webdesk/websession`) and starts it again if
  WebKit's helper processes are not there after fifteen seconds. It cannot help when it is the session's own
  shell that hangs (see the known problems).

## Changes we keep to Redox's own code

Redox takes no contributions written with a language model, so what we fix in its code stays here, as
patches applied when the image is built. Today that is eight packages, `base`, `bootloader`, `gtk3`,
`kernel`, `orbital`, `pkgutils`, `redoxfs` and `relibc`, each with a folder in `recipe/` (a folder's
patches are applied in the order of their names, which is why some begin with a number):

| File | What it does |
|---|---|
| `rev` in each folder | The revision of Redox's repository the patches are made for: the one the prebuilt package came from |
| `bootloader/boot-entry.patch` | The boot loader, when it finds a Helox installed on a disk of the machine with no boot entry for it, adds one to the firmware (see "Install Helox beside another system") |
| `pkgutils/hold-and-retry.patch` | `pkg` leaves alone the packages named in `/etc/pkg/hold`, and asks again when a name is not resolved at the first try |
| `bootloader/quiet-boot.patch` | The boot loader takes the screen's own resolution without showing its list, and paints the boot picture: the dark ground, the dock's mesh of light along the bottom, and the backdrop's moon where the backdrop has it, in a total eclipse that ends as a live image is copied to memory. Painting is kept to a twentieth of the time and writes only what changed since the last frame, because the screen's memory is slow to write before the system is up (on the Beelink the copy took five minutes while every frame was written whole, ten times a second). What the copy took and how much of it was painting is handed to the kernel (`BOOT_COPY_SECONDS`, `BOOT_PAINT_FRAMES`, `BOOT_PAINT_PERCENT`), and the system's report says it |
| `fbbootlogd-splash.patch` | The boot log program shows a picture instead of the log: the desktop's dark ground and, along the bottom where the dock will be, the dock's mesh of light, moving (the drawing of `shell/src/fabric.ts` again, in Rust, fifteen frames a second for the first minute and a half), and the backdrop's moon, which it brings out of the eclipse from where the boot loader left it, in six seconds; the desktop's picture, which comes next, has the same moon in the same place |
| `procmgr-eintr.patch` | The process manager waits again when a signal interrupts it, instead of dying |
| `netstack-tcp-timing.patch` | The network stack's clock runs, and TCP sends small pieces at once (see above) |
| `netstack-two-adapters.patch` | The network stack takes every adapter (cable ones as `eth0`..., wireless ones as `wlan0`...) instead of the first only, with its files for `eth0` and `wlan0`, and starts with none at all, for the machine's own addresses (see above) |
| `netstack-wake-in-time.patch` | The network stack asks for its next look at the clock after every packet and every request, when what they made due is sooner than the look already asked for; it did so only at each look, so an acknowledgement held back for 10 ms went out up to half a second late, and the other side waits for it before sending the rest of an answer. And a connection may hold 1 MiB of what came in (64 KiB before, the most TCP can offer without scaling: 25 Mb/s at best over 20 ms) and 512 KiB of what goes out |
| `netstack-wire-traffic.patch` | The network stack counts the bytes it takes from the network's cards and gives to them, and `/scheme/netcfg/traffic` reads as the two numbers, "RECEIVED SENT". The desktop's bridge passes them on (`net.status`), and the side panel's network instrument shows what comes in and goes out each second |
| `rtl8125.patch` | A driver for the Realtek RTL8125 (2.5 Gb/s) network adapter, as a second chip inside Redox's `rtl8168d`. It says in its log, every ten seconds in which anything changed, how many interrupts came and for what causes, how many packets it received (and how many damaged) and sent (and gave up), and the state and speed of the link. The chip is kept from interrupting while its causes are read, cleared and acted on, and let interrupt again after that, and it is looked at every 100 ms whether it interrupted or not: on the real PC (interrupts by message) a cause that arrived while the others were being cleared was never told of, no interrupt came after it, and nothing was received from the first busy seconds on (2026-12-07; the change is not yet seen on the card) |
| `dhcpd-interfaces.patch` | The DHCP client takes the interface and how many times to ask (`dhcpd [-v] [INTERFACE [TRIES]]`), and asks again every three seconds instead of once: at start-up the link is often not up yet |
| `dhcpd-name-server-file.patch` | The DHCP client also writes the name server it was given to `/etc/net/dns`. It left it only with the network stack (`/scheme/netcfg`), which programs of an ordinary user cannot open: the terminal and Firefox went on asking the server the image is made with |
| `wifi-crates.patch` | Names our wireless driver and its two libraries (`wifi/`) among base's crates and drivers |
| `inputd-keymap-br.patch` | A Brazilian ABNT2 layout for the input daemon, with dead keys, and the PS/2 driver passes on the key that layout has beside the right Shift |
| `gtk3/desktop-window.patch` | A window marked as a desktop (`GDK_WINDOW_TYPE_HINT_DESKTOP`) is one Orbital keeps behind every other, with no title bar; `gtk_window_set_keep_above` puts a window in front of all others while it is on, and a desktop goes back behind them when it is off (both did nothing on Orbital) |
| `orbital/1-back-window-focus.patch` | A window Orbital keeps at the back is given the keyboard like any other, when it opens and when it is clicked: it stays drawn behind. Orbital never focused such a window, which is right for a wallpaper and wrong for a desktop with things to type into |
| `orbital/2-work-area.patch` | `work_area_top` and `work_area_bottom` in `/usr/share/ui/orbital.toml`: rows of the screen that windows are kept out of when they open or are maximized (the desktop's strip and dock). Orbital only knew the height of its own launcher's bar |
| `orbital/3-window-list.patch` | Orbital tells which windows there are and takes orders about them: `/scheme/orbital/windows` reads as a line for each window (its number, whether it has the keyboard, whether it is hidden, its title) and takes `focus N`, `hide N` and `close N`. The desktop's strip of tabs is made of this |
| `orbital/4-desktop-keys.patch` | With `desktop_keys = true` in `orbital.toml`, the desktop's key combinations (Alt+Tab, Alt+F4, Alt+Space, Ctrl+Alt+T, Ctrl+Alt+L, Ctrl+Alt+S) go to the window kept at the back, whichever window has the keyboard, and the window in use does not see them; and a window put in front of all others is given the keyboard |
| `orbital/5-wheel-under-pointer.patch` | The mouse wheel turns what the pointer is over (and, with the pointer over no window, what has the keyboard). Orbital handed the wheel to the first window in its drawing order, which is the window in use only while no window is marked to stay in front of the others; GTK keeps such a window, never seen, for what is copied, so on Helox no wheel turned anything in any window |
| `orbital/7-screen-capture.patch` | For the record of a session kept on the stick. `/scheme/orbital/screen` reads as the first display as it stands when opened (width, height, then its pixels), the pointer on it. With `capture on` written to the list of windows by a program that keeps such things, Ctrl+Alt+S and Ctrl+Alt+R are counted (and go to no window; `capture shot` and `capture record` written there count the same), `/scheme/orbital/capture` reads as the two counts, and `capture bar RRGGBB` / `capture bar off` draws or removes a bar four dots high along the top of the screen, over everything |
| `orbital/8-key-letter-with-ctrl.patch` | A key pressed with Ctrl or Alt keeps its letter in the key event. Orbital now sends text apart from keys and every key event without a letter, and the programs built on winit (the COSMIC ones) know which key it was by the letter only: Ctrl+X, Ctrl+C, Ctrl+U were no key at all in the terminal |
| `orbital/9-desktop-bottom-edge.patch` | A pointer that moves on the last two rows of the screen is the desktop's, whatever window is there: that is how the dock is called up over a window that lies on it (the desktop then names the dock's place with `over`) |
| `orbital/9a-maximized-window.patch` | With `maximized_without_title` in the configuration, a window as large as it goes has no title bar: the desktop's strip shows its name and its buttons. The list of windows tells which windows are so (its third field: 0 in sight, 1 hidden, 2 in sight and as large as it goes), and `max N` written to it makes a window so, or as it was before. Named 9a, not 10: the patches are applied in the order of their names as text |
| `orbital/9b-screen-when-drawn.patch` | Orbital takes the screen when it has a window drawn to show, not at its start with nothing on it: the moment in between was a blink of black between the boot's picture and the desktop's. If no window comes it takes the screen after eight seconds all the same |
| `orbital/6-desktop-over-windows.patch` | `over X Y WIDTH HEIGHT ...`, written to the list of windows, names places where the window kept at the back is drawn over every other window and gets the pointer; `over` alone ends it. The desktop uses it for the menus and panels of its strip, so that opening one does not hide the window in use |
| `gtk3/keyboard-layout.patch` | GTK takes the keyboard layout from `XKB_DEFAULT_LAYOUT` instead of always the American one |
| `gtk3/pointer-leave.patch` | When the pointer leaves a window for another, the page in it is told a place outside the window. Orbital says only that the pointer left; GTK's back end passed on the last place it had seen, inside the window, and WebKit went on taking the pointer to be there: an icon of the dock stayed lit and raised after the pointer had gone up into a program's window |
| `kernel/futex-private-key.patch` | A thread that waits since before a fork is woken again: waits on a process's own memory are filed by address space and address, not by the frame, which a fork's copy-on-write changes |
| `kernel/futex-wake-unmapped.patch` | A wake at an address that is no longer mapped wakes nobody and is no error: the C library does that when a thread ends after whoever joined it has freed its control block, and the error made the thread abort |
| `kernel/kill-while-blocking.patch` | A thread marked to be killed by another processor while it is going to sleep is not put to sleep, so that a program with several threads finishes ending (see the known problems) |
| `kernel/oom-other-processor.patch` | Out of memory, the kernel does not take apart a process that is running on another processor: it marks it and waits for it to end itself |
| `kernel/irq-vector-reservation.patch` | An interrupt vector handed to a driver is recorded as taken (a mask was shifted twice), so each driver gets its own instead of all sharing one and being woken for each other's interrupts |
| `kernel/hpet-counter-rollover.patch` | The clock of a real machine no longer jumps. Outside a VM the kernel tells the time from the HPET, and took the time since the last tick as counter minus comparator without minding that both start again from zero: on a 32-bit HPET (AMD's, every five minutes) the clock leapt five minutes ahead for a few milliseconds and back, and whatever went to sleep in that moment, and every processor that switched tasks in it, stood still until the next leap, so the screen froze for minutes. It also went back 4 ms at almost every tick, when read between the timer firing and the tick being counted. The count at the last tick that was counted is now kept beside the time and both are taken modulo 2^32; a late or lost tick is made up for. To see it in a VM the KVM clock must be off (`-cpu host,kvmclock=off,kvmclock-stable-bit=off`), or the kernel never uses this path, and since QEMU's HPET has 64 bits the unpatched code must be made to read its two values as 32 (`& 0xFFFF_FFFF`): the screen then freezes every 43 s |
| `kernel/reset-without-8042.patch` | Restarting works on a machine without a PS/2 controller. The kernel asked that controller for the reset first, waiting with no limit for it to be ready; where there is none the wait never ended, and where the firmware plays one the request may hang. It now writes first to the reset register the firmware names in its ACPI tables (the FADT's, when that is a port), then to the chipset's port 0xCF9 (a warm reset, then a cold one), then asks the keyboard controller, with a limit to the wait, before the triple fault that was already the last resort. The kernel's log says which way was taken (`Reset with ACPI: 0xF to port 0xCF9` in QEMU) |
| `acpid-aml-of-ours.patch`, `acpi/aml-string-not-utf8.patch` | acpid no longer ends at start on a machine whose ACPI tables hold a string that is not UTF-8 (the Beelink with a Ryzen AI 9 HX 370 has one): the interpreter of those tables, Redox's copy of the `acpi` crate, unwrapped the conversion, and without acpid the machine cannot be switched off. The crate is not part of base's source: `build-image.sh` puts a copy of it, at the commit base's lock file names and with the second patch, beside the source as `helox-acpi`, and the first patch has base build with that copy. Tried with a table made for it (`-acpitable` in QEMU): the panic before, none after |
| `acpid-shutdown-sleep-type.patch` | Shutting down turns a real machine off. The ACPI driver put the sleep type of `\_S5` into the lowest bits of the PM1 control register instead of bits 10 to 12, and wrote over the rest of the register. QEMU's type for power-off is 0, so there it made no difference; on a real machine the type is not 0, the write asked for nothing, and the system stood on the boot picture for ever. The type now goes where it belongs, to both control blocks when the machine has two, first alone and then with the enable bit, and the other bits are kept as the firmware left them. A VM cannot show the difference (its type is 0): only a real machine does |
| `ihdad-output-pin.patch` | The sound driver (HD Audio) picks an output that exists. It took the first pin whose configuration names a speaker, headphones or a line out; codecs mark every pin the board does not use as a speaker that is not connected (Realtek's `0x411111f0`), and on the Beelink (ALC897) that was pin `0x12`, which leads nowhere: "failed to find path to DAC 0:12", no driver, and with it no sound service. Now a pin counts only when the board connects it and it can drive a signal; headphones win when plugged in, then the machine's own speaker (which has no jack to ask), then a line out; the way from the pin to a converter is searched through every connection, not only the one selected at power-on; the audio function group is switched on first, and the external amplifier control (EAPD) is set on every pin that has one, as the speaker's amplifier is often wired to another pin's. The pin and path chosen are said in the log. Only a speaker, headphones or a line out are taken: a graphics card's sound controller (the sound that goes with the picture, HDMI or DisplayPort) is a controller of its own that comes first, and took the one sound device's name from the machine's speaker |
| `rtcd-clock-not-ahead.patch` | The clock is not ahead. The program that reads the machine's clock at the start handed the kernel that time as the time the kernel started, though the kernel had by its own count been running for a while: a few seconds on a real machine, and in a virtual one since the machine was switched on, so that the clock was ahead by as long as the boot loader had taken (eleven seconds, and forty-five before the boot loader was made quick) |
| `ptyd-foreground-signal.patch` | Ctrl+C, Ctrl+\\ and Ctrl+Z in a terminal reach the command in the foreground. When a session leader makes a pseudo-terminal its controlling terminal (COSMIC Term's shell does), the daemon keeps a handle that stands for the leader's own group and sent those signals there, ahead of the group a shell names with `tcsetpgrp`; a shell with job control runs each command in a group of its own, so the command never got them. The named group now comes first. The desktop's own terminal never met this because it left that call out |
| `usbscsid-real-sticks.patch` | USB sticks work as disks. Redox ships its USB storage driver switched off ("causes XHCI errors"): started by the controller's driver it died at once, waiting for init to hear that it was ready; at start-up it asked the stick for mode pages and read with 16-byte commands, which many sticks lack; it aborted on any stall. Now it is an ordinary program, asks only what every stick answers (INQUIRY of 36 bytes, TEST UNIT READY until ready, READ CAPACITY), reads and writes with the 10-byte commands, at most one page per command (the controller's driver hands data over as one piece, which must not cross a 64 KiB line), fetches the sense data after a refusal and tries again, and recovers from a stall instead of aborting. What `helox-logs` writes the session's log through. Seen on QEMU's stick and, with `xhcid-usb-transfer-size.patch`, on a real stick on a real AMD controller handed to a VM |
| `xhcid-usb-input.patch` | The USB controller driver no longer loses an event that arrives before its reader is ready, nor trusts a wake-up that a fork can lose: USB keyboards and pointers keep working |
| `xhcid-usb-quiet-devices.patch` | The USB controller driver answered one request at a time, to its end, so the read of a device with nothing to say (a mouse standing still, a receiver's extra interface) held back every other device of the controller; drivers hid that by asking each device to repeat itself every 4 ms, which real devices often refuse. Such reads are now set aside and answered when the device speaks (`xhci/scheme/serve.rs`), and devices are asked to speak only on a change. A refused request (a stall) no longer leaves the device's control endpoint halted, which also stopped everything. And a key held on a USB keyboard repeats (`usbhidd`), which nothing did |
| `xhcid-usb-transfer-size.patch` | A transfer out to a USB device ends on a real controller. Each piece of a transfer says how many packets of it are still to come; the controller's driver said 16 after the only piece, whatever its length. QEMU's controller does not look at that; a real one (AMD, 1022:151B) waited for the rest and never reported the transfer done, so a USB disk never answered its first command and the stick the system was started from could not be written (found with the PC's own controller and stick handed to a VM). Now the count is what it is: none after the last piece |
| `xhcid-usb-starter.patch` | The USB controller driver starts the drivers of the devices (keyboard, mouse) from a process of its own with a single thread, split off before the driver has other threads (`xhcid/src/spawner.rs`). It used to fork where it stood, and a process made by a fork keeps for ever the locks that the parent's other threads held at that instant: when one of them was inside the C library's allocator, the new process stood still before it became the device's driver, the thread that enumerates the ports waited for it, and no USB device worked until a restart. To see it at will, give the driver a thread that does nothing but allocate: no device comes up; with the patch all do |
| `procmgr-open-files-limit.patch` | The number of files a program may have open has a limit, 1024 until the program asks for more and 65 536 at most (the size of the C library's table), where Redox said "no limit". A program that closes every descriptor it might have inherited, up to the limit, as many do between `fork` and `exec` (Firefox's helpers among them), set out to close four thousand million and never got to its work |
| `kernel/event-poll-leftovers.patch` | `poll` no longer comes back at once for ever, and no longer eats the kernel's memory. The kernel serves `poll` as one call that registers the files, waits and unregisters them, on a queue kept for the thread. When nothing was ready and the caller would not wait, and when a signal ended the wait, the call left without unregistering. Two things followed. The zero timeout of a poll that would not wait stayed in the queue for the next poll, which then came back at once with nothing, however long it meant to wait: a program that asks first without waiting and then with, which is GLib's main loop and so every GTK program, never slept again (3.7 million polls in 40 seconds in one of Firefox's processes). And the files went on sending their events to a queue that nobody read: after some fifteen minutes the kernel had no memory left (`failed to allocate kernel heap`, in `WaitQueue::send_locked`) and everything stopped. Now what a call registered goes when the call ends, whatever its end, and a call starts by throwing away what an earlier one left in the queue |
| `kernel/lock-notice-kept.patch` | A program's locks on a file (`fcntl` `F_SETLK`) end with the program. The file system keeps the locks and has to be told when the file is closed; it asks the kernel for that notice in its answer to the lock, and the kernel kept the request in a flag of the open file that every later answer on that file rewrote: one `fstat` after the lock and the notice was never sent, so a program that ended without unlocking (Firefox always does) left its locks for good, until the next start of the system |
| `kernel/quiet-screen.patch` | The kernel does not write its log over the boot picture. It writes it on the screen the boot loader tells it of, from its first line until the display driver takes over, which showed as a second of text across the picture; when the boot loader says the screen holds a picture (`BOOT_PICTURE=1` in what it hands the kernel) the log goes to the serial line and the kernel's own record only. A panic is still written on the screen |
| `redoxfs/mapped-pages.patch` | A file is what was last written to it, also when it was mapped into memory before. The file system keeps the pages of a mapped file to answer later reads and mappings from them, under the file's number, and kept them after the last program had closed the file. Four things were wrong, all shown by `mmapstale.c` (beside `forktest.c` in the notes of the Firefox work): a file written to and mapped again showed its old bytes; unmapping a private mapping that could be written (every library a program had loaded, when the program ended) wrote those old pages back over the file on the disk; a new file that was given the number of a deleted one, which is the place of its node on the disk and is given again at once, was read and mapped as the deleted file; and a read of a mapped file went on past its end to the end of the page, in zeros. Now the pages go when nobody has the file open or mapped; pages from before a write are read again at the next mapping; only a shared mapping is written back; a read stops at the file's end; and truncating counts as a write. With it the daemon also stops growing by the size of every file ever mapped |
| `redoxfs/sync-directory.patch` | `fsync` on a directory succeeds, where it was refused ("bad file number"). Every change to a directory is on disk when the call that made it returns, so there is nothing to do, but programs call it to make the creation or removal of a file last, and SQLite reports a transaction as failed when it cannot |
| `relibc/1-nested-dlopen.patch` | Redox's own fix (its commit `ec9b4e52`, of 2026-12-04, newer than the library the packages are built with): `dlopen` held the linker's lock while it ran the start-up code of what it loaded, and start-up code that calls `dlopen` or `dlsym` itself waited for that lock for ever. Firefox does, in the first line of its start |
| `relibc/2-dlopen-tls-other-threads.patch` | The thread-local variables of a library loaded with `dlopen` work in every thread. In a thread started after the `dlopen` the blocks of all such libraries lay on top of each other; in a thread that existed before it they were not there at all (a null pointer). And the list of such libraries, where a library's place is its number, is one for the whole process: a thread that had not looked since another thread's `dlopen` used to add its libraries to its own old copy of the list, and that copy became everybody's. Mesa's `libEGL` then got the place of a library with 16 bytes of thread-local variables for its 64, and wrote over the next block of the heap (the pointer to the text `eglInitialize` was found in the heap's list of free blocks). A `dlopen` that fails also gives back the numbers it took |
| `relibc/3-condvar-monotonic-clock.patch` | A wait with a time limit counted from the start of the system waits that long. `pthread_condattr_setclock` stored the clock in a copy of the attributes, so the limit was always read as a date: a limit counted from the start of the system was "long ago" and the wait came back at once (or, taken the other way, never). The clock is now kept, in a bit of the condition variable itself, which had no room for a field |
| `relibc/4-small-thread-stack.patch` | Asking for a thread stack smaller than the library's minimum gives the minimum, not an error. Rust's standard library believes the minimum on Redox is 4 KiB and asks for what the program wants; Firefox asks for 32 KiB and gave up at the refusal |
| `relibc/5-fd-table-lock-order.patch` | The C library keeps the process's table of file descriptors behind two locks that only spin, and `dup2` (and `fcntl` to duplicate) took them in the opposite order of `open`, `close` and `dup`. A thread in each then held the lock the other wanted, for ever, and every thread that touched a file descriptor afterwards span with them: this was Firefox's threads at full speed and its slow start. One order now, and both held to the end |
| `relibc/6-fork-held-locks.patch` | The process a `fork` makes has one thread, and used to keep for ever whatever lock another thread of its parent held at that instant: the table of file descriptors (the child then span at its first `close`) or the allocator (it then slept at its first allocation; this is the defect the USB driver's patch above works around). `fork` now holds those locks itself while the address space is copied, and the child gives them back first thing. `forktest.c`, threads that open, duplicate and allocate while the main thread forks, never ended before; with this and the patch above, 450 forks in ten seconds and no child lost |
| `relibc/7-poll-count.patch` | `poll` answers the number of descriptors with something to say, not the number of events (one descriptor can have two), and leaves out an event that names another descriptor than the one asked about in its place |
| `relibc/8-name-lookup.patch` | Names are looked up at the name server the network gave. The DHCP client leaves that server with the network stack (`/scheme/netcfg/resolv/nameserver`), and the C library read `/etc/net/dns` instead, a file nothing writes: every lookup went to the public server the image is made with. The question is now also asked up to three times in the seven seconds it used to wait for one answer, only an answer to that question is taken, and the socket is closed (each lookup left one open, in the program and in the network stack, for as long as the program ran). `dnstest.c`: 48 names from one thread, 15 to 30 unanswered before on this network; none after. Only root reads that scheme: for everyone else the server comes from `/etc/net/dns`, which `base/dhcpd-name-server-file.patch` has the DHCP client write |
| `relibc/9-first-weak-definition.patch` | Of several weak definitions of a symbol the dynamic linker takes the first, as it does of global ones; it took the last. The prebuilt `nspr` package's three libraries each carry a whole copy of the C library (5.5 MB each), and `regcomp`, `regexec` and `regfree`, weak in the C library, were theirs for every program that loads them: Mesa reads its configuration with them when OpenGL starts, and the copy's `regfree` gave to its own, never used, heap what the real one had allocated. Firefox opening YouTube in a VM with one processor: 8 falls in 8 before, 4 in 8 with this alone, none in 16 with the second patch's correction too |
| `relibc/9a-lock-refused-errno.patch` | A lock that another program holds is refused with `EAGAIN`, as POSIX has it; the file system's `EWOULDBLOCK` is another number on Redox, and SQLite, which knows the two POSIX names, took it for an input/output error |
| `relibc/9b-zone-without-letters.patch` | A program told a time zone whose time has no letters for a name does not end. The time zone database calls the time of many zones by its numbers ("-03" for all of Brazil); the library asked for the letters and stopped the program when there were none ("Wrong timezone"), in `tzset`, which nearly every program calls. It now uses the numbers, as the database writes them. Without this no program could be given a Brazilian zone through `TZ` |
| `relibc/9c-time-difference-borrow.patch` | A wait with a time limit ends when the limit is up. The library takes one time from another with a wrong sign where a second has to be borrowed (`timespec::subtract`), so a limit given by the wall clock that lay past the turn of a second came out up to two seconds too long: `pthread_cond_timedwait` on a condition variable of the usual kind, `pthread_mutex_timedlock`, `sem_timedwait`, the timed read-write locks and what a timer has left. A thread that looks at its work every 4 ms waited 2 s about once a second. `vmtest/timedwait.c` shows it (longest round 1998 ms before, 12 ms after) |

`build-image.sh` pins each package to its `rev`, applies every `*.patch` of its folder in the order of
their names, and throws the fetched source away when either changes. A new folder with a `rev` file is
all it takes to change another of Redox's packages (its recipe is looked for by name under
`redox/recipes/`), plus marking it `"source"` in `config/my-webdesk.toml`. To move to a newer Redox: put the new revision in `rev`,
run `git apply --check` for each patch against that revision, and mend the ones that no longer apply. The
rest of Redox (C library, Orbital, WebKit) comes prebuilt from Redox's package server.

### Installing and updating packages with `pkg`

Redox's package manager works as on Redox: `pkg search`, `pkg install nano`, `pkg remove`, `pkg update`,
from Redox's server (`/etc/pkg.d/50_redox`). One thing had to change. `pkg update` replaces every installed
package that differs from the server's of the same name, and the packages built here with our patches
differ: unchanged, it put Redox's own `base`, `bootloader`, `gtk3` and `kernel` back and undid every fix
above. So this image's `pkg` skips the names in `/etc/pkg/hold`, for `update` and for `install` alike, and
says so (`Held back by /etc/pkg/hold: ...`). The file names the patched packages (six since `orbital` joined them), `orbdata`, whose `orbital.toml` the image replaces, and `relibc`, the C
library, which stays in step with the kernel. To let one go, take its line out.

Tried in a VM: `nano` installed and ran; `pkg install base` did nothing; `pkg update` replaced 130 packages
and held those six; after a restart the desktop came up and a terminal opened. What this does not give: the
held packages only change with a new Helox image, and a package from the server may one day want a newer C
library than the one held (it then fails to start; nothing else is harmed). The cure for both is a package
server of Helox's own, which does not exist.

### The rest of Redox, which comes ready-made

That server keeps one build of each package, the latest, and so does the one the cross compiler comes
from: a build of ours made on another day gets other versions, and a version once replaced cannot be
downloaded again. Three things stand against that:

- **A list in the repository**, `config/prebuilt-packages.lock`, written by every build: each prebuilt
  package with the day it was built, the commit of Redox's recipes it came from, its hash and size, and
  the hashes of the cross compiler's archives. A change in it after a build means the server had newer
  packages, and says which.
- **A kept copy of the files themselves**, outside the repository (they are binaries, 900 MB): the 135
  packages as downloaded and the three archives of the cross compiler, in one tar. It is kept beside the
  repository where the image is built (`../helox-os-packages/`) and attached to a release of the
  repository on GitHub named for its day: `packages-2026-12-06` for the images of that day, the first
  with Firefox (`packages-2026-12-03` before it). With the list
  alone the same image could still be made, by compiling every package from Redox's sources at the commits
  the list names: hours of it, WebKit alone two to four by estimate.
- **A pinned build**, `PINNED=1 ./build-image.sh`, which takes nothing newer from the server than what is
  already under `redox/`. To build an old image again: `tar -xf helox-prebuilt-DAY.tar -C redox/` and then
  the pinned build. It still reads from the network what stays available by version: the sources of the
  packages we patch (Redox's GitLab, at the revisions in `recipe/*/rev`) and the Rust crates named in the
  `Cargo.lock` files.

To move everything to a newer Redox: build without `PINNED`, run the tests, and when the image is good
commit the new list and keep a new copy:

```bash
cd redox && { find recipes -path '*/target/x86_64-unknown-redox/source*' \( -name '*.pkgar' -o -name '*.toml' \) ! -name source_info.toml; \
  ls prefix/x86_64-unknown-redox/*.tar.gz; } | tar -cf ../../helox-os-packages/helox-prebuilt-$(date +%F).tar -T -
```

To add one prebuilt package and leave the others as they are (how Firefox came in): a pinned build
fetches nothing, so put the package where the build looks for it, by hand, then build pinned and keep a
new copy as above.

```bash
cd redox/recipes/wip/web/firefox && mkdir -p target/x86_64-unknown-redox && cd target/x86_64-unknown-redox
curl -O https://static.redox-os.org/pkg/x86_64-unknown-redox/firefox.pkgar && mv firefox.pkgar source.pkgar
curl -O https://static.redox-os.org/pkg/x86_64-unknown-redox/firefox.toml && mv firefox.toml source.toml
```

## Known problems

- Network adapters without a driver leave the machine without a network (the desktop itself works).
  Driven: Intel e1000 and ixgbe, Realtek RTL8139, RTL8168/8169 and, ours, RTL8125 (seen on the real card
  handed to a VM: address by DHCP, HTTPS, a 20 MB download at 0.6 to 2.3 MB/s, which is slow and not yet
  looked into), and virtio. No USB adapters. `helox-net` (root, from start-up) asks for an address on
  every interface that has none, every few seconds, so a cable plugged in later is taken up; but once one
  interface has an address the other is left without, and that does not change until a restart: two
  interfaces on one network confuse Redox's stack (it picks the source address by one rule and the way
  out by another).
- While on a wireless network the card does not look for others: after a minute and a half the list in
  Settings shows only the network it is on, and "look again" does nothing. To change networks, forget
  the present one first.
- The wireless network: an address, once given, is never asked for again (a lease that runs out is not
  renewed), and it stays after another network is chosen, until a restart; a card that stops answering
  is noticed only when something is sent; on the 2.4 GHz band one run lost 4 pings of 40.
- Mended on 2026-12-06: names that were not resolved (`curl: Could not resolve host`, Firefox's "Server
  Not Found"), about one in eight in a VM and one in two on the network Helox was first tried on. The C
  library asked the public name server the image is made with (9.9.9.9), whatever server the network
  gave by DHCP, once, and waited seven seconds; from that network 9.9.9.9 leaves half the questions
  unanswered, also when asked from Linux. See `relibc/8-name-lookup.patch` and
  `base/dhcpd-name-server-file.patch` in the table: the first alone mended it for root only.
- A keyboard or pointer plugged into a USB hub does not work: Redox's hub driver ends at its start
  (`usbhubd`: "Failed to open XhciClientHandle"). Plug them into the machine itself.
- No Bluetooth: Redox has neither a stack nor a driver for it, so a Bluetooth keyboard or mouse does
  nothing on Helox.
- Mended on 2026-12-06 in the C library (`recipe/relibc/`, see the table of patches): a wait with a time
  limit that never ran out, or ran out at once, in programs that count the limit from the start of the
  system (Rust's `Condvar::wait_timeout`, `park_timeout`, `recv_timeout`; shown with the C calls
  themselves, not tried again from Rust); and the process made by a `fork` in a program with several
  threads, which stood still for ever when another thread held the allocator's lock at that instant
  (the USB controller driver's own way round it, `recipe/base/xhcid-usb-starter.patch`, stays).
- The boot loader no longer offers its list of resolutions, live mode or the editing of the boot
  environment when the screen reports its own resolution. To get them back, build without
  `recipe/bootloader/quiet-boot.patch`.
- When the desktop's window appears, its title bar shows for about half a second at the top of the screen
  before the window goes full screen.
- An account whose password was never set is entered with any password, as Redox's own login does; `user`
  is such an account in this image.
- With more than one processor Redox did not hold up: programs hung when they ended, and running out of
  memory stopped the machine. What was found on a VM with four processors, and what was done:
  - **Mended: a wake-up lost across a fork.** The kernel filed a wait (a futex) under the frame of the
    memory waited on; a fork leaves that frame shared copy-on-write, the parent's next write to it (the
    one that goes before a wake) moves the parent to a new frame, and the wake looked where nobody waited.
    A thread waiting since before the fork then slept for ever: any program with threads that starts
    another program, the desktop's window among them. `vmtest/futex-after-fork.c` shows it in its first
    round, **with one processor too**; with `recipe/kernel/futex-private-key.patch` 200 rounds of 200 pass.
  - **Mended: a kill lost when a program ends.** When a program's main thread ends, its other threads are
    marked to be killed and made runnable. The mark is acted on where a system call ends, from a copy each
    processor takes when it switches to a thread. A thread marked by another processor at the moment it
    was going to sleep, between blocking and switching away, found itself runnable, went back to its
    program as if woken, came round to wait again, and then slept for good; its program never finished
    ending, and whatever waited for that program waited for ever. This was the hang: four loops of
    `echo b | sort -u` side by side all stopped within 15 seconds (`sort` keeps a thread waiting for work).
    With `recipe/kernel/kill-while-blocking.patch` a thread so marked is not put to sleep: more than
    10 000 such runs went by without a stop, and `vmtest/killview.sh` (kill the desktop's window, let the
    session start it again) passed its 25 rounds.
  - **Mended: the kernel panicked when it ran out of memory.** It ends a process to free memory, and when
    that process was running on another processor an assertion of its own failed (`assertion failed:
    !self.running`, from `exit_context` in the page fault handler) and everything stopped. With
    `recipe/kernel/oom-other-processor.patch` such a process is marked instead, and ends itself within a
    moment: three programs eating memory at once were killed one after another and the rest went on.
  - **Mended from the kernel's side: a thread that aborted as it ended.** Redox's C library ends a
    thread by marking its result ready and then waking whoever joins it, through a word in the thread's
    control block. A joiner that was not yet asleep sees the mark and unmaps the block at once; the wake
    then named memory that was gone, the kernel answered with an error, and the library aborted the
    thread, in a handler that needs the same block (an invalid opcode, then a page fault at the block's
    address, 5 times in 19 000 threads of `vmtest/thread-join-storm.c`, after which the program stood
    still). With `recipe/kernel/futex-wake-unmapped.patch` such a wake is no error: 20 000 threads made
    and joined with no fault. The library still frees the block too early; nothing else was seen to
    trip on it.
  - **Not mended: the kernel loses memory for every thread that ends.** About 77 KB each, never given
    back, not even when the program is gone: 34 000 threads made and joined took 2.6 GB and the machine
    ran out. A run of `sort`, which has threads, costs about 80 KB; a program of one thread about 4 KB.
    It is so with one processor and without our patches too. Not found yet.

  The kernel is built for all processors again (`recipe/kernel/one-processor.patch` is gone). To build it
  for one, comment `"multi_core"` and `"numa"` out of the default features in the kernel's `Cargo.toml`.
- Redox's process manager could die of an interrupted read (`panicked at src/procmgr.rs:102:40: failed to
  get next event: Interrupted system call` on the serial console, three times in one test run), after which
  nothing could start a process. `recipe/base/procmgr-eintr.patch` makes it wait again. The panic could not
  be provoked on purpose afterwards, with or without the patch, so the patch is backed by reading the code
  and not by a test; it does not cure the hangs above.
- Sound on the Beelink is not yet confirmed. In a VM with a sound card (`-device ich9-intel-hda -device
  hda-output`) the system plays: the note of the strip's volume control and Firefox's sound are in the
  VM's recorded output. On the Beelink the sound driver did not start until
  `recipe/base/ihdad-output-pin.patch`; by its log it then chose the machine's speaker by the same path
  Linux uses (pin 0x15, mixer 0x0d, converter 0x03) and lost only the device's name to the graphics
  card's sound controller, which the patch as it is now no longer lets happen; whether the speaker is
  heard is not yet known. Without a sound card the sound service aborts at start, which is the `audiod`
  fault in the boot log, and the strip has no volume button; Firefox then plays a video at its speed,
  silent.
- The memory the System monitor shows for each process is what Redox says it has set aside, which for the
  engine's processes is more than the machine has.
- Installing has only been done in a VM (see "Install Helox beside another system"): not on a real
  machine, not on a machine that starts by BIOS, and never by shrinking another system's partition, which
  nothing on Redox can do.
- The screen's resolution cannot be chosen: it is the one the boot loader takes from the screen itself.
- Time zone, language and (for the pages) keyboard layout set in Settings hold from the next sign-in.
- A window closed with unsaved text in the editor closes without asking.
- Command-line programs show UTC: the image has no time zone files, so a zone's name means nothing to
  them (`TZ="<-03>3" date` does work). Only the pages show local time.
- Programs that wait on sockets with `poll` can hang: Python did, with a time-out set on a socket (seen
  before the network stack's clock was mended, not tried since). A Python program that starts a thread
  dies there ("missing address", illegal instruction). Checks inside the guest are better written with
  plain blocking calls and one thread.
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
