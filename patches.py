#!/usr/bin/env python3
"""Our changes to Redox's own packages (and GTK's Orbital back end), kept as patches in recipe/<package>/.

Each folder of recipe/ with a `rev` file is a package of Redox's that we change: it is built from that
revision with every patch of the folder on top, in the order of their names (build-image.sh). Its fetched
source, in redox/recipes/**/<package>/source/, is a git checkout of that revision with the patches applied
as changes of the working tree. This looks at those, without changing anything unless told to:

  ./patches.py status [PACKAGE...]   each package: its revision, its patches, the patches not described in
                                     docs/redox/README.md, and the files of its source edited beyond what
                                     the patches do (edits that the next build after a change of patch
                                     throws away)
  ./patches.py check [PACKAGE...]    every patch applied in order to that revision's files, as the build
                                     does, and where one does not apply, why
  ./patches.py files PACKAGE         which patches touch which file (those touched by more than one first:
                                     there, a patch depends on the ones before it)
  ./patches.py save PACKAGE NAME     the edits of the source beyond the patches, written as a new patch,
                                     recipe/PACKAGE/NAME.patch, then checked
  ./patches.py upstream PACKAGE [REV]
                                     the package's newest source (its branch at Redox, or REV) fetched into
                                     the source's git, and our patches tried on it: which apply, which do not,
                                     and which of the files we change Redox has changed since our revision.
                                     Nothing of ours or of the build changes (see the skill helox-patch-redox)
"""

import re
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
RECIPES = HERE / "redox" / "recipes"
DOCS = HERE / "docs" / "redox" / "README.md"
# What build-image.sh copies into a source from beside its recipe (ours, kept elsewhere in this
# repository: the wireless crates of wifi/, Redox's ACPI crate with our change of recipe/base/acpi/,
# and the COSMIC apps' window and clipboard libraries with those of recipe/cosmic/).
# A file there that is as its copy is not an edit.
COPIED = {"base": {"drivers/net/": "helox-wifi/", "helox-acpi/": "helox-acpi/"}}
COPIED |= {app: {"helox-winit-orbital/": "helox-winit-orbital/", "helox-window-clipboard/": "helox-window-clipboard/"} for app in ("cosmic-edit", "cosmic-files", "cosmic-term")}


def git(repo: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess:
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True, check=check)


def packages() -> list[str]:
    return sorted(rev.parent.name for rev in (HERE / "recipe").glob("*/rev"))


def recipe_of(name: str) -> Path | None:
    for found in RECIPES.rglob("recipe.toml"):
        if found.parent.name == name and "source" not in found.parts and "target" not in found.parts:
            return found.parent
    return None


def patches_of(name: str) -> list[Path]:
    return sorted((HERE / "recipe" / name).glob("*.patch"))


def touched(patch: Path) -> list[str]:
    """The files a patch changes, makes or takes away, relative to the source."""
    files: list[str] = []
    old = None
    for line in patch.read_text(errors="replace").splitlines():
        if line.startswith("--- "):
            old = line[4:].split("\t")[0].strip()
        elif line.startswith("+++ ") and old is not None:
            new = line[4:].split("\t")[0].strip()
            path = new if new != "/dev/null" else old
            path = path[2:] if path[:2] in ("a/", "b/") else path
            if path not in files:
                files.append(path)
            old = None
    return files


class Source:
    """A package's fetched source: a git checkout (with submodules) of the revision our patches are on."""

    def __init__(self, name: str):
        self.name = name
        recipe = recipe_of(name)
        self.root = recipe / "source" if recipe else None
        self.recipe = recipe
        self.subs: list[str] = []
        if self.present():
            listed = git(self.root, "submodule", "status", "--recursive", check=False).stdout.decode()
            self.subs = sorted((line.split()[1] for line in listed.splitlines() if line.split()), key=len, reverse=True)

    def present(self) -> bool:
        return bool(self.root and (self.root / ".git").exists())

    def repo_of(self, path: str) -> tuple[Path, str]:
        for sub in self.subs:
            if path.startswith(sub + "/"):
                return self.root / sub, path[len(sub) + 1 :]
        return self.root, path

    def at(self, path: str, revision: str = "HEAD") -> bytes | None:
        """The file as it is in the revision (for a file of a submodule: the submodule's checked-out one)."""
        repo, inside = self.repo_of(path)
        shown = git(repo, "show", f"{revision if repo == self.root else 'HEAD'}:{inside}", check=False)
        return shown.stdout if shown.returncode == 0 else None

    def changed(self) -> list[str]:
        """The files that differ from the revision in the working tree, submodules' included."""
        found: list[str] = []
        for repo, prefix in [(self.root, "")] + [(self.root / sub, sub + "/") for sub in self.subs]:
            listed = git(repo, "status", "--porcelain=v1", "-uall", "--ignore-submodules=all", check=False).stdout.decode()
            for line in listed.splitlines():
                path = line[3:].split(" -> ")[-1].strip('"')
                found.append(prefix + path)
        return found


def expected(source: Source, patches: list[Path], files: list[str], revision: str = "HEAD") -> tuple[Path, list[tuple[Path, str]]]:
    """A folder with the files as the revision has them and the patches applied in order; and the patches
    that did not apply, each with git's words."""
    place = Path(tempfile.mkdtemp(prefix=f"patches-{source.name}-"))
    for path in files:
        content = source.at(path, revision)
        if content is not None:
            (place / path).parent.mkdir(parents=True, exist_ok=True)
            (place / path).write_bytes(content)
    failed = []
    for patch in patches:
        applied = subprocess.run(["git", "apply", "--whitespace=nowarn", str(patch)], cwd=place, capture_output=True)
        if applied.returncode != 0:
            failed.append((patch, applied.stderr.decode().strip()))
    return place, failed


def beyond(source: Source) -> tuple[list[str], Path]:
    """The files of the source that are not as the revision and the patches make them."""
    patches = patches_of(source.name)
    files = sorted(set(source.changed()) | {path for patch in patches for path in touched(patch)})
    place, _ = expected(source, patches, files)
    edited = []
    for path in files:
        mine = source.root / path
        # Cargo writes its lock file again at every build (a patch's change to it is only where to start).
        if path.endswith("Cargo.lock"):
            continue
        copy = next((source.recipe / beside / path[len(inside) :] for inside, beside in COPIED.get(source.name, {}).items() if path.startswith(inside)), None)
        if copy and copy.is_file() and mine.is_file() and copy.read_bytes() == mine.read_bytes():
            continue
        theirs = place / path
        a = theirs.read_bytes() if theirs.is_file() else None
        b = mine.read_bytes() if mine.is_file() else None
        if a != b:
            edited.append(path)
    return edited, place


def status(names: list[str]) -> int:
    documented = DOCS.read_text() if DOCS.exists() else ""
    trouble = 0
    for name in names:
        source = Source(name)
        patches = patches_of(name)
        rev = (HERE / "recipe" / name / "rev").read_text().strip()
        print(f"{name}: revision {rev[:10]}, {len(patches)} patches")
        missing = [p.name for p in patches if p.name not in documented]
        if missing:
            print(f"  not in docs/redox/README.md: {', '.join(missing)}")
        if not source.present():
            print("  source not fetched (a build fetches it)")
            continue
        head = git(source.root, "rev-parse", "HEAD").stdout.decode().strip()
        if head != rev:
            print(f"  the source is at {head[:10]}, not at the revision: the next build fetches it again")
        edited, _ = beyond(source)
        if edited:
            trouble += 1
            print(f"  edited beyond the patches ({len(edited)}; `./patches.py save {name} NAME` keeps them):")
            for path in edited:
                print(f"    {path}")
    return 1 if trouble else 0


def check(names: list[str]) -> int:
    bad = 0
    good = 0
    for name in names:
        source = Source(name)
        if not source.present():
            print(f"{name}: source not fetched, not checked")
            continue
        patches = patches_of(name)
        files = sorted({path for patch in patches for path in touched(patch)})
        _, failed = expected(source, patches, files)
        if failed:
            bad += 1
            for patch, said in failed:
                print(f"{name}/{patch.name}: does not apply\n  " + "\n  ".join(said.splitlines()[:6]))
        else:
            good += len(patches)
            print(f"{name}: {len(patches)} patches apply in order")
    print(f"{good} passed")
    return 1 if bad else 0


def files(name: str) -> int:
    by_file: dict[str, list[str]] = {}
    for patch in patches_of(name):
        for path in touched(patch):
            by_file.setdefault(path, []).append(patch.name)
    for path, those in sorted(by_file.items(), key=lambda item: (-len(item[1]), item[0])):
        print(f"{path}: {', '.join(those)}")
    return 0


def save(name: str, new: str) -> int:
    source = Source(name)
    if not source.present():
        sys.exit(f"{name}: source not fetched")
    target = HERE / "recipe" / name / f"{new.removesuffix('.patch')}.patch"
    if target.exists():
        sys.exit(f"{target.relative_to(HERE)} is there already: give another name")
    later = [p.name for p in patches_of(name) if p.name > target.name]
    if later:
        sys.exit(f"{target.name} would come before {', '.join(later)} and they were made without it: name it so it sorts last")
    edited, place = beyond(source)
    if not edited:
        print(f"{name}: nothing edited beyond the patches")
        return 0
    text = ""
    for path in edited:
        before = place / path
        after = source.root / path
        if b"\0" in (after.read_bytes() if after.is_file() else b"") or b"\0" in (before.read_bytes() if before.is_file() else b""):
            sys.exit(f"{path} is not text: not something to keep as a patch")
        labels = ["--label", f"a/{path}" if before.is_file() else "/dev/null", "--label", f"b/{path}" if after.is_file() else "/dev/null"]
        made = subprocess.run(["diff", "-u", *labels, str(before) if before.is_file() else "/dev/null", str(after) if after.is_file() else "/dev/null"], capture_output=True)
        text += made.stdout.decode()
    target.write_text(text)
    print(f"{target.relative_to(HERE)}: {len(edited)} files")
    left, _ = beyond(source)
    if left:
        sys.exit(f"after it, still beyond the patches: {', '.join(left)}")
    print("checked: the source is now what the revision and the patches make. Add its row to docs/redox/README.md.")
    return 0


def compare_upstream(name: str, revision: str | None) -> dict:
    """Our patches of NAME tried on Redox's newest revision (or REVISION), without changing anything of
    ours: what changed, and for each patch "applies", "in-redox", "does-not-apply", "not-tried" (after one
    on the same files that does not apply) or "submodule"."""
    source = Source(name)
    if not source.present():
        sys.exit(f"{name}: source not fetched")
    recipe = (source.recipe / "recipe.toml").read_text()
    branch = re.search(r'(?m)^branch = "(.*)"', recipe)
    wanted = revision or (branch.group(1) if branch else "HEAD")
    fetched = git(source.root, "fetch", "--depth", "50", "origin", wanted, check=False)
    if fetched.returncode != 0:
        sys.exit(f"could not fetch {wanted}: {fetched.stderr.decode().strip()}")
    new = git(source.root, "rev-parse", "FETCH_HEAD").stdout.decode().strip()
    ours = (HERE / "recipe" / name / "rev").read_text().strip()
    found = {"name": name, "wanted": wanted, "ours": ours, "new": new, "commits": 0, "moved": [], "inside": [], "patches": []}
    if new == ours:
        return found
    found["commits"] = len(git(source.root, "log", "--oneline", f"{ours}..{new}", check=False).stdout.decode().splitlines())
    patches = patches_of(name)
    all_files = sorted({path for patch in patches for path in touched(patch)})
    inside = [path for path in all_files if source.repo_of(path)[0] != source.root]
    found["inside"] = inside
    found["moved"] = [path for path in all_files if path not in inside and source.at(path, ours) != source.at(path, new)]
    place = Path(tempfile.mkdtemp(prefix=f"patches-{name}-new-"))
    for path in all_files:
        content = source.at(path, new)
        if content is not None and path not in inside:
            (place / path).parent.mkdir(parents=True, exist_ok=True)
            (place / path).write_bytes(content)
    stuck: set[str] = set()
    for patch in patches:
        if any(path in inside for path in touched(patch)):
            found["patches"].append((patch.name, "submodule", ""))
            continue
        if stuck & set(touched(patch)):
            # Its files are not as it expects: an earlier patch of ours on them did not apply.
            found["patches"].append((patch.name, "not-tried", ", ".join(sorted(stuck & set(touched(patch))))))
            stuck |= set(touched(patch))
            continue
        applied = subprocess.run(["git", "apply", "--whitespace=nowarn", str(patch)], cwd=place, capture_output=True)
        if applied.returncode == 0:
            found["patches"].append((patch.name, "applies", ""))
        elif subprocess.run(["git", "apply", "-R", "--check", str(patch)], cwd=place, capture_output=True).returncode == 0:
            found["patches"].append((patch.name, "in-redox", ""))
        else:
            stuck |= set(touched(patch))
            found["patches"].append((patch.name, "does-not-apply", "\n".join(applied.stderr.decode().strip().splitlines()[:4])))
    return found


def upstream(name: str, revision: str | None) -> int:
    found = compare_upstream(name, revision)
    new, ours = found["new"], found["ours"]
    print(f"{name}: ours {ours[:10]}, Redox's {found['wanted']} now {new[:10]}")
    if new == ours:
        print("  the same: nothing to do")
        return 0
    if found["commits"]:
        print(f"  {found['commits']} commits since ours (of the last 50 fetched)")
    if found["inside"]:
        print(f"  in submodules, not tried here: {', '.join(found['inside'])}")
    if found["moved"]:
        print("  files of ours that Redox changed since:")
        for path in found["moved"]:
            print(f"    {path}")
    bad = 0
    for patch, verdict, detail in found["patches"]:
        if verdict == "submodule":
            print(f"  {patch}: touches a submodule, not tried")
        elif verdict == "not-tried":
            bad += 1
            print(f"  {patch}: not tried, after one on the same files that does not apply ({detail})")
        elif verdict == "applies":
            print(f"  {patch}: applies")
        elif verdict == "in-redox":
            print(f"  {patch}: already in Redox's (the same change, or one that reads the same)")
        else:
            bad += 1
            print(f"  {patch}: does not apply\n    " + "\n    ".join(detail.splitlines()))
    total = len(found["patches"])
    print(f"  {total - bad} of {total} apply, or are in it already, on {new[:10]}")
    return 1 if bad else 0


def main() -> int:
    args = sys.argv[1:]
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    command, rest = args[0], args[1:]
    known = packages()
    for name in rest[:1] if command in ("files", "save", "upstream") else rest:
        if name not in known:
            sys.exit(f"{name}: not one of ours ({', '.join(known)})")
    if command == "status":
        return status(rest or known)
    if command == "check":
        return check(rest or known)
    if command == "files" and len(rest) == 1:
        return files(rest[0])
    if command == "save" and len(rest) == 2:
        return save(rest[0], rest[1])
    if command == "upstream" and len(rest) in (1, 2):
        return upstream(rest[0], rest[1] if len(rest) == 2 else None)
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main())
