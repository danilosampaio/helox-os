#!/usr/bin/env python3
"""What a release build needs besides this repository, kept on GitHub as releases of their own (marked
pre-releases, so that none of them is ever "the latest"):

  packages-DAY          Redox's prebuilt packages and cross compiler of the day the image was pinned to
                        (helox-prebuilt-DAY.tar and its .lock; docs/redox/README.md tells the story)
  firefox-helox-KEY     Firefox as recipe/firefox-helox builds it (firefox-helox-KEY.tar.zst): an hour of
                        compiling and 29 GB, more than GitHub's machines give. KEY is the start of the
                        SHA-256 of the recipe and its mozconfig, so a changed recipe needs a new one.

    ./release-inputs.py status         which of the two this tree needs, and whether GitHub has them
    ./release-inputs.py firefox        packs the Firefox built here and puts it on GitHub, if not there yet
    ./release-inputs.py packages       puts the kept copy of the pinned packages on GitHub, if not there yet
    ./release-inputs.py fetch DIR      downloads both into DIR (the release workflow does this)
    ./release-inputs.py tests DIR      unpacks into DIR what the tests in a virtual machine need of them
                                       (vmtest/suite.py): the C compiler (gcc/) and the browser's large
                                       files (firefox/)

The token comes from GITHUB_TOKEN, else from git's credential helper for github.com.
"""
import hashlib, json, os, pathlib, re, subprocess, sys, tarfile, tempfile, urllib.error, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
LOCK = HERE / "config/prebuilt-packages.lock"
KEPT = HERE.parent / "helox-os-packages"
FIREFOX = HERE / "redox/recipes/wip/web/firefox-helox"


def repository():
    url = subprocess.run(["git", "-C", str(HERE), "remote", "get-url", "origin"], capture_output=True, text=True, check=True).stdout.strip()
    found = re.search(r"github\.com[:/]([^/]+/[^/]+?)(\.git)?$", url)
    if not found:
        sys.exit(f"origin is not on GitHub: {url}")
    return os.environ.get("GITHUB_REPOSITORY") or found.group(1)


def token():
    if os.environ.get("GITHUB_TOKEN"):
        return os.environ["GITHUB_TOKEN"]
    answer = subprocess.run(["git", "credential", "fill"], input="protocol=https\nhost=github.com\n\n", capture_output=True, text=True).stdout
    found = re.search(r"^password=(.+)$", answer, re.M)
    return found.group(1) if found else None


def call(method, url, body=None, data=None, length=None, kind="application/json", accept="application/vnd.github+json"):
    if not url.startswith("https://"):
        url = f"https://api.github.com/repos/{repository()}/{url}"
    request = urllib.request.Request(url, method=method, data=json.dumps(body).encode() if body is not None else data)
    request.add_header("Accept", accept)
    request.add_header("X-GitHub-Api-Version", "2022-11-28")
    secret = token()
    if secret:
        # Not passed on when GitHub sends a download elsewhere: the storage it sends to refuses it.
        request.add_unredirected_header("Authorization", f"Bearer {secret}")
    if body is not None or data is not None:
        request.add_header("Content-Type", kind)
    if length is not None:
        request.add_header("Content-Length", str(length))
    try:
        return urllib.request.urlopen(request)
    except urllib.error.HTTPError as error:
        sys.exit(f"GitHub said {error.code} to {method} {url}: {error.read().decode(errors='replace')[:300]}")


def releases():
    found, page = [], 1
    while True:
        batch = json.load(call("GET", f"releases?per_page=100&page={page}"))
        found += batch
        if len(batch) < 100:
            return found
        page += 1


def lock_body(text):
    """The lock without its first line, which only says who wrote it."""
    return "\n".join(line for line in text.splitlines()[1:] if line.strip())


def firefox_key():
    recipe = HERE / "recipe/firefox-helox"
    files = [recipe / "recipe.toml", recipe / "mozconfig", *sorted(recipe.glob("*.patch"))]
    return hashlib.sha256(b"".join(file.read_bytes() for file in files)).hexdigest()[:12]


def asset_text(asset):
    return call("GET", asset["url"], accept="application/octet-stream").read().decode()


def packages_release(published):
    """The packages-DAY release whose list is the one in config/, if there is one."""
    wanted = lock_body(LOCK.read_text())
    for release in published:
        if not release["tag_name"].startswith("packages-"):
            continue
        for asset in release["assets"]:
            if asset["name"].endswith(".lock") and lock_body(asset_text(asset)) == wanted:
                return release
    return None


def firefox_release(published):
    name = f"firefox-helox-{firefox_key()}"
    for release in published:
        if release["tag_name"] == name and any(asset["name"] == f"{name}.tar.zst" for asset in release["assets"]):
            return release
    return None


def publish(tag, title, notes, files):
    """Puts FILES on the pre-release TAG, made if it is not there yet. A file that a broken upload left half
    there is sent again, and an upload that breaks is tried again, up to three times."""
    release = next((item for item in releases() if item["tag_name"] == tag), None)
    if release is None:
        # A tag that is on GitHub already stays where it is; a new one is made on main as GitHub has it.
        release = json.load(call("POST", "releases", {"tag_name": tag, "target_commitish": "main", "name": title, "body": notes,
                                                      "prerelease": True, "make_latest": "false"}))
    for path in files:
        size = path.stat().st_size
        for attempt in range(3):
            there = next((asset for asset in json.load(call("GET", f"releases/{release['id']}/assets?per_page=100")) if asset["name"] == path.name), None)
            if there and there["state"] == "uploaded" and there["size"] == size:
                break
            if there:
                call("DELETE", there["url"])
            print(f"uploading {path.name} ({size // (1 << 20)} MiB)")
            try:
                with path.open("rb") as content:
                    call("POST", release["upload_url"].split("{")[0] + f"?name={path.name}", data=content, length=size, kind="application/octet-stream")
                break
            except (OSError, urllib.error.URLError) as error:
                print(f"  broke off ({error}); again")
        else:
            sys.exit(f"{path.name}: three uploads broke off")
    print(f"published {tag}: {release['html_url']}")


def status():
    published = releases()
    found = packages_release(published)
    print(f"pinned packages (config/prebuilt-packages.lock): {found['tag_name'] if found else 'NOT on GitHub: ./release-inputs.py packages'}")
    found = firefox_release(published)
    print(f"Firefox (recipe/firefox-helox, {firefox_key()}): {found['tag_name'] if found else 'NOT on GitHub: ./release-inputs.py firefox'}")


def firefox():
    key = firefox_key()
    name = f"firefox-helox-{key}"
    if firefox_release(releases()):
        print(f"{name} is on GitHub already")
        return
    built = FIREFOX / "target/x86_64-unknown-redox"
    for file in [path.name for path in (HERE / "recipe/firefox-helox").iterdir()]:
        if (FIREFOX / file).read_bytes() != (HERE / "recipe/firefox-helox" / file).read_bytes():
            sys.exit(f"the Firefox built here is not from this recipe/firefox-helox ({file} differs): run ./build-image.sh first")
    if not (built / "stage.pkgar").is_file() or (built / "stage.pkgar").stat().st_mtime < (FIREFOX / "recipe.toml").stat().st_mtime:
        sys.exit("Firefox has not been built since its recipe last changed: run ./build-image.sh first")
    with tempfile.TemporaryDirectory() as scratch:
        packed = pathlib.Path(scratch) / f"{name}.tar.zst"
        subprocess.run(f'tar -C "{built / "stage"}" --owner=0 --group=0 --numeric-owner -cf - . | zstd -q -19 -T0 -o "{packed}"', shell=True, check=True)
        notes = (f"Firefox as `recipe/firefox-helox` builds it (its files: {key}), for the release workflow, which "
                 "cannot compile it. Not an image: the images are in the releases named for their day.")
        publish(name, f"Firefox for Helox, recipe {key}", notes, [packed])


def packages():
    published = releases()
    found = packages_release(published)
    if found:
        print(f"the pinned packages are on GitHub already: {found['tag_name']}")
        return
    wanted = lock_body(LOCK.read_text())
    for lock in sorted(KEPT.glob("helox-prebuilt-*.lock")):
        if lock_body(lock.read_text()) == wanted:
            day = lock.stem.removeprefix("helox-prebuilt-")
            notes = (f"Redox's prebuilt packages and cross compiler that the images are built with since {day}, for "
                     "the release workflow (docs/redox/README.md). Not an image: the images are in the releases named for their day.")
            publish(f"packages-{day}", f"Prebuilt Redox packages of {day}", notes, [lock, lock.with_suffix(".tar")])
            return
    sys.exit(f"no kept copy in {KEPT} has the list in config/prebuilt-packages.lock: keep one first (docs/redox/README.md says how)")


def fetch(folder):
    folder = pathlib.Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    published = releases()
    wanted = [(packages_release(published), ".tar", "the pinned packages: ./release-inputs.py packages"),
              (firefox_release(published), ".tar.zst", "Firefox: ./release-inputs.py firefox")]
    for release, ending, missing in wanted:
        if not release:
            sys.exit(f"not on GitHub: {missing}")
        for asset in release["assets"]:
            if not asset["name"].endswith(ending):
                continue
            print(f"downloading {asset['name']} ({asset['size'] // (1 << 20)} MiB) from {release['tag_name']}")
            with call("GET", asset["url"], accept="application/octet-stream") as source, (folder / asset["name"]).open("wb") as target:
                while chunk := source.read(1 << 20):
                    target.write(chunk)


def tests(folder):
    folder = pathlib.Path(folder)
    for name in ("gcc", "firefox"):
        (folder / name).mkdir(parents=True, exist_ok=True)
    published = releases()
    found = packages_release(published), firefox_release(published)
    if not all(found):
        sys.exit("not on GitHub: ./release-inputs.py status says which")
    # Both are read as they come, and only what is wanted of them is kept: they are 1.1 GB.
    asset = next(asset for asset in found[0]["assets"] if asset["name"].endswith(".tar"))
    with call("GET", asset["url"], accept="application/octet-stream") as source, tarfile.open(fileobj=source, mode="r|") as packed:
        for member in packed:
            if member.name.endswith("/gcc-install.tar.gz"):
                subprocess.run(["tar", "-xz", "-C", str(folder / "gcc")], input=packed.extractfile(member).read(), check=True)
                break
        else:
            sys.exit(f"no compiler in {asset['name']}")
    asset = next(asset for asset in found[1]["assets"] if asset["name"].endswith(".tar.zst"))
    with call("GET", asset["url"], accept="application/octet-stream") as source:
        unpack = subprocess.Popen(["tar", "--zstd", "-x", "-C", str(folder / "firefox"), "--strip-components=4", "./usr/lib/firefox/libxul.so", "./usr/lib/firefox/omni.ja"], stdin=subprocess.PIPE)
        while chunk := source.read(1 << 20):
            unpack.stdin.write(chunk)
        unpack.stdin.close()
        if unpack.wait():
            sys.exit(f"{asset['name']} could not be unpacked")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["status"]: status()
        case ["firefox"]: firefox()
        case ["packages"]: packages()
        case ["fetch", folder]: fetch(folder)
        case ["tests", folder]: tests(folder)
        case _: sys.exit(__doc__)
