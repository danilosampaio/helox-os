#!/usr/bin/env bash
# Builds the web shell and a Redox image that boots into it: redox/build/x86_64/my-webdesk/harddrive.img
# With the argument "live" it also builds the image to write to a USB stick: .../my-webdesk/redox-live.iso
# With PINNED=1 in the environment it takes no newer prebuilt package from Redox's server than it already has.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
recipes="$here/redox/recipes/wip/web"

(cd "$here/shell" && npm run build)

# The desktop: its window, its session script and the shell's files.
rm -rf "$recipes/webdesk"
mkdir -p "$recipes/webdesk"
cp "$here"/recipe/webdesk/* "$recipes/webdesk/"
cp -r "$here/shell/dist" "$recipes/webdesk/shell"
# The theme of the COSMIC apps in Helox's colours (written by theme/cosmic-theme-gen).
cp -r "$here/theme/cosmic" "$recipes/webdesk/cosmic"
# The buttons of the title bars Orbital draws, in the same colours.
cp -r "$here/theme/orbital" "$recipes/webdesk/orbital"
# Icons of the COSMIC theme that its Redox package leaves out (see theme/cosmic-icons-extra/README.md).
cp -r "$here/theme/cosmic-icons-extra" "$recipes/webdesk/cosmic-icons-extra"
# The time zone database, taken from the build machine (Fedora's tzdata package; public domain), without
# its "right" and "posix" copies. Redox has none, and programs that read it (the COSMIC apps, GLib, the
# shell's `date`) took the zone set in Settings for UTC; the COSMIC apps also looked for the zone's name as
# a file in the current folder each time they wrote a date.
[ -f /usr/share/zoneinfo/America/Fortaleza ] || { echo "the build needs the time zone database (tzdata) in /usr/share/zoneinfo" >&2; exit 1; }
mkdir -p "$recipes/webdesk/zoneinfo"
(cd /usr/share/zoneinfo && tar --exclude=./right --exclude=./posix -cf - .) | tar -xf - -C "$recipes/webdesk/zoneinfo"
# What cards need loaded into them to work (the wireless card's program, from its maker), with its licence.
cp -r "$here/firmware" "$recipes/webdesk/firmware"

# The service bridge: its sources, without what was built for this machine.
rm -rf "$recipes/webdesk-bridge"
mkdir -p "$recipes/webdesk-bridge/source"
cp "$here/recipe/webdesk-bridge/recipe.toml" "$recipes/webdesk-bridge/"
cp -r "$here/bridge/Cargo.toml" "$here/bridge/Cargo.lock" "$here/bridge/src" "$recipes/webdesk-bridge/source/"

# The window that Wayland programs run in (Firefox), likewise.
rm -rf "$recipes/webdesk-wayland"
mkdir -p "$recipes/webdesk-wayland/source"
cp "$here/recipe/webdesk-wayland/recipe.toml" "$recipes/webdesk-wayland/"
cp -r "$here/wayland/Cargo.toml" "$here/wayland/Cargo.lock" "$here/wayland/src" "$recipes/webdesk-wayland/source/"

# Firefox, built here for its sound and its JIT: Redox's recipe with two options changed and a patch
# (recipe/firefox-helox). It takes an hour to build, so its files are copied only when they differ, and what was
# built from them stays.
mkdir -p "$recipes/firefox-helox"
firefox_key="$(cat "$here/recipe/firefox-helox/recipe.toml" "$here/recipe/firefox-helox/mozconfig" "$here"/recipe/firefox-helox/*.patch | sha256sum | cut -c1-12)"
if [ -n "${FIREFOX_STAGE:-}" ]; then
    # FIREFOX_STAGE=firefox-helox-KEY.tar.zst: what a build of that recipe put in its package, packed by
    # `./release-inputs.py firefox` (how releases are made on GitHub, where an hour of Firefox and its 29 GB
    # do not fit). It goes into the image as it is, by a recipe that only unpacks it. KEY names the recipe
    # it was built from, which must be the one here.
    case "$(basename "$FIREFOX_STAGE")" in
        "firefox-helox-$firefox_key.tar.zst") ;;
        *) echo "$FIREFOX_STAGE was built from another recipe/firefox-helox than this one ($firefox_key): build Firefox and run ./release-inputs.py firefox" >&2; exit 1 ;;
    esac
    zstd -q -d -f "$FIREFOX_STAGE" -o "$recipes/firefox-helox/staged.tar"
    printf '%s\n' '# Firefox as recipe/firefox-helox built it, unpacked from staged.tar (see FIREFOX_STAGE in build-image.sh).' \
        '[build]' 'template = "custom"' 'script = """' 'mkdir -p "${COOKBOOK_STAGE}"' 'tar -xf "${COOKBOOK_RECIPE}/staged.tar" -C "${COOKBOOK_STAGE}"' '"""' \
        > "$recipes/firefox-helox/recipe.toml"
else
    rm -f "$recipes/firefox-helox/staged.tar"
    for file in "$here"/recipe/firefox-helox/*; do
        cmp -s "$file" "$recipes/firefox-helox/$(basename "$file")" || cp "$file" "$recipes/firefox-helox/"
    done
    # The cookbook puts patches in a source it fetches, and in a pinned build it fetches none.
    if [ "${PINNED:-}" = 1 ]; then
        for patch in "$here"/recipe/firefox-helox/*.patch; do
            git -C "$recipes/firefox-helox/source" apply --reverse --check "$patch" 2> /dev/null \
                || git -C "$recipes/firefox-helox/source" apply "$patch"
        done
    fi
fi

# The installer, likewise.
rm -rf "$recipes/helox-install"
mkdir -p "$recipes/helox-install/source"
cp "$here/recipe/helox-install/recipe.toml" "$recipes/helox-install/"
cp -r "$here/installer/Cargo.toml" "$here/installer/Cargo.lock" "$here/installer/src" "$recipes/helox-install/source/"
# ext4's own tools, which the installer makes room with (recipe/helox-e2fsprogs): built once, and again when
# its two files change.
mkdir -p "$recipes/helox-e2fsprogs"
for file in recipe.toml partition-in-a-disk.patch; do
    cmp -s "$here/recipe/helox-e2fsprogs/$file" "$recipes/helox-e2fsprogs/$file" \
        || { cp "$here/recipe/helox-e2fsprogs/$file" "$recipes/helox-e2fsprogs/$file"; rm -rf "$recipes/helox-e2fsprogs/source" "$recipes/helox-e2fsprogs/target"; }
done
# Redox's own packages that we change: each folder of recipe/ with a `rev` file is one of them. It is built
# from that revision (the one its prebuilt package came from) with every patch of the folder on top, in the
# order of their names. When the revision or a patch changes, the fetched source and what was built from it
# are thrown away, so that the patches meet clean files.
for rev in "$here"/recipe/*/rev; do
    name="$(basename "$(dirname "$rev")")"
    theirs="$(dirname "$(find "$here/redox/recipes" \( -name source -o -name target \) -prune -o -type f -path "*/$name/recipe.toml" -print | head -n 1)")"
    wanted="$(cat "$rev" "$here/recipe/$name"/*.patch | sha256sum | cut -d' ' -f1)"
    if [ "$(cat "$theirs/.webdesk-patches" 2>/dev/null || true)" != "$wanted" ]; then
        rm -rf "$theirs/source" "$theirs/target"
        rm -f "$theirs"/*.patch
        printf '%s\n' "$wanted" > "$theirs/.webdesk-patches"
    fi
    cp "$here/recipe/$name"/*.patch "$theirs/"
done
# The wireless driver and the two libraries it is made with are ours (wifi/), but are built inside Redox's
# base package, beside the drivers they share code with: a patch of recipe/base/ names them there, and they
# are copied in, here when base's source is at hand (so that a change of ours is seen and built) and again
# by the recipe when it builds (a source fetched anew has none of it yet).
base="$(dirname "$(find "$here/redox/recipes" \( -name source -o -name target \) -prune -o -type f -path "*/base/recipe.toml" -print | head -n 1)")"
rm -rf "$base/helox-wifi"
mkdir -p "$base/helox-wifi"
for crate in wpa ieee80211 iwlwifid; do
    mkdir "$base/helox-wifi/$crate"
    cp -r "$here/wifi/$crate/Cargo.toml" "$here/wifi/$crate/src" "$base/helox-wifi/$crate/"
done
cp "$here/wifi/iwlwifid/config.toml" "$base/helox-wifi/iwlwifid/"
if [ -d "$base/source/drivers/net" ] && ! diff -rq "$base/helox-wifi" "$base/source/drivers/net" 2>/dev/null | grep -qv '^Only in .*/source/drivers/net'; then
    : # already there, as it is here
elif [ -d "$base/source/drivers/net" ]; then
    for crate in wpa ieee80211 iwlwifid; do
        rm -rf "$base/source/drivers/net/$crate"
    done
    cp -r "$base/helox-wifi/." "$base/source/drivers/net/"
fi
# The interpreter of the machine's ACPI tables that acpid is built with: Redox's own copy of the `acpi`
# crate, at the commit base's Cargo.lock names, with one change of ours (recipe/base/acpi/). It is not
# part of base's source, so a copy with the change is put beside it, and base is told to build with that
# one (recipe/base/acpid-aml-of-ours.patch). The copy comes from what cargo fetched for an earlier build,
# or from Redox's server.
acpi_rev=90cbe88e13468c7cc80a68c801a3dd2ea8f51d02
acpi="$(find "$here/redox/build/podman/.cargo/git/checkouts" -maxdepth 2 -path "*/acpi-*/${acpi_rev:0:7}" 2> /dev/null | head -n 1 || true)"
if [ -z "$acpi" ]; then
    acpi="$here/redox/build/helox-acpi-source"
    [ -d "$acpi/.git" ] || git clone -q https://gitlab.redox-os.org/redox-os/acpi.git "$acpi"
    git -C "$acpi" checkout -q "$acpi_rev"
fi
rm -rf "$base/helox-acpi"
mkdir -p "$base/helox-acpi"
cp -r "$acpi/Cargo.toml" "$acpi/src" "$acpi"/LICENCE-* "$base/helox-acpi/"
git -C "$here/redox" apply --directory="${base#"$here/redox/"}/helox-acpi" "$here/recipe/base/acpi/aml-string-not-utf8.patch"
if [ -d "$base/source" ] && ! diff -rq "$base/helox-acpi" "$base/source/helox-acpi" > /dev/null 2>&1; then
    rm -rf "$base/source/helox-acpi"
    cp -r "$base/helox-acpi" "$base/source/helox-acpi"
fi
# The COSMIC apps (file manager, terminal, text editor) are built here for our changes to two libraries they
# share, each taken at the commit their Cargo.lock names: winit's part for Orbital, with a Cargo.toml of its own
# (recipe/cosmic/winit-orbital), and the clipboard (recipe/cosmic/window-clipboard). Each app's patches tell cargo
# to build with these copies.
at_commit() { # FOLDER REPOSITORY COMMIT
    [ "$(git -C "$1" rev-parse HEAD 2> /dev/null || true)" != "$3" ] || return 0
    rm -rf "$1"
    git init -q "$1"
    git -C "$1" fetch -q --depth 1 "$2" "$3"
    git -C "$1" checkout -q FETCH_HEAD
}
winit="$here/redox/build/helox-winit-source"
at_commit "$winit" https://github.com/pop-os/winit.git 9567503d34130113e36b0167a2b8829c3756e429
clipboard="$here/redox/build/helox-window-clipboard-source"
at_commit "$clipboard" https://github.com/pop-os/window_clipboard.git f68595ee0e62fbd6589f4709b5aaa5c3c7ea5f6c
for app in cosmic-edit cosmic-files cosmic-term; do
    theirs="$here/redox/recipes/cosmic/$app"
    rm -rf "$theirs/helox-winit-orbital" "$theirs/helox-window-clipboard"
    mkdir -p "$theirs/helox-winit-orbital" "$theirs/helox-window-clipboard"
    cp -r "$winit/winit-orbital/src" "$winit/LICENSE" "$here/recipe/cosmic/winit-orbital/Cargo.toml" "$theirs/helox-winit-orbital/"
    cp -r "$clipboard"/* "$theirs/helox-window-clipboard/"
    git -C "$here/redox" apply --directory="recipes/cosmic/$app/helox-winit-orbital" "$here/recipe/cosmic/winit-orbital"/*.patch
    git -C "$here/redox" apply --directory="recipes/cosmic/$app/helox-window-clipboard" "$here/recipe/cosmic/window-clipboard"/*.patch
    for copy in helox-winit-orbital helox-window-clipboard; do
        if [ -d "$theirs/source" ] && ! diff -rq "$theirs/$copy" "$theirs/source/$copy" > /dev/null 2>&1; then
            rm -rf "${theirs:?}/source/$copy"
            cp -r "$theirs/$copy" "$theirs/source/$copy"
        fi
    done
done
# The image configuration, with the list of what our recipes depend on, each marked as prebuilt.
python3 - "$here/redox/recipes" "$here/config/my-webdesk.toml" "$here/redox/config/x86_64/my-webdesk.toml" "$here/recipe" "$recipes/webdesk/system" <<'PY'
import pathlib, re, secrets, sys, tomllib

recipes_dir, template, output, ours, system = map(pathlib.Path, sys.argv[1:])

# The upstream recipe of each package we change, with its source pinned and patched: two lines of ours
# follow its "git" line.
recipes = {}
for path in recipes_dir.rglob("recipe.toml"):
    recipes.setdefault(path.parent.name, path)
# What Firefox is built with is read from our recipe, also when it comes already built (FIREFOX_STAGE).
recipes["firefox-helox"] = ours / "firefox-helox" / "recipe.toml"

changed = sorted(rev.parent for rev in ours.glob("*/rev"))
for folder in changed:
    recipe = recipes[folder.name]
    patches = ", ".join(f'"{patch.name}"' for patch in sorted(folder.glob("*.patch")))
    pinned = f'rev = "{(folder / "rev").read_text().strip()}"\npatches = [{patches}]\n'
    text = re.sub(r'(?m)^(rev|patches) = .*\n', "", recipe.read_text())
    text, found = re.subn(r'(?m)^(git = "[^"]+"\n)', lambda line: line.group(1) + pinned, text, count=1)
    assert found == 1, f"the {folder.name} recipe changed upstream: look at it again"
    if folder.name == "base":
        # Our crates go into the source before it is built (see above).
        copies = ['cp -r "${COOKBOOK_RECIPE}/helox-wifi/." "${COOKBOOK_SOURCE}/drivers/net/"\n',
                  'rm -rf "${COOKBOOK_SOURCE}/helox-acpi" && cp -r "${COOKBOOK_RECIPE}/helox-acpi" "${COOKBOOK_SOURCE}/helox-acpi"\n']
        for line in copies:
            text = text.replace(line, "")
        copy = "".join(copies)
        text, found = re.subn(r'(?m)^(cd "\$\{COOKBOOK_SOURCE\}" && make install-base)', lambda line: copy + line.group(1), text, count=1)
        assert found == 1, "the base recipe's script changed upstream: look at it again"
    if folder.name == "mesa":
        # With the part that draws with a virtual machine's graphics card (recipe/base/, virtio-gpud).
        text, found = re.subn(r"-Dgallium-drivers=swrast\b(?!,virgl)", "-Dgallium-drivers=swrast,virgl", text)
        assert "-Dgallium-drivers=swrast,virgl" in text, "the mesa recipe changed upstream: look at it again"
    if folder.name.startswith("cosmic-"):
        copies = [f'rm -rf "${{COOKBOOK_SOURCE}}/{name}" && cp -r "${{COOKBOOK_RECIPE}}/{name}" "${{COOKBOOK_SOURCE}}/{name}"\n'
                  for name in ("helox-winit-orbital", "helox-window-clipboard")]
        for line in copies:
            text = text.replace(line, "")
        copy = "".join(copies)
        text, found = re.subn(r'(?m)^(cookbook_cargo )', lambda line: copy + line.group(1), text, count=1)
        assert found == 1, f"the {folder.name} recipe's script changed upstream: look at it again"
    recipe.write_text(text)

# Firefox comes prebuilt, and Redox's server builds it from a newer recipe than the one this tree has, whose
# list of dependencies is of the X11 build it used to be (and of what compiling it takes). What the package
# needs here is what it runs with; the rest of that comes with GTK.
recipe = recipes["firefox"]
text, found = re.subn(r'(?s)(?<=\n)dependencies = \[.*?\]\n', 'dependencies = ["gtk3", "nspr"]\n', recipe.read_text(), count=1)
assert found == 1, "the firefox recipe changed upstream: look at it again"
recipe.write_text(text)

def dependencies(name, with_build_only):
    recipe = tomllib.loads(recipes[name].read_text())
    build, package = recipe.get("build") or {}, recipe.get("package") or {}
    found = (build.get("dependencies") or []) + (package.get("dependencies") or [])
    return found + (build.get("dev-dependencies") or []) if with_build_only else found

def tree(with_build_only):
    # Firefox is built here too (recipe/firefox-helox), against prebuilt packages like the rest.
    seen, todo = set(), ["webkitgtk3", "libxkbcommon"] + dependencies("firefox-helox", with_build_only) + [name for folder in changed for name in dependencies(folder.name, with_build_only)]
    while todo:
        name = todo.pop().removeprefix("host:").removeprefix("target:")
        if name in seen:
            continue
        seen.add(name)
        if name in recipes:
            todo += dependencies(name, with_build_only)
    return seen

# Everything in that tree comes prebuilt, except the packages we change ourselves.
needed = sorted(name for name in tree(True) if name in recipes and name not in {folder.name for folder in changed})
lines = [f'"{name}" = "binary"' for name in needed]
text = template.read_text()
assert "# @prebuilt-dependencies@" in text and "@greeter-password@" in text
# Nobody signs in as the sign-in screen's own account: its password is made up here and kept nowhere.
text = text.replace("@greeter-password@", secrets.token_hex(16))
# Which Helox this is: the release's tag (HELOX_VERSION, given by the release workflow), else "dev".
import datetime, os, subprocess
commit = subprocess.run(["git", "-C", str(ours.parent), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
text = text.replace("@helox-version@", os.environ.get("HELOX_VERSION") or "dev")
text = text.replace("@helox-built@", datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"))
text = text.replace("@helox-commit@", commit)
output.write_text(text.replace("# @prebuilt-dependencies@", "\n".join(lines)))

# The files that the image's list puts in place itself, ours and Redox's, belong to no package, and an update
# moves packages: the webdesk package carries a copy of each, which helox-update puts in its place. Not those
# that are this machine's own (its name, network, time zone and keyboard, the release it is, its channel).
def files(config):
    inside = tomllib.loads(config.read_text())
    found = {}
    for include in inside.get("include", []):
        found |= files((config.parent / include).resolve())
    return found | {file["path"]: file for file in inside.get("files", [])}

machines = ("/etc/helox-release", "/etc/hostname", "/etc/localtime", "/etc/net/", "/etc/pkg.d/10_helox", "/etc/webdesk/", "/etc/os-release", "/usr/lib/os-release")
for path, file in files(output).items():
    if file.get("directory") or file.get("symlink") or path.startswith(machines):
        continue
    copy = system / path.lstrip("/")
    copy.parent.mkdir(parents=True, exist_ok=True)
    copy.write_text(file["data"])
print(f"{len(needed)} prebuilt dependencies")
PY
printf '%s\n' 'PODMAN_BUILD?=1' 'REPO_BINARY?=1' 'CONFIG_NAME?=my-webdesk' > "$here/redox/.config"

# The key every package of the image is signed with, which Helox's updates must be signed with too (pkg
# keeps a server's key after its first answer and refuses packages signed by another). Without one the
# cookbook makes a key of its own, fine for an image tried here; a release gives Helox's own, from the
# workflow's secret, and its public half must be config/helox-pkg-key.pub.toml.
if [ -n "${HELOX_PKG_KEY:-}" ]; then
    mkdir -p "$here/redox/build"
    printf '%s\n' "$HELOX_PKG_KEY" > "$here/redox/build/id_ed25519.toml"
    cp "$here/config/helox-pkg-key.pub.toml" "$here/redox/build/id_ed25519.pub.toml"
    chmod 600 "$here/redox/build/id_ed25519.toml"
fi

cd "$here/redox"
# Without a terminal the cookbook's full-screen progress view fails: CI=1 makes it print plain lines instead.
[ -t 0 ] || export CI=1
# Whatever still has to be compiled must not take all the memory of the machine.
export COOKBOOK_MAKE_JOBS=8
# PINNED=1 builds from the prebuilt packages that are already here (downloaded by an earlier build, or put
# back from a kept copy: see docs/redox/README.md), whatever Redox's server has by now. That is the cookbook's offline
# mode, in which it fetches nothing at all; so the sources of the packages we patch, where they are not
# here, are fetched first, by hand, the way the cookbook would have: that revision, its submodules, and
# our patches on top.
if [ "${PINNED:-}" = 1 ]; then
    # Redox's package server stands behind a check for robots that GitHub's machines do not pass. Of it a
    # pinned build needs only its public key and its list of packages, and that list is the one in
    # config/prebuilt-packages.lock (name and hash of each package): both are put where the cookbook
    # keeps them, new, so that it asks the server for neither.
    mkdir -p build/remotes
    printf 'pkey = "%s"\n' 578b09da56eb4ae1d1ab356b84ab860ca763ca859bed7557a91954c3bf59677e > build/remotes/pub_key_static.redox-os.org.toml
    { printf 'build_id = "helox-pinned"\n\n[packages]\n'
      awk -F'\t' '!/^#/ && NF >= 4 { printf "\"%s\" = \"%s\"\n", $1, $4 }' "$here/config/prebuilt-packages.lock"
    } > build/remotes/repo_static.redox-os.org_x86_64-unknown-redox.toml
    for rev in "$here"/recipe/*/rev; do
        name="$(basename "$(dirname "$rev")")"
        theirs="$(dirname "$(find "$here/redox/recipes" \( -name source -o -name target \) -prune -o -type f -path "*/$name/recipe.toml" -print | head -n 1)")"
        [ -d "$theirs/source" ] && continue
        url="$(sed -n 's/^git = "\(.*\)"$/\1/p' "$theirs/recipe.toml" | head -n 1)"
        git init -q "$theirs/source"
        git -C "$theirs/source" remote add origin "$url"
        git -C "$theirs/source" fetch -q --depth 1 origin "$(cat "$rev")"
        git -C "$theirs/source" checkout -q FETCH_HEAD
        git -C "$theirs/source" submodule update -q --init --recursive --depth 1
        for patch in "$here/recipe/$name"/*.patch; do
            git -C "$theirs/source" apply "$patch"
        done
        # Our crates that base is built with, put in as when its source was already here (see above).
        if [ "$name" = base ]; then
            cp -r "$theirs/helox-wifi/." "$theirs/source/drivers/net/"
            cp -r "$theirs/helox-acpi" "$theirs/source/helox-acpi"
        fi
        for copy in helox-winit-orbital helox-window-clipboard; do
            [ ! -d "$theirs/$copy" ] || cp -r "$theirs/$copy" "$theirs/source/$copy"
        done
    done
    # What is built from source although the image takes Redox's packages: what the server has no
    # package of (gperf, of which only the recipe is there), and every tool the build runs on this machine
    # (a dependency named host:..., such as host:zlib and host:python312), for which the server has none.
    # The offline mode does not download their sources either.
    by_git="$(python3 - "$here" <<'PY'
import pathlib, sys, time, tomllib, urllib.request

here = pathlib.Path(sys.argv[1])
locked = {line.split("\t")[0] for line in (here / "config/prebuilt-packages.lock").read_text().splitlines() if line and not line.startswith("#")}
wanted = tomllib.loads((here / "redox/config/x86_64/my-webdesk.toml").read_text()).get("packages", {})
recipes = {}
for path in (here / "redox/recipes").glob("**/recipe.toml"):
    inside = path.parts[len(here.parts) + 2:-1]
    if "source" not in inside and "target" not in inside:
        recipes.setdefault(path.parent.name, tomllib.loads(path.read_text()) | {"folder": path.parent})

def dependencies(name):
    recipe = recipes.get(name, {})
    build, package = recipe.get("build") or {}, recipe.get("package") or {}
    return (build.get("dependencies") or []) + (build.get("dev-dependencies") or []) + (package.get("dependencies") or [])

# What is ours and comes from a source published as a file too (helox-e2fsprogs).
from_source = {name for name, rule in wanted.items() if rule == "source" or (rule == "binary" and name not in locked)}
seen, todo = set(), [(name, False) for name in wanted]
while todo:
    name, host = todo.pop()
    if (name, host) in seen:
        continue
    seen.add((name, host))
    if host:
        from_source.add(name)
    for dependency in dependencies(name):
        todo.append((dependency.removeprefix("host:").removeprefix("target:"), host or dependency.startswith("host:")))
by_git = set()
for name in sorted(from_source):
    # A source that is another recipe's (libatomic's is gcc13's) is fetched as that one's.
    while name in recipes and "same_as" in (recipes[name].get("source") or {}):
        name = (recipes[name]["folder"] / recipes[name]["source"]["same_as"]).resolve().name
    if name not in recipes or (recipes[name]["folder"] / "source").is_dir():
        continue
    folder, source = recipes[name]["folder"], recipes[name].get("source") or {}
    if "git" in source:
        by_git.add(name)
    elif "tar" in source and not (folder / "source.tar").is_file():
        print(f"{name}: built from source, fetched from {source['tar']}", file=sys.stderr)
        # Tried again when the server cannot be reached for a moment: a release once failed for that alone.
        for wait in (10, 30, 60, 120, None):
            try:
                urllib.request.urlretrieve(source["tar"], folder / "source.tar.part")
                break
            except OSError as error:
                if wait is None:
                    raise
                print(f"{name}: {error}; again in {wait} s", file=sys.stderr)
                time.sleep(wait)
        (folder / "source.tar.part").rename(folder / "source.tar")
print(",".join(sorted(by_git)))
PY
)"
    # The crates of what is compiled here in Rust, into the cargo home of the cookbook's container: the
    # offline mode builds with what is there, and a tree fetched anew has none.
    for name in $(sed -n 's/^"\{0,1\}\([A-Za-z0-9_.-]*\)"\{0,1\} = "source"$/\1/p' "$here/redox/config/x86_64/my-webdesk.toml"); do
        folder="$(dirname "$(find "$here/redox/recipes" \( -name source -o -name target \) -prune -o -type f -path "*/$name/recipe.toml" -print | head -n 1)")"
        [ -f "$folder/source/Cargo.toml" ] || continue
        CARGO_HOME="$here/redox/build/podman/.cargo" cargo fetch --quiet --manifest-path "$folder/source/Cargo.toml"
    done
    # The crates of Redox's own build tools, which the offline mode builds without fetching (a tree
    # fetched anew, as on GitHub's machine, has none yet).
    # The cookbook's container, set up first: the steps below run in it.
    make build/container.tag
    make cargo-fetch
    # A source from git, with the script some recipes run on it, is fetched by the cookbook itself, as
    # source whatever the image's list says. Those scripts use the cross compiler's tools (libtool's), so
    # the compiler is unpacked first, from the archives kept with the packages.
    if [ -n "$by_git" ]; then
        make prefix REPO_OFFLINE=1
        make "f.$by_git" REPO_BINARY=0
    fi
    export REPO_OFFLINE=1
fi
# A pinned build leaves its own list of packages where the cookbook keeps the server's, and the cookbook would
# take it for that: thrown away, the server is asked again.
if [ "${PINNED:-}" != 1 ] && grep -qs 'helox-pinned' build/remotes/repo_*.toml; then
    rm -rf build/remotes
fi
# The recipes are ours and change often: clean them, so that they are cooked again each time.
make c.webdesk c.webdesk-bridge c.webdesk-wayland c.helox-install || true
make all
if [ "${1:-}" = live ]; then
    make live
    # A place on the stick for what a running system keeps of itself: a fourth partition, FAT, with files
    # of a fixed size made here: helox.log, full of empty lines, for the text of the log, and media.tar,
    # an archive with only a note in it, for the screenshots and recordings of the screen. Helox has no
    # FAT of its own: it writes straight into the blocks those files already own (helox-logs, in the
    # webdesk package), which helox.map, the first file, tells it; any other system then reads the files
    # like any others. The file system is written here block by block, so that where each file lies is
    # known and nothing but this script is needed.
    python3 - "$here/redox/build/x86_64/my-webdesk/redox-live.iso" <<'PY'
import datetime, pathlib, struct, sys, uuid, zlib

image = pathlib.Path(sys.argv[1])
SECTOR, MIB = 512, 1 << 20
LOG, MEDIA = 96 * MIB, 1000 * MIB
PARTITION = 1100 * MIB
# What the two partitions of ours are called: in the partition table, and as the volume names of their
# file systems (eleven letters at most, capitals). A firmware's list of what to start from, and a desktop's
# list of disks, show one or the other. Each also has a number of its own that stays the same from image
# to image, so that what points at "the boot partition of the Helox stick" still does after a new image.
NAME, BOOT_NAME = "Helox logs", "Helox boot"
LABEL, BOOT_LABEL = b"HELOX LOGS ", b"HELOX BOOT "
OWN, BOOT_OWN = uuid.UUID("48454c4f-584c-4f47-8000-000000000004"), uuid.UUID("48454c4f-5842-4f4f-8000-000000000002")
EFI_SYSTEM = uuid.UUID("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")
CLUSTER = 8  # sectors
now = datetime.datetime.now(datetime.timezone.utc)
made = f"image of {now:%Y-%m-%d %H:%M} UTC"

with image.open("r+b") as disk:
    disk.seek(SECTOR)
    header = bytearray(disk.read(SECTOR))
    assert header[:8] == b"EFI PART", "the live image has no GPT: look at it again"
    header_size = struct.unpack_from("<I", header, 12)[0]
    old_backup = struct.unpack_from("<Q", header, 32)[0]
    entries_lba, count, entry_size = struct.unpack_from("<QII", header, 72)
    disk.seek(entries_lba * SECTOR)
    entries = bytearray(disk.read(count * entry_size))
    names = [entries[at + 56:at + entry_size].decode("utf-16le").rstrip("\0") for at in range(0, len(entries), entry_size)]
    if NAME in names:
        sys.exit(0)  # this image already has it: make had nothing to build anew
    free = next(at for at in range(0, len(entries), entry_size) if not any(entries[at:at + 16]))

    # The partition goes after what is there, on a whole MiB; after it, room for the table's second copy.
    entries_sectors = -(-count * entry_size // SECTOR)
    disk.seek(0, 2)
    start = -(-disk.tell() // MIB) * MIB
    total = (start + PARTITION + MIB) // SECTOR
    disk.truncate(total * SECTOR)

    # FAT32: 32 sectors kept free, two tables, then the clusters. The root folder is cluster 2; the
    # files follow it, each in one unbroken run.
    sectors = PARTITION // SECTOR
    reserved = 32
    table = -(-(sectors // CLUSTER + 2) * 4 // SECTOR)
    data = reserved + 2 * table
    clusters = (sectors - data) // CLUSTER
    files, at = [], 3
    for name, size in (("HELOX   MAP", SECTOR), ("HELOX   LOG", LOG), ("MEDIA   TAR", MEDIA)):
        files.append((name, size, at, data + (at - 2) * CLUSTER))
        at += -(-size // (CLUSTER * SECTOR))
    assert at - 2 <= clusters, "the files do not fit the partition"

    def put(sector, content):
        disk.seek(start + sector * SECTOR)
        disk.write(content)

    boot = bytearray(SECTOR)
    boot[0:3] = b"\xEB\x58\x90"
    boot[3:11] = b"HELOX   "
    struct.pack_into("<HBHBHHBHHHII", boot, 11, SECTOR, CLUSTER, reserved, 2, 0, 0, 0xF8, 0, 63, 255, start // SECTOR, sectors)
    struct.pack_into("<IHHIHH", boot, 36, table, 0, 0, 2, 1, 6)
    boot[64:67] = b"\x80\x00\x29"
    struct.pack_into("<I", boot, 67, zlib.crc32(made.encode()))
    boot[71:82] = LABEL
    boot[82:90] = b"FAT32   "
    boot[510:512] = b"\x55\xAA"
    facts = bytearray(SECTOR)
    struct.pack_into("<I", facts, 0, 0x41615252)
    struct.pack_into("<III", facts, 484, 0x61417272, clusters - (at - 2), at)
    facts[510:512] = b"\x55\xAA"
    for copy in (0, 6):
        put(copy, boot)
        put(copy + 1, facts)

    chain = bytearray(table * SECTOR)
    struct.pack_into("<III", chain, 0, 0x0FFFFFF8, 0x0FFFFFFF, 0x0FFFFFFF)
    for name, size, first, sector in files:
        last = first + -(-size // (CLUSTER * SECTOR)) - 1
        for cluster in range(first, last):
            struct.pack_into("<I", chain, cluster * 4, cluster + 1)
        struct.pack_into("<I", chain, last * 4, 0x0FFFFFFF)
    put(reserved, chain)
    put(reserved + table, chain)

    date = (now.year - 1980) << 9 | now.month << 5 | now.day
    time = now.hour << 11 | now.minute << 5 | now.second // 2
    folder = bytearray(LABEL + b"\x08" + bytes(20))
    struct.pack_into("<HH", folder, 22, time, date)
    for name, size, first, sector in files:
        # 0x18: the name is shown in small letters.
        entry = bytearray(name.encode() + b"\x20\x18\x00")
        entry += struct.pack("<HHHHHHHI", time, date, date, first >> 16, time, date, first & 0xFFFF, size)
        folder += entry
    put(data, folder.ljust(CLUSTER * SECTOR, b"\0"))

    # helox.map: where the two other files lie, in sectors from the start of the partition, and how long
    # they are. Then the log, whose first line names it, and the archive, with a note as its only member:
    # after a member comes the next one's header, or blocks of zeros where the archive ends.
    (_, _, _, map_at), (_, _, _, log_at), (_, _, _, media_at) = files
    put(map_at, f"HELOX-MAP-1 {made}\nlog {log_at} {LOG}\nmedia {media_at} {MEDIA}\n".encode().ljust(SECTOR, b"\n"))
    first = f"HELOX-LOGS-1 {made}".ljust(SECTOR - 1).encode() + b"\n"
    disk.seek(start + log_at * SECTOR)
    disk.write(first)
    line = b"\n" * MIB
    for _ in range(LOG // MIB - 1):
        disk.write(line)
    disk.write(line[: MIB - SECTOR])
    note = (f"Screenshots and recordings of the screen kept by Helox OS ({made}).\n"
            "Each is named after the start of the system it is from and the number of its event;\n"
            "helox.log, beside this archive, has a line with the same number at the moment it was made.\n").encode()
    member = bytearray(SECTOR)
    member[0:100] = b"HELOX-MEDIA-1/README.txt".ljust(100, b"\0")
    member[100:136] = b"0000644\0" + b"0000000\0" + b"0000000\0" + f"{len(note):011o}\0".encode()
    member[136:148] = f"{int(now.timestamp()):011o}\0".encode()
    member[148:156] = b" " * 8
    member[156:157] = b"0"
    member[257:265] = b"ustar\0" + b"00"
    member[148:156] = f"{sum(member):06o}\0 ".encode()
    put(media_at, bytes(member) + note.ljust(SECTOR, b"\0"))

    # The second copy of the table that was at the old end is no longer one.
    disk.seek((old_backup - entries_sectors) * SECTOR)
    disk.write(bytes((entries_sectors + 1) * SECTOR))

    # The second bit of its attributes tells a firmware to leave the partition alone: it holds nothing to
    # start from, and a firmware that heeds the bit does not offer it.
    struct.pack_into("<16s16sQQQ", entries, free, uuid.UUID("EBD0A0A2-B9E5-4433-87C0-68B6B72699C7").bytes_le, OWN.bytes_le,
                     start // SECTOR, (start + PARTITION) // SECTOR - 1, 1 << 1)
    entries[free + 56:free + entry_size] = NAME.encode("utf-16le").ljust(entry_size - 56, b"\0")
    # The partition the firmware starts from, named too, in the table and in its own first sector (where
    # the name lies depends on the kind of FAT it is).
    for at in range(0, len(entries), entry_size):
        if entries[at:at + 16] != EFI_SYSTEM.bytes_le:
            continue
        entries[at + 16:at + 32] = BOOT_OWN.bytes_le
        entries[at + 56:at + entry_size] = BOOT_NAME.encode("utf-16le").ljust(entry_size - 56, b"\0")
        first = struct.unpack_from("<Q", entries, at + 32)[0] * SECTOR
        disk.seek(first)
        sector = disk.read(SECTOR)
        where = 71 if sector[82:87] == b"FAT32" else 43 if sector[54:57] == b"FAT" else None
        if where:
            disk.seek(first + where)
            disk.write(BOOT_LABEL)

    def sealed(header, this, other, entries_at):
        header = bytearray(header)
        struct.pack_into("<QQ", header, 24, this, other)
        struct.pack_into("<Q", header, 48, total - entries_sectors - 2)  # the last block a partition may use
        struct.pack_into("<Q", header, 72, entries_at)
        struct.pack_into("<I", header, 88, zlib.crc32(entries))
        struct.pack_into("<I", header, 16, 0)
        struct.pack_into("<I", header, 16, zlib.crc32(header[:header_size]))
        return header

    disk.seek(entries_lba * SECTOR)
    disk.write(entries)
    disk.seek(SECTOR)
    disk.write(sealed(header, 1, total - 1, entries_lba))
    disk.seek((total - 1 - entries_sectors) * SECTOR)
    disk.write(entries.ljust(entries_sectors * SECTOR, b"\0"))
    disk.write(sealed(header, total - 1, 1, total - 1 - entries_sectors))
    # The old-style table's one entry, which says "GPT", covers the whole disk.
    disk.seek(446)
    old_style = bytearray(disk.read(16))
    if old_style[4] == 0xEE:
        struct.pack_into("<I", old_style, 12, min(total - 1, 0xFFFFFFFF))
        disk.seek(446)
        disk.write(old_style)
print("log partition added to", image.name)
PY
fi

# The names of the packages the image has, for helox-update: the repository beside it has more (what was only
# needed to build), and a release's new packages are to reach the systems that update to it. They are those
# the image's list names and all they need.
python3 - "$here/redox" > "$here/redox/build/x86_64/my-webdesk/packages.txt" <<'PY'
import pathlib, sys, tomllib

redox = pathlib.Path(sys.argv[1])

def wanted(config):
    inside = tomllib.loads(config.read_text())
    found = {}
    for include in inside.get("include", []):
        found |= wanted((config.parent / include).resolve())
    return found | inside.get("packages", {})

todo, seen = [name for name, rule in wanted(redox / "config/x86_64/my-webdesk.toml").items() if rule != "ignore"], set()
while todo:
    name = todo.pop()
    record = redox / "repo/x86_64-unknown-redox" / f"{name}.toml"
    if name not in seen and record.is_file():
        seen.add(name)
        todo += tomllib.loads(record.read_text()).get("depends", [])
print(" ".join(sorted(seen)))
PY

# What came ready-made, written down: Redox's server only ever has the latest build of each package and
# of the cross compiler, so this list is the one record of what this image was made of. A change in it
# after a build means the server had newer packages. The files themselves are kept apart (see docs/redox/README.md).
python3 - "$here" > "$here/config/prebuilt-packages.lock" <<'PY'
import hashlib, pathlib, subprocess, sys, tomllib

here = pathlib.Path(sys.argv[1])
redox = here / "redox"
print("# Prebuilt packages and cross compiler of the last image built here. Written by build-image.sh.")
print("# Redox build system at", subprocess.run(["git", "-C", redox, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip())
for archive in sorted((redox / "prefix" / "x86_64-unknown-redox").glob("*.tar.gz")):
    digest = hashlib.sha256()
    with archive.open("rb") as data:
        while chunk := data.read(1 << 20):
            digest.update(chunk)
    print("# compiler", archive.name, archive.stat().st_size, "sha256", digest.hexdigest())
print("# name\tbuilt at\trecipes commit\tblake3 of the package\tbytes to download")
rows = []
for record in redox.glob("recipes/**/target/x86_64-unknown-redox/source*.toml"):
    if record.name == "source_info.toml":
        continue
    package = tomllib.loads(record.read_text())
    rows.append((package["name"], package.get("time_identifier", ""), package.get("commit_identifier", ""), package["blake3"], str(package.get("network_size", ""))))
for row in sorted(set(rows)):
    print("\t".join(row))
PY
