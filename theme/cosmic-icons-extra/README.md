# Icons the COSMIC theme of Redox lacks

The COSMIC apps (file manager, terminal, text editor) ask for some icons that come from the "extra"
set of COSMIC's icon theme. Redox's `cosmic-icons` package does not install that set. The extra icons
live in libcosmic, in `cosmic-icons/extra/scalable`.

A missing icon is expensive. The icon lookup does not remember names it failed to find, and it tries
every folder of the theme and of the themes it inherits (Cosmic, Pop, hicolor: about 900 folders),
with three extensions each. The file manager asks for `navbar-open-symbolic`, the button that shows
and hides its sidebar, every time it draws its header. In a VM, clicking through folders for 30 s
made 43 900 opens, and 40 600 of them were that one icon and its two fallbacks (`navbar-open`,
`navbar`). On the real PC it was 18 000 to 40 000 opens every 10 s, and the file system's single
queue was busy for half that time.

This folder holds the extra icons that Redox's `Cosmic` theme lacks: 116 of the set, taken from
libcosmic at revision `dd108aa`. Icons the package already has are left out, so no file is installed
twice. `build-image.sh` copies them into the `webdesk` recipe, which installs them under
`/usr/share/icons/Cosmic/scalable/`.

To find which icons are still missing, look in the log for `redoxfs: icon NAME not found N times`
lines (from `recipe/redoxfs/zz-t-open-paths.patch`).

License: Creative Commons Attribution-ShareAlike 4.0 (`LICENSE`), as in COSMIC's icon theme by
System76.

Two links stand for icons that are there under another name or in another place, found by the file
system's tally on 2026-12-15 (each looked for every time the file manager drew a list):

- `scalable/mimetypes/text-plain.svg` leads to `text-x-generic.svg` of the same theme: Cosmic has the
  generic text icon only under that name, and the file manager asked for `text-plain` 930 times in 40 s.
- `scalable/apps/com.system76.CosmicFiles.svg` leads to the file manager's own icon, which its package puts
  only in hicolor's sized folders: found at last, but after about 1460 empty folders each time.
