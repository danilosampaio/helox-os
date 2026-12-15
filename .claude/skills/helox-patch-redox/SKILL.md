---
name: helox-patch-redox
description: Change one of Redox's own packages for Helox (kernel, relibc, base drivers, redoxfs, Orbital, GTK's Orbital back end, boot loader, pkgutils) and keep the change as a patch file under recipe/. Use when a fix or feature has to go into Redox's code rather than ours, when a patch under recipe/ must be edited, or when a build fails applying a patch.
---

# A change to Redox's own code

Redox does not take contributions written by a language model (its book, "How To Contribute"), so every
change of ours to its code stays in this repository as a patch: `recipe/<package>/<name>.patch`. Nothing is
committed inside `redox/`, which is not part of this repository.

## Where things are

- `recipe/<package>/rev`: the commit of the package's source that its prebuilt package came from. The
  package is built from that commit with every patch of the folder on top, in the order of their names.
- The fetched source: `redox/recipes/**/<package>/source/` (find it with
  `find redox/recipes -type d -name <package>`). It already has all our patches applied.
- `build-image.sh` copies the patches beside Redox's recipe and names them in it. When `rev` or any patch
  of a package changes, it throws away that package's `source/` and `target/`, fetches the source again
  and applies the patches with `git apply`: an edit made only in `source/` is lost at the next build that
  follows a change of patch. The patch file is what lasts.

## Steps

1. `./patches.py status PACKAGE` first: it says whether the source has edits that no patch keeps (left
   from earlier work: keep them as a patch or throw them away before starting, so that the new patch
   holds only the new change). `./patches.py files PACKAGE` says which patches already touch a file.
2. Read the code in `source/` and find the cause before changing anything. Reproduce the defect with a
   small program when it can be done (see `vmtest/*.c`; build with
   `redox/prefix/x86_64-unknown-redox/sysroot/bin/x86_64-unknown-redox-gcc -O1 -o t t.c`).
3. Edit the files in `source/`.
4. `./patches.py save PACKAGE NAME` writes the edits beyond the patches as `recipe/PACKAGE/NAME.patch`
   and checks that the revision plus the patches now make the source as it is. Name it so that it
   sorts after the patches it depends on (relibc's are numbered: `9d-...` follows `9c-...`); it refuses a
   name that sorts before others. A comment in the code says why, in plain words; the patch has no header.
5. To change an existing patch: edit `source/`, then make the change a patch of its own with `save`, or,
   when the patch is the only one touching its files (`files` says so), write it again whole with
   `git -C source diff -- FILES > recipe/PACKAGE/NAME.patch`. `./patches.py check PACKAGE` after either.
6. Build and test in the VM (skill `helox-build-test`). Rust in relibc is built with warnings as errors:
   an unused `mut` stops the build.
7. Add a row for the patch to the table of its package in `docs/redox/README.md`: what was wrong, what
   the patch does, how it was seen, the numbers before and after (`status` names patches without a row).
   A test program worth keeping goes to `vmtest/` with a comment at its top that says what it shows.

`./test.sh` runs `./patches.py check` and `status`: a patch that no longer applies, or an edit that no
patch keeps, fails it.

## Things that have bitten

- A patch that fails to apply stops the build at the fetch of that package: read the first rejected hunk,
  it is usually an earlier patch of ours that changed the same lines.
- `recipe/base/` holds many drivers in one package: one `rev`, one source tree.
- GTK's back end for Orbital is in `gdk/orbital/` of the `gtk3` package, not in Orbital.
- On Redox a signal only ends a blocked system call (EINTR); its handler runs when the C library enters
  it afterwards. A bare `syscall::read` or `syscall::write` in relibc that can block skips that.
