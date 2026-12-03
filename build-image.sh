#!/usr/bin/env bash
# Builds the web shell and a Redox image that boots into it: redox/build/x86_64/my-webdesk/harddrive.img
# With the argument "live" it also builds the image to write to a USB stick: .../my-webdesk/redox-live.iso
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
recipes="$here/redox/recipes/wip/web"

(cd "$here/shell" && npm run build)

# The desktop: its window, its session script and the shell's files.
rm -rf "$recipes/webdesk"
mkdir -p "$recipes/webdesk"
cp "$here"/recipe/webdesk/* "$recipes/webdesk/"
cp -r "$here/shell/dist" "$recipes/webdesk/shell"

# The service bridge: its sources, without what was built for this machine.
rm -rf "$recipes/webdesk-bridge"
mkdir -p "$recipes/webdesk-bridge/source"
cp "$here/recipe/webdesk-bridge/recipe.toml" "$recipes/webdesk-bridge/"
cp -r "$here/bridge/Cargo.toml" "$here/bridge/Cargo.lock" "$here/bridge/src" "$recipes/webdesk-bridge/source/"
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
# The image configuration, with the list of what our recipes depend on, each marked as prebuilt.
python3 - "$here/redox/recipes" "$here/config/my-webdesk.toml" "$here/redox/config/x86_64/my-webdesk.toml" "$here/recipe" <<'PY'
import pathlib, re, secrets, sys, tomllib

recipes_dir, template, output, ours = map(pathlib.Path, sys.argv[1:])

# The upstream recipe of each package we change, with its source pinned and patched: two lines of ours
# follow its "git" line.
recipes = {}
for path in recipes_dir.rglob("recipe.toml"):
    recipes.setdefault(path.parent.name, path)

changed = sorted(rev.parent for rev in ours.glob("*/rev"))
for folder in changed:
    recipe = recipes[folder.name]
    patches = ", ".join(f'"{patch.name}"' for patch in sorted(folder.glob("*.patch")))
    pinned = f'rev = "{(folder / "rev").read_text().strip()}"\npatches = [{patches}]\n'
    text = re.sub(r'(?m)^(rev|patches) = .*\n', "", recipe.read_text())
    text, found = re.subn(r'(?m)^(git = "[^"]+"\n)', lambda line: line.group(1) + pinned, text, count=1)
    assert found == 1, f"the {folder.name} recipe changed upstream: look at it again"
    recipe.write_text(text)

def dependencies(name, with_build_only):
    recipe = tomllib.loads(recipes[name].read_text())
    build, package = recipe.get("build") or {}, recipe.get("package") or {}
    found = (build.get("dependencies") or []) + (package.get("dependencies") or [])
    return found + (build.get("dev-dependencies") or []) if with_build_only else found

def tree(with_build_only):
    seen, todo = set(), ["webkitgtk3"] + [name for folder in changed for name in dependencies(folder.name, with_build_only)]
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
output.write_text(text.replace("# @prebuilt-dependencies@", "\n".join(lines)))
print(f"{len(needed)} prebuilt dependencies")
PY
printf '%s\n' 'PODMAN_BUILD?=1' 'REPO_BINARY?=1' 'CONFIG_NAME?=my-webdesk' > "$here/redox/.config"

cd "$here/redox"
# Without a terminal the cookbook's full-screen progress view fails: CI=1 makes it print plain lines instead.
[ -t 0 ] || export CI=1
# Whatever still has to be compiled must not take all the memory of the machine.
export COOKBOOK_MAKE_JOBS=8
# The recipes are ours and change often: clean them, so that they are cooked again each time.
make c.webdesk c.webdesk-bridge || true
make all
if [ "${1:-}" = live ]; then
    make live
fi
