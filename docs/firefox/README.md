# Helox OS: Firefox

What it took to make Firefox run on Redox, and run well: a window, sound, YouTube.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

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
- **The C library.** Patches to Redox's (`recipe/relibc/`, the table below). The first, for a `dlopen` inside
  another, is in Redox itself now, and so is part of the second and the third; without those four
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
  (missing then), a sound output, WebRTC, the list of media devices, software drawing, few fonts,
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
- **Its JavaScript compilers.** Redox builds Firefox with JavaScript interpreted only (`--disable-jit`).
  Helox turns its compilers on (`recipe/firefox-helox/mozconfig`), with three things for Redox.
  `recipe/firefox-helox/jit-registers.patch` tells the engine where Redox keeps the registers of a thread
  stopped by a fault (compiled code faults on purpose, and the engine's handler reads them). The stack:
  on a system it does not know, Firefox takes the whole stack of the main thread as its own to use, and
  counts on 1 MB, which is all Redox gives one; compiled code runs on the stack, so a page that recursed
  without end took the process down where it now gets "too much recursion"
  (`javascript.options.main_thread_stack_quota_cap`, 768 KB, in `recipe/webdesk/firefox-helox.js`). And
  WebAssembly stays off (`javascript.options.wasm`): it counts on reads of memory mapped without access
  being refused, which Redox's kernel does not do yet. A page of seven small benchmarks in a VM (whole
  numbers, fractions, objects, lists, text, JSON, a sieve): 5277 ms interpreted, 513 ms compiled, ten
  times less; JSON and text, mostly the engine's C++, about the same. Recursion now goes some 5850 calls
  deep before the error (interpreted, about 50000, its calls taking no stack). The key of a Firefox build
  (`build-image.sh`, `release-inputs.py`) covers the patches too, so a release never takes a Firefox built
  without them.
- **Its drawing.** Firefox draws pages with the processor on a PC (WebRender's software renderer; Helox has
  no driver for a PC's card yet). In a virtual machine whose card draws (QEMU's `virtio-vga-gl`, see
  `docs/build`), it draws with the card: `webdesk-wayland` finds the card, tells Mesa where it is
  (`HELOX_RENDER_CARD`) and takes Firefox's pictures as buffers of the card (`zwp_linux_dmabuf_v1`,
  `wayland/src/card.rs`, `recipe/mesa/wayland-card.patch`). When Firefox's picture is all its window shows,
  Orbital is given the picture itself and the card puts it on the screen (`wayland/src/draw.rs`,
  `recipe/orbital/9h-card-pictures.patch`, `recipe/base/zzzzzz-card-pictures-on-screen.patch`); otherwise,
  with a menu open for instance, the picture or the part of it that changed is fetched back into memory and
  copied into the Orbital window. Firefox chooses by itself, from what Mesa says (no
  `gfx.webrender.software` any more). Frames a second in a VM with 24 processors at 1920x1080, with the
  processor, with the card and the pictures fetched back, and with the card putting them on the screen:

  | Page | Processor | Card, fetched back | Card, on the screen |
  |---|---|---|---|
  | WebGL, 300,000 triangles | 0.8 | 4.1 | 4.0 |
  | A 2D canvas redrawn whole each frame | 58 | 41 | 47.5 |
  | A page with one small thing moving | 60 | 47 | 52.7 |
  | A thing moving for ever (20 s) | | 50 to 52 | 56 to 58 |

  In the last, the whole VM spent the same processor time for each frame either way (Orbital 4.1 s against
  1.8, `webdesk-wayland` 2.7 against 1.1, the card's driver 3.1 against 3.9, Firefox the rest for the
  frames it drew). `WEBDESK_WAYLAND_LOG=1` makes `webdesk-wayland` say each fetch, and why a frame was not
  given to Orbital.
- **Its first start.** It took 18 s to its window and 25 s to a page from an NVMe disk in a VM, and not for
  the new profile it makes: each of its processes read 350 MB again from a disk read at 55 MB/s. See the
  patches for the disk and the file system in `docs/redox/README.md` and `recipe/webdesk/helox-warm.c`;
  4.4 s and 5.7 s after them. Then, about a minute after that first start, half a minute in which a video
  stuttered: Firefox takes in some 1900 certificates (the "intermediates" that careless sites forget to
  send), writing each to its database as a file of its own, reading it back and deleting it, some hundred
  forced writes a second. `recipe/webdesk/firefox-helox.cfg`, which Firefox runs as its packager's script
  (AutoConfig), keeps the bundle in memory for that time; the certificates are taken in as before. With a
  local video in a VM: 831 frames dropped before, 36 after.
- **Two things its package leaves out**, which the desktop's package adds: `/usr/lib/firefox/dummy`, the
  name under which the port starts its own helper processes (a link to `firefox`), and Helox's settings
  (`recipe/webdesk/firefox-helox.js`, installed where Firefox reads its packager's): few processes, no
  title bar of its own, no updates or reports by itself.
- **A limit on open files** (`recipe/base/procmgr-open-files-limit.patch`): Redox said "no limit", and a
  helper of Firefox's that closes every descriptor up to the limit never got to its work.

The session starts it (`start browser` in `recipe/webdesk/websession`) as
`webdesk-wayland /usr/bin/firefox`. Each main window of Firefox has a window of Orbital to itself, with its dialogs
in it. A second press on the dock's icon brings its window up instead of starting it again. `firefox` and `nspr` are held back from `pkg`'s updates, with the C library they were
tried with.

**Sites as apps.** Firefox 150 can install a site as an app on Linux and keeps that off; Helox turns it on
(`browser.taskbarTabs.enabled`, in `recipe/webdesk/firefox-helox.js`). The button at the right of the address
installs the site. Firefox writes an entry for it in `~/.local/share/applications`, with the site's own icon; the
bridge reads those (`web_apps_in` in `bridge/src/system.rs`) and the dock and the app list show them. The same
button in the app's window takes the app away and gives the site back to the browser.

An app is started as `webdesk-wayland --web-app ID /usr/bin/firefox`. With Firefox running, a second one could not
use the same profile, and the two do not find each other (they do through D-Bus elsewhere). So there is one
`webdesk-wayland` for a person at a time, which holds a lock. Another one that finds it taken leaves its request in a
file and ends, and the first passes it to its Firefox over a socket that `firefox-helox.cfg` connects to
(`wayland/src/asks.rs`). The lock is one of `fcntl`: Redox's `flock` says yes to everyone.

What is not right yet: the menus and words of Firefox are in English whatever the desktop's language
(the package has no other); the pointer keeps Orbital's arrow over links and text (Orbital has one
pointer for every window); there is no sound; once a page is open Firefox says, in a bar under its address field, that its
bookmarks and history will not work because one of its files is in use (why is not found yet; the
pages themselves work); and with Firefox open a session uses about 3 GB of memory, so 4 GB is the least a machine
should have.
None of this has been tried on a real machine yet.
