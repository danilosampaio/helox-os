# Helox OS: Redox pitfalls, and where the Redox book answers

What Redox does differently from what a program written for Linux expects, as met while building Helox,
each with the test that shows it when there is one; then where to look in Redox's own book.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). The patches named here are described one by one in [docs/redox](../redox/README.md).

## Pitfalls

### Signals and waits

- **A signal only ends a blocked call; the handler runs afterwards, in the C library.** The kernel returns
  EINTR and the library then enters the handler by itself. A place in relibc that makes a bare
  `syscall::read` or `syscall::write` skips that: the handler never runs, the signal stays waiting, and
  every blocking call after it ends at once with EINTR. `poll`, `select` and `epoll_wait` were such places
  (`relibc/9d-wait-runs-signal-handler.patch`). Test: `vmtest/winch.c`.
- **A daemon can die of an interrupted read.** Redox's process manager did
  (`base/procmgr-eintr.patch`); a driver that unwraps the result of a read is one signal away from a panic.
- **A wait with a time limit by the wall clock lasted up to two seconds too long**
  (`relibc/9c-time-difference-borrow.patch`). Test: `vmtest/timedwait.c`.
- **A thread waiting on a futex while the process forks; a thread's end that wakes nobody.** Tests:
  `vmtest/futex-after-fork.c`, `vmtest/thread-join-storm.c`. With more than one processor these were what
  made programs hang when they ended.
- **`std::call_once` inside `std::call_once` could stop a C++ program for ever**
  (`relibc/9f-call-once-lock.patch`): libstdc++ on Redox holds a lock of the whole program around
  `pthread_once`. Test: `vmtest/callonce.cpp`. How it was found, for the next one like it: a loop that starts
  the program over and over, and for each stop the list of what every thread waits in
  (`/scheme/sys/syscall`). Seven stops with the same two threads on the same address are not a lost wake-up.
  The value a thread waits on at a mutex is its holder's number (its thread descriptor plus one), and
  `LD_DEBUG=load` tells which library an address is in.
- **`flock` gives the lock to everyone**: it does nothing in relibc, and says it did. `fcntl` with `F_SETLK` works,
  and the lock goes with the process (test: `vmtest/fslocks.c`).
- **An interrupted wait is an error** (`EINTR`): a loop over events that takes any error for its end dies of a signal
  that means nothing to it (`base/zzzz-interrupted-wait.patch`).
- **`poll` on sockets with a time-out** can still hang a program (Python did): see "Known problems".

### Network

- **A TCP port could stay taken for good** after a program wrote to a connection whose other end had
  died and then closed everything: the stack lost count of who held the port
  (`base/netstack-wrong-port-count.patch`). Test: `vmtest/portleak.c`.
- **A port the system chose was never given back**, and took a low number with it: the 69th name looked up
  took port 68, and DHCP could not start again (`base/zz-wrong-port-number.patch`). `Address already in use`
  for a port nobody has points here. Test: `vmtest/udp-ports.c`.
- **The first connections after a restart got no answer**: ports and TCP's sequence numbers began at the same
  values at every start, and the other side still knew the old connections
  (`base/zzz-not-the-same-at-every-start.patch`). Seen in a VM restarted from inside, never in a fresh one.
- **`pkg` ends with status 0 whatever happens**: look at `/etc/pkg/packages.toml` afterwards to know.

### Terminals

- **A new pseudo-terminal has no foreground group**, and the daemon sent Ctrl+C to the session leader's
  group, not to the command's; it stored a new window size and told nobody
  (`base/ptyd-foreground-signal.patch`).
- `sudo`, `su` and `passwd` look for the terminal in the variable `TTY`.
- There is no `stty`; `tput cols` works.

### Files

- **What a database needs from files**: a lock that dies with its holder, a mapping that sees what was
  written. Firefox's databases broke on both. Test: `vmtest/fslocks.c`; the fixes are in redoxfs, the
  kernel and relibc.
- **No time zone files**: a zone's name means nothing to the C library unless it is of the form
  `<-03>3`; and a zone called "UTC" is by itself enough for YouTube to distrust a browser.

### Windows and drawing

- **Orbital takes a rectangle as it is told**: one that reaches a pixel past the window's edge is copied
  askew, not clamped. GTK's back end for Orbital also called the whole window changed at every frame
  (`gtk3/repaint-what-changed.patch`).
- **Orbital, told "not full screen", gives the window a title bar**, whatever it had before
  (`gtk3/unfullscreen-leaves-no-bar.patch`).
- **Orbital does not speak Wayland**: a Wayland-only program needs a host (`webdesk-wayland`).
- **WebKit runs without accelerated compositing**: no `backdrop-filter`, no WebGL, and when more than ten
  small pieces of a page change in one frame it repaints one rectangle around them all.
- Orbital's own aids: Super+F10 draws a border around what it redraws, Super+F12 shows a frame counter.

### Sound

- The mixer (`/scheme/audio`) takes 44100 Hz, stereo, 16 bits, and nothing else. It refuses a
  non-blocking write once it holds 2048 frames for that handle, and blocks a blocking one.
- Redox's Intel HDA driver took the first output pin the codec names, connected or not
  (`base/ihdad-output-pin.patch`); a machine's HDMI controller is a second device of the same kind.

### Tools and packages

- `tar` has no `z`: `tar xf` reads a compressed archive by itself. `sed -i` does not work. `ps` prints a
  line for each thread.
- **The package server keeps one build of each package, the latest.** An image built another day gets
  other versions: hence the list `config/prebuilt-packages.lock`, the kept copy and `PINNED=1`.
- **A package from the server may want a newer C library** than the one the image holds; it then fails to
  start.
- An account whose password was never set is entered with any password, and `sudo` asks for it all the
  same (Enter).

### Hardware

- A keyboard or pointer behind a USB hub does not work; there is no Bluetooth.
- Network adapters without a driver leave the machine without a network: Helox added RTL8125 and a first
  wireless driver.
- The boot loader is built without a floating-point unit: drawing done with fractions in it is slow enough
  to turn a boot of seconds into minutes.

## Where the Redox book answers

The book is at <https://doc.redox-os.org/book/>; its source, which can be read when the site refuses, is
<https://gitlab.redox-os.org/redox-os/book> (`src/NAME.md` for a page `NAME.html`). Read on 2026-12-09, at
the book's commit `4741931`.

| Question | Page of the book |
|---|---|
| What a scheme is, how a program reaches one, how a daemon serves one | Chapter 3, "Schemes and Resources": `schemes-resources`, `scheme-operation`, `event-scheme`, `example` |
| The make targets for one recipe: `make r.NAME` (build), `make p.NAME` (push into an image), `make rp.NAME`, `make c.NAME` (clean), `make u.NAME` (throw the source away), `make f.NAME` (fetch) | Chapter 9, `build-system-reference`, "GNU Make Commands", "Recipe" |
| Keeping local changes to a recipe's source from being fetched over: `make lc.NAME`, or `NAME = "local"` in the image's configuration | Chapter 9, `configuration-settings`, "Local Recipe Changes" |
| Prebuilt packages or built from source: `REPO_BINARY`, and `"source"`, `"binary"`, `"ignore"` for one package | Chapter 9, `configuration-settings`, "Binary Recipe Mode" |
| `.config`, `mk/config.mk`, the image's configuration files and the size of the file system | Chapter 9, `configuration-settings` |
| Building inside podman, and what the container needs | Chapter 9, `podman-build`, `advanced-podman-build` |
| A build that fails: stale toolchain, breaking changes, one recipe | Chapter 9, `troubleshooting`, "Solving Compilation Problems" |
| Finding where a program hangs or dies: `LD_DEBUG=all`, `cat /scheme/sys/block`, `/scheme/sys/iostat`, `/scheme/sys/stat`, `dmesg`, Super+F1 and Super+F2, writing to `/scheme/debug`, GDB with `gdbserver` | Chapter 9, `troubleshooting`, "Debug Methods" |
| Tracing calls like `strace`: relibc without its `no_trace` feature; the kernel's `syscall_debug` | Chapter 10, `syscall-debug` |
| The loop of editing a recipe's source, building it and trying it; putting files into an image | Chapter 10, `coding-and-building`; `developer-faq`, "Build System Questions" |
| Writing a recipe, the templates, what a port usually needs | Chapter 10, `porting-applications`, `porting-case-study`, `including-programs` |
| The short list of commands for every day | Chapter 10, `quick-workflow` |
| Starting Redox on a real machine, installing it, what hardware is known to work | "Getting Started": `real-hardware`, `installing`; `hardware-support`, `hw-reports` |
| Whether Redox takes a contribution written by a language model: it does not | `contributing` |

How Helox differs from the book's way of working: the book edits a recipe's source in place and marks the
recipe `local`; Helox keeps each change as a patch under `recipe/` and lets `build-image.sh` fetch the
source at a fixed commit and apply the patches, so that an image can be built again from the repository
alone (see the skill `helox-patch-redox` in `.claude/skills/`).
