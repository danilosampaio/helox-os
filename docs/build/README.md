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
| `wayland/` | `webdesk-wayland`, in Rust: runs one Wayland program, with a window of Orbital for each of its windows: Orbital does not speak Wayland. Firefox runs in it (see "Firefox") |
| `recipe/`, `config/` | The Redox cookbook recipes (the desktop's window in C, the bridge, the Wayland window), our patches to Redox's own packages (`recipe/base/`, `bootloader/`, `gtk3/`, `kernel/`, `mesa/`, `orbital/`, `pkgutils/`, `redoxfs/`, `relibc/`) and the image configuration; `build-image.sh` copies them into `redox/` and builds the image |
| `installer/` | `helox-install`, in Rust: puts the running system on a disk beside what is already there (a partition of its own and its boot loader in the EFI partition). Runs on Redox for real and on Linux against an image file for checking |
| `vmtest/` | For trying an image without a window: `boot.sh` starts a headless VM on a throwaway copy of the built image and signs in on its serial console, `ser.sh 'command'` runs a line there, `qmp.py shot NAME` / `click X Y` / `text '...'` / `key ret` take a screenshot and drive the mouse and keyboard (the default PS/2 keyboard and the "vmmouse" pointer; add `-device usb-kbd -device usb-tablet` to `start.sh` for USB ones), `killview.sh` kills the desktop's window again and again to see whether the system survives |
| `images/` | Built images kept by hand under a dated name (`helox-live-DATE-HHMM.iso`), several gigabytes each; not kept in this repository |
| `redox/` | Checkout of the Redox build system, not kept in this repository (see "What is not in the repository"). `build-image.sh` writes our recipes and configuration into it and leaves the image at `redox/build/x86_64/my-webdesk/harddrive.img` |
| `test.sh` | Runs every test that needs no virtual machine, one line a part, and with `--vm IMAGE` the suite in a virtual machine as well (see "Tests") |
| `make-stick.sh` | Writes the live image to a USB stick: finds the stick, asks before it writes, reads it back to compare (see "Put Helox on a USB stick" in `docs/real-hardware/`) |
| `release-inputs.py`, `.github/workflows/release.yml` | Releases on GitHub: the workflow that builds and publishes the live image, and the script that keeps on GitHub the two things it cannot make (see "Releases") |
| `upgrade.py` | What moving Helox to Redox's newest would take: newer prebuilt packages, the revision each patched package would move to and what becomes of each of our patches there, written as the plan of the next release (`releases/next.toml`; see "Releases") |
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
./build-image.sh        # needs podman and tzdata; WebKit and the rest come prebuilt; ours and the packages we patch are compiled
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

## Tests

`./test.sh` runs, on the build machine, every test that needs no virtual machine, and says a line for
each part: the desktop (`shell/test/`, Node's own test runner on files esbuild bundles; `npm test`), the
bridge, the installer (`installer/tests/install.rs` makes a disk in a file, with an EFI partition, another
system's partition and free space, installs Helox there and checks that not a byte outside the new
partition and the new loader changed, then reads the installed system's record back without writing to
the disk; `installer/tests/room.rs` makes another system's btrfs partition smaller and large again and
takes partitions out, with the power gone at every write, and needs `btrfs-progs`; `installer/tests/ext.rs` does the same for ext4, with the
tools of `recipe/helox-e2fsprogs`, which it builds for this machine the first time), the Wayland host's arithmetic (`wayland/hosttest/`: the host itself needs Orbital's window
library, which on Linux wants SDL), the wireless crates and driver (`wifi/`), and RedoxFS's own tests with
our patches (when `redox/` is there).

`./test.sh --vm IMAGE` adds `vmtest/suite.py`: a VM shaped like the PC started from a live image, the
programs in `vmtest/*.c` built with Redox's compiler and fetched into it over the network, and a check for
each change to Redox that a program can show (locks and fsync, the TCP port leak, futexes after fork,
thread joins, timed waits), files written and read back, and signing in, judged by the users the desktop
runs as and the icons of its dock. `vmtest/suite.py IMAGE --disk harddrive.img` also cuts an installed
system's power three times while it writes files, and opens its disk on the host after each cut with
RedoxFS's own tool to check every file: only the one being written at the instant of the cut may be cut
short. It takes about ten minutes.

`vmtest/draw.c` draws with the graphics card or, for comparison, with the processor, and checks the picture. The
VM needs a card that draws, and the machine outside QEMU's OpenGL parts (`RIG` as in `vmtest/live/start.sh`):

```
GPU="-device virtio-vga-gl,xres=1920,yres=1080,edid=on" \
DISPLAY_KIND="-display egl-headless,rendernode=/dev/dri/renderD128" vmtest/live/start.sh IMAGE
S=redox/recipes/libs/mesa/target/x86_64-unknown-redox/stage/usr
redox/prefix/x86_64-unknown-redox/sysroot/bin/x86_64-unknown-redox-gcc -O1 -I$S/include -L$S/lib \
    -Wl,--unresolved-symbols=ignore-in-shared-libs -o draw vmtest/draw.c -lEGL -lGLESv2 -lgbm
draw /scheme/display.virtio-gpu/9 60 1920 64    # in the VM: the card; "-" in the file's place: the processor
```

## Releases

A tag `v...` pushed to GitHub, or "Run workflow" on the Release workflow in the Actions tab, builds the live
image on GitHub's machine (`.github/workflows/release.yml`), runs `./test.sh` on it, and publishes it twice:
as a pre-release named for the tag (or for the day and hour, when started by hand), with the list of
commits since the one before; once promoted, the image also goes to the release `live`, whose address never
changes and which `make-stick.sh` downloads from. The image is `redox-live.iso` packed with zstd (`helox-live.iso.zst`,
about 450 MB against 3.9 GB unpacked), with its SHA-256 beside it.

Two things the build needs are not made there: Firefox, an hour and 29 GB of compiling, more than that
machine has, and Redox's prebuilt packages, of which Redox's server keeps only the newest (see "The rest of
Redox, which comes ready-made" in `docs/redox/`). Both live in releases of their own, marked pre-releases so
that none is taken for the newest image, and `release-inputs.py` looks after them:

```bash
./release-inputs.py status      # does GitHub have the Firefox and the packages this tree needs?
./release-inputs.py firefox     # after recipe/firefox-helox changed and ./build-image.sh built it here
./release-inputs.py packages    # after moving to newer packages and keeping a copy of them
```

Firefox's release is named for the start of the SHA-256 of `recipe/firefox-helox/recipe.toml` and
`mozconfig` (`firefox-helox-KEY`), and holds what its build put in its package; given to
`build-image.sh` as `FIREFOX_STAGE=firefox-helox-KEY.tar.zst`, it goes into the image as it is, and a
build whose recipe has another key stops. The packages' release is found by its list: the one whose
`.lock` is `config/prebuilt-packages.lock`. The workflow fetches both with `./release-inputs.py fetch`,
builds pinned, and stops if the list the build writes differs from the committed one.

Each release also carries every package of its image, signed with Helox's key (the secret
`HELOX_PKG_KEY`, given to `build-image.sh`; without it a build signs with a key of its own), with their list
`repo.toml`, the public key and `helox-release.toml` (the release's name, and the packages of its image, which
the build lists in `packages.txt`): what installed systems update from (see "Updating an
installed Helox" in `docs/real-hardware/`). The release is a draft until all of them are there, and then a
pre-release: the testing channel. The workflow Promote (`.github/workflows/promote.yml`, run from the
Actions tab with the tag) makes it the latest, for the stable channel, and the image of `live`. The site (`site/next.config.mjs`) sends `/pkg/...` to the latest release's files, which
are all in one place, since pkg asks for them under a folder.

Once the release is out, as a pre-release, the workflow starts another one, `.github/workflows/suite.yml`, which
runs the suite of the virtual machine on the image as it was published (`release-inputs.py tests` gets it the
compiler for its programs). It holds nothing back: its result stands among the checks of the release's commit ("Tests
in a VM"), to be looked at before promoting. It can be started by hand for any release. The power cuts are left out,
which need the image of an installed disk: `./test.sh --vm IMAGE --disk harddrive.img` on the build machine.

### A release from a newer Redox

Updating Helox is not only taking Redox's newer packages: the packages Helox patches move with them, and a
patch may no longer fit. `./upgrade.py check` reads Redox's package server and says what a release made
from Redox's newest would change: which prebuilt packages have a newer build, and for each package we
patch, the revision Redox's own newest build of it came from and, for each of our patches, whether it
applies there, is in Redox already, or needs remaking. `./upgrade.py plan` writes the same as
`releases/next.toml`, with a verdict: the packages whose patches need work before a build. The move itself
(new revisions, patches made again, a build that takes the newest packages, the tests, a new copy of the
packages on GitHub, a tag) is in the skill `helox-upgrade`.
