---
name: helox-follow-redox
description: See what Redox has changed upstream in the packages Helox patches, and whether our patches still fit, are already in Redox, or have to be made again. Use when asked to follow, update to or compare with a newer Redox, when a package of Redox's is to be moved to a newer revision, or before deciding whether a fix of ours is still needed.
---

# Following Redox

Helox changes nine of Redox's packages (base, bootloader, GTK's Orbital back end in gtk3, kernel, Mesa, Orbital,
pkgutils, redoxfs, relibc) with patches in `recipe/<package>/`, each on the revision of its prebuilt package
(`recipe/<package>/rev`). Redox goes on in the meantime. See skill `helox-patch-redox` for the patches
themselves.

## Look, without changing anything

```bash
./patches.py upstream PACKAGE          # its branch at Redox, as the recipe names it
./patches.py upstream PACKAGE REV      # or a given commit
```

It fetches into the source's own git (nothing of ours, nothing of the build changes) and says, for each
patch: `applies`, `already in Redox's` (the same change is there: the patch can go when we move),
`does not apply` (Redox changed those lines), or `not tried` (an earlier patch of ours on the same files
did not apply, so its files are not as it expects). It also lists the files we change that Redox changed since
our revision, and the commits since. Read those commits (`git -C SOURCE log -p REV_OURS..FETCH_HEAD -- FILE`)
before concluding anything: Redox may have fixed the same defect another way (by 2026-12-14 the kernel's
"Fix poll not clearing up upon error" covered our `event-poll-leftovers.patch`, and relibc had fixed the
defects of our `1-`, `2-` and `3-` patches), or rewritten the code a patch relies on (redoxfs went async).
What was found last time is in `docs/redox/README.md`, under "Changes we keep to Redox's own code".

Report to the user per package: how far Redox is ahead, which of our fixes Redox now has, which patches
need making again, and what Redox's new commits bring that Helox would want.

## Moving a package to a newer revision

Only when the user asks for it: it is a change to the system, and needs the whole test.

1. The prebuilt packages under `redox/` must come from the same time as the new revision, or the package
   built from source and the prebuilt ones it links with disagree (relibc and the kernel above all). A
   build without `PINNED=1` takes Redox's newest prebuilt packages; keep a copy of the present ones first
   (see "kept copy" in `docs/redox/README.md`).
2. Write the new revision in `recipe/PACKAGE/rev`. Drop the patches Redox has already; make again the ones
   that do not apply: the build fetches the new source and applies the rest; fix each that fails in
   `source/` and write it again (skill `helox-patch-redox`).
3. `./patches.py check`, then the whole test (skill `helox-build-test`, `./test.sh --vm IMAGE`), then the
   real PC: hardware that a VM does not have (the network chips, the sound, the NVMe disk) is where a
   newer Redox most often differs.
4. Update the package's table in `docs/redox/README.md`: patches dropped (and why), changed, the new
   revision.
