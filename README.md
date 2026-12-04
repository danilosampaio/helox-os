# Helox OS

An operating system that keeps the Redox OS kernel and base tools and draws its whole interface, desktop
environment included, with web technology. Experimental: it runs in a virtual machine.

Inside the code the desktop is still called by its working name, "webdesk" (`webdesk-bridge`,
`websession`, `/usr/share/webdesk`).

| Path | What it is |
|---|---|
| `shell/` | The web desktop: a strip at the top with a tab for each window, a dock at the bottom whose icons float over a digital fabric, windows, and a few sample apps, all in a head-up-display look (cyan light in the dark). React, Tailwind, shadcn/ui components and Lucide icons, the same base as the Andarilho app, bundled into one script and one stylesheet (no server, no Next.js). `npm run build` writes `shell/dist/` |
| `bridge/` | The service bridge, in Rust: a small program beside the desktop that reaches the system for it (files, terminals, the machine's figures) over connections on the loopback address, behind a token made at each start |
| `recipe/`, `config/` | The Redox cookbook recipes (the desktop's window in C, the bridge), our patches to Redox's own packages (`recipe/base/`, `bootloader/`, `gtk3/`, `kernel/`) and the image configuration; `build-image.sh` copies them into `redox/` and builds the image |
| `installer/` | `helox-install`, in Rust: puts the running system on a disk beside what is already there (a partition of its own and its boot loader in the EFI partition). Runs on Redox for real and on Linux against an image file for checking |
| `vmtest/` | For trying an image without a window: `boot.sh` starts a headless VM on a throwaway copy of the built image and signs in on its serial console, `ser.sh 'command'` runs a line there, `qmp.py shot NAME` / `click X Y` / `text '...'` / `key ret` take a screenshot and drive the mouse and keyboard (the default PS/2 keyboard and the "vmmouse" pointer; add `-device usb-kbd -device usb-tablet` to `start.sh` for USB ones), `killview.sh` kills the desktop's window again and again to see whether the system survives |
| `stage0/` | Probe page, the small server that hands files to the guest, and the measurements (`RESULTS.md`) |
| `images/` | Redox disk images from stage 0 and 1: `redox_demo.img` is the official demo image; `redox_web.img` is that image changed by hand to boot into the web desktop (WebKit's MiniBrowser, no bridge) |
| `redox/` | Checkout of the Redox build system, not kept in this repository (see below). `build-image.sh` writes our recipes and configuration into it and leaves the image at `redox/build/x86_64/my-webdesk/harddrive.img` |

## Architecture

Redox comes with a desktop of its own: Orbital, its display server and window manager, starts a sign-in
program (`orblogin`) and a panel with an app menu (`launcher`), and the apps are native programs that each
open windows on Orbital. Helox keeps Orbital for the screen, the keyboard and the pointer, and nothing
else of that desktop. One line of the system's start-up is what changes hands:

```
Redox:  nowait VT=3 orbital orblogin launcher
Helox:  nowait VT=3 orbital websession
```

From there on everything a person sees is a web page inside a single full-screen window.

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
  hApps["Apps: web pages in frames<br/>Files, Terminal, Editor, Settings, Monitor<br/>and sites, each in a view of its own"]
  hShell["Web desktop, one page (React)<br/>top strip, dock, windows, app list,<br/>locked screen; and the sign-in page"]
  hView["webdesk-view<br/>one full-screen WebKit window"]
  hBridge["webdesk-bridge<br/>files, terminals, figures of the machine"]
  hSession["websession<br/>sign-in loop, the only part that is root"]
  hOrb["Orbital<br/>screen and input only: one window,<br/>no title bar, nothing to manage"]
  hBase["Kernel, drivers, RedoxFS, relibc<br/>with our patches"]
  hApps -->|"drawn inside"| hShell
  hShell -->|"is the page of"| hView
  hShell -.->|"asks"| hBridge
  hSession -->|"starts"| hView
  hSession -->|"starts"| hBridge
  hView -->|"the one window"| hOrb
  hOrb --> hBase
  hBridge --> hBase
```

| Redox's own | In Helox |
|---|---|
| `orblogin` | `shell/dist/login.html`, checked by the bridge in its sign-in mode |
| `launcher` (panel, app menu) | the page's top strip, dock and app list |
| Orbital as window manager | windows drawn by the page (`shell/src/Window.tsx`, `windows.ts`); Orbital sees the desktop's one window, and a still picture kept behind it |
| Native apps, a process and a window each | pages in frames of the one page; sites in WebKit views laid over it |
| Each app reaching the system by itself | apps ask the desktop, the desktop asks the bridge |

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
      apps["App pages<br/>frames, another origin"]
      shell["Desktop page<br/>index.html"]
      sites["Site views<br/>web browser"]
      apps -->|"postMessage;<br/>permissions checked"| shell
      shell -->|"place, show, go"| sites
    end
    bridge["webdesk-bridge"]
    shells["Shells on<br/>pseudo-terminals"]
    shell -->|"lines of JSON on 127.0.0.1,<br/>behind a token"| bridge
    bridge --> shells
  end
  system[("Redox: files,<br/>processes, network")]

  websession -->|"starts, as that person"| view
  websession -->|"starts, as that person"| bridge
  view -.->|"one full-screen window"| orbital
  bridge -.->|"control line:<br/>logout, check, set"| websession
  bridge --> system
```

Three walls follow from this picture. An app's page is of another origin and in a frame: it can only
ask the desktop's page, which knows what each app is allowed. A site is in a view of its own, with no way
to the desktop at all. And the desktop itself is not root: what needs root goes, a line at a time, to
`websession`, which looks at each request again before doing it.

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
  participant A as Files app (frame)
  participant P as Desktop page
  participant V as webdesk-view
  participant S as Bridge (the person)
  participant W as websession (root)

  Note over A,S: Listing a folder: no root involved
  A->>P: postMessage fs.list /home/user
  P->>P: is this the Files app? may it read files?
  P->>V: the request, as a line
  V->>S: over its connection to the bridge
  S-->>V: the folder's entries
  V-->>P: handed to the page
  P-->>A: postMessage with the answer

  Note over A,W: Changing the keyboard layout from Settings: root's to do
  A->>P: postMessage settings.set keymap br
  P->>S: through webdesk-view, as above
  S->>W: "set keymap br" on the control line
  W->>W: is "br" a layout the system has?
  W-->>S: ok (file written, layout applied)
  S-->>A: the answer, back the same way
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
./build-image.sh        # needs podman; WebKit and the rest come prebuilt; ours and the three packages we patch are compiled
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
from there, the stick itself is never written, and no disk of the machine is touched unless the Install
app is used (next section). Nothing done in such a session is kept.

What the machine needs: UEFI firmware with Secure Boot off (`mokutil --sb-state` on Linux tells), about
4 GB of memory or more (2 GB for the image, 1.5 GB for a session), and a stick of 2 GB or more, **whose
contents are lost**.

1. **Build the image.** It is `redox/build/x86_64/my-webdesk/redox-live.iso`, 2 GB.

   ```bash
   ./build-image.sh live
   ```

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
   partition like `sdX1`). It takes a few minutes and ends by itself.

   ```bash
   sudo dd if=redox/build/x86_64/my-webdesk/redox-live.iso of=/dev/sdX bs=4M conv=fsync status=progress
   ```

4. **Check what was written.** This reads the stick back and compares it with the image; it prints
   `written correctly` when they are the same.

   ```bash
   sudo cmp -n "$(stat -c %s redox/build/x86_64/my-webdesk/redox-live.iso)" \
     redox/build/x86_64/my-webdesk/redox-live.iso /dev/sdX && echo "written correctly"
   ```

   To see the stick start before restarting anything, a VM can be started from it. The first line lets
   your user read the stick (until it is unplugged); the VM is given it read-only.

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

The Files and Terminal apps then work on the host's own files, as the user who started the bridge.

`bridge/e2e.mjs` checks the bridge from end to end on the host: the token, files, a terminal that speaks
first, job control, copying and removing folders, the session's requests, and with `LINES=1` the window
program's two connections, with `GREETER=1` the sign-in mode, with `ROOT=path/to/webdesk-bridge` what
goes through root (passwords, settings), the script playing root. How to start the bridge for each is at
the top of the file.

## What is on the desktop

| | |
|---|---|
| Files | Folders and files of the person signed in: new folder, rename (F2), copy, cut and paste (Ctrl+C, X, V), delete (Del; a folder goes with what is in it, after asking), a preview of text files, and a double click opens a file in the editor |
| Terminal | A shell on a pseudo-terminal, with job control; Ctrl+Shift+C and Ctrl+Shift+V copy and paste |
| Text editor | Opens and saves text files (Ctrl+O, Ctrl+S, Save as); refuses files that are not text or are over 1 MB, and asks before writing over another file or dropping changes |
| Web browser | Sites in a view of their own inside one of the desktop's windows (see below); address field that also searches, back, forward, reload |
| Settings | Keyboard layout, language (Portuguese or English), time zone, and the password of the person signed in |
| System monitor | Processor, memory and disk in use, how the first two went over the last two minutes, and the processes |
| Pictures | Opens when a picture is double-clicked in Files; a click goes between the whole picture and its real size |
| Meters | At the right of the top strip: processor, memory, disk and network, each a small drawing that opens into its figures; made of the same parts as the System monitor (`shell/src/meters.tsx`) |
| Notices | Short messages at the top right, from the desktop or from an app (`shell.notify`), gone after a few seconds |
| Screenshot | Print Screen or Ctrl+Alt+S: a picture of the whole screen, sites included, in the Pictures folder |
| Sites as apps | The button at the right of the browser's address field keeps the open site as an app: it gets a place in the dock and the app list and a window of its own; the list is `~/.config/helox/webapps.json`, and the app list lets one go |
| App list | Alt+Space or the mark at the left of the top strip: type part of a name, Enter opens it |
| Shortcuts | Alt+Tab goes round the windows, Alt+F4 closes the one in front, Ctrl+Alt+T opens a terminal, Ctrl+Alt+L locks the screen, Ctrl+Alt+S takes a screenshot |
| Locked screen | Everything stays open behind it; the password of the person signed in opens it |

What is copied in one app can be pasted in another: the engine's own clipboard, which all the pages share.

## How apps reach the system

An app is a page in a frame and cannot reach the bridge. It asks the shell by `postMessage`
(`shell/src/apps/client.ts`); the shell knows which app is asking by the window the message came
from, checks the permissions listed for that app in `shell/src/apps.ts`, and only then passes the
request to the bridge (`shell/src/broker.ts`). The token never leaves the shell: it arrives after
the `#` of the address the session opens, and is removed from the address at once.

Three requests are answered by the desktop itself: `app.open` (a file opened with another app: how Files
hands a file to the editor), `window.title` (what the window's title bar says besides the app's name) and
`shell.key` (one of the desktop's key combinations was pressed while the app had the keyboard; the code
every app's page shares, `shell/src/apps/client.ts`, hands them over).

**The web browser** is not a page in a frame. Most sites refuse to be framed, and a frame would put them in
the desktop's own process. The desktop draws the browser's window, address field and buttons
(`shell/src/Browser.tsx`), and the window program lays a WebKit view of its own over the desktop's page,
exactly where the inside of that window is (`recipe/webdesk/webdesk-view.c`, "The pages of the web
browser"). A site gets nothing of the desktop: no line to the bridge and no script of ours. Being over the
page, a site hides whatever the desktop draws at the same place, so it is shown only while its window is
the one in front and nothing of the desktop's own is open over the windows (the app list, the locked
screen, a menu or a meter's panel: `shell/src/veil.ts`); while it is hidden its window shows the site's
name. A name that cannot be looked up is asked for again, twice: about one lookup in eight fails on Redox. In an ordinary browser on the host a frame stands in, enough to work on the window.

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
kept on screen by `websession-window`, which starts it again if it exits. Orbital only owns the screen
and the input; everything visible is a web page. Logs are in `/tmp/webdesk-session.log` (root's part) and
`/tmp/webdesk-NAME/` (a session's).

The window covers the screen by being created with the screen's size, moved to the origin once shown and
then put full screen. Each step is needed with GTK's Orbital back end: a window without a size starts at
200x200 and a later resize never reaches the page; Orbital centres a new window; and a window put full
screen keeps the place it had.

## From power-on to the sign-in screen

Nothing is asked, and the only text is the boot loader's first lines, there for the moment it takes to
find the system. One picture (the backdrop's rings on its dark ground) is drawn in three places, each
taking over from the one before:

- the boot loader, which also no longer stops at its list of resolutions when the screen says its own. It
  draws the picture before it reads anything long, and from a stick, where it copies the whole system to
  memory, a thin line under the rings fills as the copy goes (`recipe/bootloader/quiet-boot.patch`);
- Redox's boot log program, `fbbootlogd`, in the place of the log, which still goes to the serial console
  (`recipe/base/fbbootlogd-splash.patch`);
- `webdesk-splash`, a window that stays at the back for as long as the system is up, so that the moments
  with no page on screen show it. The desktop's window is see-through until its page has painted.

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
  own: `webdesk-view` keeps two connections of lines to the bridge (requests up, answers and terminal output
  down) and passes them to and from the top page only, so the pages of apps cannot reach the bridge at all.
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
patches applied when the image is built. Today that is five packages, `base`, `bootloader`, `gtk3`,
`kernel` and `pkgutils`, each with a folder in `recipe/`:

| File | What it does |
|---|---|
| `base/rev`, `bootloader/rev`, `gtk3/rev`, `kernel/rev` | The revision of Redox's repository the patches are made for: the one the prebuilt package came from |
| `bootloader/boot-entry.patch` | The boot loader, when it finds a Helox installed on a disk of the machine with no boot entry for it, adds one to the firmware (see "Install Helox beside another system") |
| `pkgutils/hold-and-retry.patch` | `pkg` leaves alone the packages named in `/etc/pkg/hold`, and asks again when a name is not resolved at the first try |
| `bootloader/quiet-boot.patch` | The boot loader takes the screen's own resolution without showing its list, and paints the boot picture |
| `fbbootlogd-splash.patch` | The boot log program shows a still picture instead of the log |
| `procmgr-eintr.patch` | The process manager waits again when a signal interrupts it, instead of dying |
| `netstack-tcp-timing.patch` | The network stack's clock runs, and TCP sends small pieces at once (see above) |
| `netstack-two-adapters.patch` | The network stack takes every adapter (cable ones as `eth0`..., wireless ones as `wlan0`...) instead of the first only, with its files for `eth0` and `wlan0`, and starts with none at all, for the machine's own addresses (see above) |
| `rtl8125.patch` | A driver for the Realtek RTL8125 (2.5 Gb/s) network adapter, as a second chip inside Redox's `rtl8168d` |
| `dhcpd-interfaces.patch` | The DHCP client takes the interface and how many times to ask (`dhcpd [-v] [INTERFACE [TRIES]]`), and asks again every three seconds instead of once: at start-up the link is often not up yet |
| `wifi-crates.patch` | Names our wireless driver and its two libraries (`wifi/`) among base's crates and drivers |
| `inputd-keymap-br.patch` | A Brazilian ABNT2 layout for the input daemon, with dead keys, and the PS/2 driver passes on the key that layout has beside the right Shift |
| `gtk3/keyboard-layout.patch` | GTK takes the keyboard layout from `XKB_DEFAULT_LAYOUT` instead of always the American one |
| `kernel/futex-private-key.patch` | A thread that waits since before a fork is woken again: waits on a process's own memory are filed by address space and address, not by the frame, which a fork's copy-on-write changes |
| `kernel/futex-wake-unmapped.patch` | A wake at an address that is no longer mapped wakes nobody and is no error: the C library does that when a thread ends after whoever joined it has freed its control block, and the error made the thread abort |
| `kernel/kill-while-blocking.patch` | A thread marked to be killed by another processor while it is going to sleep is not put to sleep, so that a program with several threads finishes ending (see the known problems) |
| `kernel/oom-other-processor.patch` | Out of memory, the kernel does not take apart a process that is running on another processor: it marks it and waits for it to end itself |
| `kernel/irq-vector-reservation.patch` | An interrupt vector handed to a driver is recorded as taken (a mask was shifted twice), so each driver gets its own instead of all sharing one and being woken for each other's interrupts |
| `kernel/hpet-counter-rollover.patch` | The clock of a real machine no longer jumps. Outside a VM the kernel tells the time from the HPET, and took the time since the last tick as counter minus comparator without minding that both start again from zero: on a 32-bit HPET (AMD's, every five minutes) the clock leapt five minutes ahead for a few milliseconds and back, and whatever went to sleep in that moment, and every processor that switched tasks in it, stood still until the next leap, so the screen froze for minutes. It also went back 4 ms at almost every tick, when read between the timer firing and the tick being counted. The count at the last tick that was counted is now kept beside the time and both are taken modulo 2^32; a late or lost tick is made up for. To see it in a VM the KVM clock must be off (`-cpu host,kvmclock=off,kvmclock-stable-bit=off`), or the kernel never uses this path, and since QEMU's HPET has 64 bits the unpatched code must be made to read its two values as 32 (`& 0xFFFF_FFFF`): the screen then freezes every 43 s |
| `kernel/reset-without-8042.patch` | Restarting works on a machine without a PS/2 controller. The kernel waited, with no limit, for that controller to be ready before asking it for the reset; where there is none the wait never ended. It now gives up after a while and asks the chipset through port 0xCF9, before the triple fault that was already the last resort. To see it in a VM: `-machine q35,i8042=off` and `shutdown -r` |
| `acpid-shutdown-sleep-type.patch` | Shutting down turns a real machine off. The ACPI driver put the sleep type of `\_S5` into the lowest bits of the PM1 control register instead of bits 10 to 12, and wrote over the rest of the register. QEMU's type for power-off is 0, so there it made no difference; on a real machine the type is not 0, the write asked for nothing, and the system stood on the boot picture for ever. The type now goes where it belongs, to both control blocks when the machine has two, first alone and then with the enable bit, and the other bits are kept as the firmware left them. A VM cannot show the difference (its type is 0): only a real machine does |
| `xhcid-usb-input.patch` | The USB controller driver no longer loses an event that arrives before its reader is ready, nor trusts a wake-up that a fork can lose: USB keyboards and pointers keep working |
| `xhcid-usb-quiet-devices.patch` | The USB controller driver answered one request at a time, to its end, so the read of a device with nothing to say (a mouse standing still, a receiver's extra interface) held back every other device of the controller; drivers hid that by asking each device to repeat itself every 4 ms, which real devices often refuse. Such reads are now set aside and answered when the device speaks (`xhci/scheme/serve.rs`), and devices are asked to speak only on a change. A refused request (a stall) no longer leaves the device's control endpoint halted, which also stopped everything. And a key held on a USB keyboard repeats (`usbhidd`), which nothing did |
| `xhcid-usb-starter.patch` | The USB controller driver starts the drivers of the devices (keyboard, mouse) from a process of its own with a single thread, split off before the driver has other threads (`xhcid/src/spawner.rs`). It used to fork where it stood, and a process made by a fork keeps for ever the locks that the parent's other threads held at that instant: when one of them was inside the C library's allocator, the new process stood still before it became the device's driver, the thread that enumerates the ports waited for it, and no USB device worked until a restart. To see it at will, give the driver a thread that does nothing but allocate: no device comes up; with the patch all do |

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
says so (`Held back by /etc/pkg/hold: ...`). The file names the five patched packages and `relibc`, the C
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
- **A kept copy of the files themselves**, outside the repository (they are binaries, 800 MB): the 137
  packages as downloaded and the three archives of the cross compiler, in one tar. It is kept beside the
  repository where the image is built (`../helox-os-packages/`) and attached to a release of the
  repository on GitHub named for its day, `packages-2026-12-03` for the images of that day. With the list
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
- Names are often not resolved at the first try (`curl: Could not resolve host`), more often on a real
  network than in a VM; asking again works.
- A keyboard or pointer plugged into a USB hub does not work: Redox's hub driver ends at its start
  (`usbhubd`: "Failed to open XhciClientHandle"). Plug them into the machine itself.
- No Bluetooth: Redox has neither a stack nor a driver for it, so a Bluetooth keyboard or mouse does
  nothing on Helox.
- A wait with a time limit never runs out in Rust programs (`Condvar::wait_timeout`, `park_timeout`,
  `recv_timeout`): Rust counts the limit from the start of the system and asks the C library to do the
  same, and Redox's C library reads it as a date (`pthread_cond_timedwait` ignores the clock set on the
  condition). `thread::sleep` is not affected. Our own code avoids such waits; other programs may hang
  where they meant to give up.
- A program with several threads that starts another program can leave it hung before it begins: the
  new process is a copy made by a fork, and in the copy the C library's allocator stays locked if
  another thread was allocating at that instant (Redox's C library does not hold that lock across a
  fork). The USB controller driver no longer forks with threads around
  (`recipe/base/xhcid-usb-starter.patch`); still exposed are the bridge when it starts a shell for the
  Terminal, and WebKit when it starts its helpers, which is what the window's start-up watchdog catches.
  The sign of it: a process with its parent's name, waiting in `futex` on an address inside
  `relibc::ALLOCATOR` (`cat /scheme/sys/syscall`).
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
- In a site of the web browser: a `select`'s list opens as a window apart, with a title bar and out of
  place; there is no menu on the right button; nothing can be downloaded (what the engine cannot show is
  dropped); and a notice that falls over the site is hidden by it.
- No sound. With a sound card in the VM (`-device ich9-intel-hda -device hda-output`) Redox's sound service
  comes up and pages say they are playing, but the recorded output of the VM is silence, also when a tone
  is written straight to `/scheme/audio`; and the engine has no output plug-in for Redox's sound service.
  Without a sound card the service aborts at start, which is the `audiod` fault in the boot log.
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
- Timers measured inside an app's frame run at 30 frames per second, against 60 for the desktop
  page itself; probably WebKit's throttling of frames from another origin, not yet confirmed.
