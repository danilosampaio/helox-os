---
name: helox-firefox-build
description: Rebuild Helox's own Firefox (recipe firefox-helox) safely on this machine. Use when the Firefox recipe, its mozconfig or a library Firefox is built against changes, when Firefox must gain or lose a build option, or when a Firefox build ran out of memory or stalled.
---

# Building Firefox for Helox

Helox builds Firefox itself (`recipe/firefox-helox/recipe.toml` and `mozconfig`): Redox's recipe for its
Firefox 150 port, Wayland only, plus `--enable-audio-backends=pulseaudio` and a stand-in `libpulse.pc`, so
that Firefox's sound goes to our `libpulse.so.0` (`recipe/webdesk/libpulse-helox.c`), and `--enable-jit`
with `jit-registers.patch` (the JavaScript compilers: "Its JavaScript compilers" in `docs/firefox`). The image
configuration has `firefox-helox = "source"`; Redox's `firefox` package is held back.

## Rules

- **Never more than three jobs.** Ten jobs took all 26 GB of this machine and left it swapping for five
  hours. The recipe caps `COOKBOOK_MAKE_JOBS` at 3 by itself: do not raise it.
- Watch `MemAvailable` in `/proc/meminfo` while it runs, and stop the build rather than let the machine
  swap. No VM and no second build beside it.
- A build from nothing takes hours; one after a small change is incremental (about ten minutes with the
  rest of the image). `build-image.sh` copies the recipe's files into `redox/recipes/wip/web/firefox-helox/`
  only when they differ, so that an unchanged recipe does not start the build over, and applies its
  patches (`*.patch`, listed in `recipe.toml`) to a pinned source that lacks them.

## Steps

1. Change `recipe/firefox-helox/recipe.toml`, `mozconfig` or a patch beside them (a new patch goes in
   `recipe.toml`'s list too; the build's key in `build-image.sh` and `release-inputs.py` covers them all). When Redox's own recipe moved, start from
   theirs (`redox/recipes/wip/web/firefox/recipe.toml` after an unpinned fetch) and put our lines back.
2. `PINNED=1 ./build-image.sh live`, in the background, with the log in a file.
3. An unpinned build may bring newer prebuilt libraries with it (glib, mesa, harfbuzz, fontconfig):
   `git diff config/prebuilt-packages.lock` says which. Try the whole desktop, not only Firefox.
4. In the VM (skill `helox-build-test`): Firefox opens from the dock, a YouTube video plays, and with the
   `EXTRA` sound device the recorded file has sound. `HELOX_PULSE_LOG=1` (or a file's path) in Firefox's
   environment makes our `libpulse` say what Firefox asks of it.
5. YouTube's verdict before and after: skill `helox-youtube-verdict`.

## What is known

- The packaged Firefox of Redox has no sound back end at all: a `libpulse` alone does nothing for it.
- Firefox's sound code loads `libpulse.so.0` at run time and looks up 78 functions; `media.cubeb.sandbox`
  is off in `recipe/webdesk/firefox-helox.js`.
- Redox's mixer takes 44100 Hz stereo, 16 bits; Firefox gives 48000 Hz floats and the library converts.
- `enumerateDevices()` does not return in this Firefox.
- With the compilers on, compiled code uses the main thread's stack, of which Redox gives 1 MB: keep
  `javascript.options.main_thread_stack_quota_cap` below that, or endless recursion in a page ends the
  process. WebAssembly stays off until Redox's kernel refuses reads of memory mapped without access.
