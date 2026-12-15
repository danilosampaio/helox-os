#!/usr/bin/env python3
"""What moving Helox to Redox's newest would take, read from Redox's package server without changing anything:

    ./upgrade.py check          says it
    ./upgrade.py plan [FILE]    and writes it down as the plan of the next release (releases/next.toml)

Helox is built from three things of Redox's, and each moves on its own:
  - the prebuilt packages, taken as they are and pinned in config/prebuilt-packages.lock: for each, whether
    the server has a newer build, and when it was made;
  - the packages Helox patches (recipe/*/rev): each is built from the revision Redox's own newest build of
    it came from (the server says which), and our patches are tried on that revision (patches.py); a patch
    that no longer applies is recipe work, one that Redox now has can go;
  - the build system (redox/), at the commit in the lock's header, against Redox's newest.

The plan is what a release made from Redox's newest would be: which packages change, the new revision of
each patched package and what becomes of each of its patches, and whether recipe/ needs work first.
Moving is then done by hand, with the skill helox-upgrade.
"""
import datetime, json, re, subprocess, sys, tomllib, urllib.request
from pathlib import Path

import patches as ours

HERE = Path(__file__).resolve().parent
LOCK = HERE / "config/prebuilt-packages.lock"
SERVER = "https://static.redox-os.org/pkg/x86_64-unknown-redox"
BUILD_SYSTEM = "https://gitlab.redox-os.org/redox-os/redox.git"


def fetch(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "helox-upgrade"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def server_toml(name: str) -> dict:
    return tomllib.loads(fetch(f"{SERVER}/{name}.toml").decode())


def pinned() -> tuple[str, dict[str, dict]]:
    """The build system's commit and the prebuilt packages, as the lock has them."""
    text = LOCK.read_text()
    commit = re.search(r"^# Redox build system at ([0-9a-f]{40})", text, re.M).group(1)
    packages = {}
    for line in text.splitlines():
        if line.startswith("#") or not line.strip():
            continue
        name, built, recipes, blake3, size = line.split("\t")
        packages[name] = {"built": built, "recipes": recipes, "blake3": blake3}
    return commit, packages


def look() -> dict:
    commit, locked = pinned()
    newest_commit = subprocess.run(["git", "ls-remote", BUILD_SYSTEM, "HEAD"], capture_output=True, text=True, check=True).stdout.split()[0]
    index = tomllib.loads(fetch(f"{SERVER}/repo.toml").decode())["packages"]

    prebuilt = {"updated": [], "gone": [], "same": 0}
    for name, mine in sorted(locked.items()):
        theirs = index.get(name)
        if theirs is None:
            prebuilt["gone"].append(name)
        elif theirs == mine["blake3"]:
            prebuilt["same"] += 1
        else:
            new = server_toml(name)
            prebuilt["updated"].append({"name": name, "built": mine["built"], "new_built": new["time_identifier"],
                                        "new_recipes": new["commit_identifier"], "new_blake3": theirs})

    patched = []
    for name in ours.packages():
        rev = (HERE / "recipe" / name / "rev").read_text().strip()
        if name not in index:
            patched.append({"name": name, "rev": rev, "new_rev": None, "note": "no package of this name on Redox's server"})
            continue
        new = server_toml(name)
        found = ours.compare_upstream(name, new["source_identifier"]) if new["source_identifier"] != rev else None
        patched.append({"name": name, "rev": rev, "new_rev": new["source_identifier"], "new_built": new["time_identifier"],
                        "found": found})
    return {"build_system": commit, "newest_build_system": newest_commit, "prebuilt": prebuilt, "patched": patched}


def recipe_work(package: dict) -> list[tuple[str, str]]:
    found = package.get("found")
    if not found:
        return []
    return [(patch, verdict) for patch, verdict, _ in found["patches"] if verdict in ("does-not-apply", "not-tried", "submodule")]


def report(seen: dict) -> int:
    same = seen["build_system"] == seen["newest_build_system"]
    print(f"build system: ours {seen['build_system'][:10]}, Redox's {seen['newest_build_system'][:10]}{' (the same)' if same else ''}")
    prebuilt = seen["prebuilt"]
    print(f"prebuilt packages: {prebuilt['same']} the same, {len(prebuilt['updated'])} newer on the server, {len(prebuilt['gone'])} no longer there")
    for package in prebuilt["updated"]:
        print(f"  {package['name']}: built {package['built'][:10]}, now {package['new_built'][:10]}")
    for name in prebuilt["gone"]:
        print(f"  {name}: no longer on the server")
    work = []
    print("patched packages:")
    for package in seen["patched"]:
        if package["new_rev"] is None:
            print(f"  {package['name']}: {package['note']}")
        elif package["new_rev"] == package["rev"]:
            print(f"  {package['name']}: Redox's build is from our revision {package['rev'][:10]}: nothing to move")
        else:
            found = package["found"]
            tally = {}
            for _, verdict, _ in found["patches"]:
                tally[verdict] = tally.get(verdict, 0) + 1
            print(f"  {package['name']}: {package['rev'][:10]} -> {package['new_rev'][:10]} (built {package['new_built'][:10]}, "
                  f"{found['commits']} commits), patches: " + ", ".join(f"{count} {verdict}" for verdict, count in sorted(tally.items())))
            for patch, verdict in recipe_work(package):
                print(f"    {patch}: {verdict}")
                work.append(package["name"])
    if work:
        print(f"recipe work first: {', '.join(sorted(set(work)))}")
    else:
        print("no recipe work: every patch applies on Redox's newest, or Redox has it")
    return 0


def toml_string(text: str) -> str:
    return json.dumps(text)


def plan(seen: dict, path: Path) -> None:
    today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    lines = [f"# The plan of the next Helox release, written by ./upgrade.py plan on {today}: what a release made",
             "# from Redox's newest would change. Moving is done by hand, with the skill helox-upgrade.", ""]
    lines += ["[build-system]", f"ours = {toml_string(seen['build_system'])}", f"newest = {toml_string(seen['newest_build_system'])}", ""]
    prebuilt = seen["prebuilt"]
    lines += ["# Redox's packages taken as they are (config/prebuilt-packages.lock).", "[prebuilt]",
              f"same = {prebuilt['same']}", f"gone = [{', '.join(toml_string(name) for name in prebuilt['gone'])}]", ""]
    for package in prebuilt["updated"]:
        lines += ["[[prebuilt.updated]]", f"name = {toml_string(package['name'])}", f"built = {toml_string(package['built'])}",
                  f"new-built = {toml_string(package['new_built'])}", f"new-recipes = {toml_string(package['new_recipes'])}",
                  f"new-blake3 = {toml_string(package['new_blake3'])}", ""]
    lines += ["# The packages Helox patches (recipe/NAME/rev and its patches)."]
    work = set()
    for package in seen["patched"]:
        lines += ["[[patched]]", f"name = {toml_string(package['name'])}", f"rev = {toml_string(package['rev'])}"]
        if package["new_rev"] is None:
            lines += [f"note = {toml_string(package['note'])}", ""]
            continue
        lines += [f"new-rev = {toml_string(package['new_rev'])}", f"new-built = {toml_string(package['new_built'])}"]
        found = package.get("found")
        if found:
            lines += [f"commits = {found['commits']}", f"files-redox-changed = [{', '.join(toml_string(path) for path in found['moved'])}]"]
            for patch, verdict, _ in found["patches"]:
                lines += ["[[patched.patches]]", f"name = {toml_string(patch)}", f"verdict = {toml_string(verdict)}"]
                if verdict in ("does-not-apply", "not-tried", "submodule"):
                    work.add(package["name"])
        lines += [""]
    lines += ["[verdict]", f"recipe-work = [{', '.join(toml_string(name) for name in sorted(work))}]",
              f"ready = {'false' if work else 'true'}", ""]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines))
    print(f"written: {path.relative_to(HERE) if path.is_relative_to(HERE) else path}")


def main() -> int:
    args = sys.argv[1:]
    if args[:1] == ["check"] and len(args) == 1:
        return report(look())
    if args[:1] == ["plan"] and len(args) <= 2:
        seen = look()
        report(seen)
        plan(seen, Path(args[1]).resolve() if len(args) == 2 else HERE / "releases/next.toml")
        return 0
    print(__doc__)
    return 0 if args[:1] in (["-h"], ["--help"]) else 2


if __name__ == "__main__":
    sys.exit(main())
