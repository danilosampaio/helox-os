---
name: helox-upgrade
description: Check whether Redox has news that a new Helox release should take, judge what it costs (which of our patches in recipe/ need work), and carry the move out. Use when asked for updates, an upgrade, a new release from a newer Redox, or what is new at Redox.
---

# Moving Helox to a newer Redox

A Helox release is made of three things of Redox's, each pinned: the prebuilt packages
(`config/prebuilt-packages.lock`), the packages we patch (`recipe/NAME/rev`, with the patches beside it),
and the build system (`redox/`, the commit in the lock's header). Updating Helox is moving all three
together, since the patched packages must come from the same revision as Redox's own build of them, and the
prebuilt packages link with them (relibc and the kernel above all).

## 1. The plan

```bash
./upgrade.py check          # reads Redox's package server and our sources, changes nothing
./upgrade.py plan           # the same, written to releases/next.toml
```

For each patched package the target revision is the one Redox's newest build of it came from (the server's
`source_identifier`), and each of our patches gets a verdict there: `applies`, `in-redox` (the same change
is in Redox now: the patch can go), `does-not-apply` (Redox changed those lines), `not-tried` (after one of
ours on the same files that does not apply), `submodule`. `[verdict] recipe-work` lists the packages whose
patches need work before anything can be built; `ready = true` means none.

Show the user the plan in short: how many prebuilt packages are newer and the notable ones (WebKit,
Firefox's dependencies, the COSMIC apps), each patched package's move and what becomes of its patches, and
the recipe work. Do not go on to step 2 without their word: it changes the system.

## 2. The recipe work

For each package in `recipe-work`, with skill `helox-follow-redox` for reading Redox's commits:

- `does-not-apply`: read what Redox changed (`git -C SOURCE log -p OURS..NEW -- FILE`). If Redox mended
  the same defect another way (the kernel's poll and relibc's `1-`, `2-`, `3-` were, by 2026-12-14), drop
  our patch and its line in `docs/redox/README.md`, and keep its test, which now guards Redox's fix.
  Otherwise make the patch again on the new revision (skill `helox-patch-redox`).
- `not-tried`: try it again once the one before it on the same files is made again.
- A package Redox rewrote (redoxfs went async in December 2026) is a project of its own: say so, and
  leave that package on its revision if its prebuilt dependants allow it.

## 3. The move

1. Keep a copy of the present prebuilt packages first (the `tar` line in `docs/redox/README.md`, "The rest
   of Redox").
2. Write each `new-rev` from the plan into `recipe/NAME/rev`; move `redox/` to the build system's `newest`
   commit (`git -C redox fetch origin && git -C redox checkout COMMIT`, after `git -C redox stash` of
   what build-image.sh wrote into it).
3. `./build-image.sh live` without `PINNED`: it takes Redox's newest prebuilt packages and writes the new
   lock. If Firefox's dependencies (GTK, GLib, NSPR) changed, Firefox is built again (an hour, three jobs
   at most) and `./release-inputs.py firefox` keeps it.
4. `./patches.py check`, then `./test.sh --vm IMAGE` (skill `helox-build-test`), then the real PC.
5. Keep a copy of the new prebuilt packages and put them on GitHub: `./release-inputs.py packages`.
6. Commit `recipe/`, the lock and the docs, with the plan in the message; then a tag `v...` makes the
   release (`.github/workflows/release.yml`).
