# Helox OS: Architecture

How Helox is put together: what takes the place of what in Redox, who runs as whom, the way from power-on to the desktop, and how the session and the apps reach the system.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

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
| Wayland programs | `webdesk-wayland`, in Rust: runs one Wayland program, with a window of Orbital for each of its windows |
| Sound | Redox's mixer `audiod` and its Intel HDA driver; a `libpulse.so.0` of our own, in C, for Firefox |
| Installer | `helox-install`, in Rust |
| Build and tests | Redox's cookbook in podman, driven by `build-image.sh`; QEMU with KVM, driven from scripts in `vmtest/` |

Inside the code the desktop is still called by its working name, "webdesk" (`webdesk-bridge`,
`websession`, `/usr/share/webdesk`).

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
   `install list`, `install look DISK NUMBER` (how small another system's partition can be made) and
   `install start DISK free FIRST SECTORS` (or `partition NUMBER`, or, to make room first, `resize NUMBER
   SECTORS` or `delete NUMBER`), for which it runs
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
  with no page on screen show the backdrop's picture, whose moon is the clear one. The desktop's window is see-through until its page has painted. The picture comes in gradually: the
  boot screen before it is the dark ground with the moon in the moon's own place, so the moon is whole from
  the first moment and the rest grows out of the dark around it in a second; the sign-in page's own things
  (the strip, the clock, the field) then come in one after another over it.

In the VM the sign-in screen is there about five and a half seconds after power-on.
