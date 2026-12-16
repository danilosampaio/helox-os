#!/usr/bin/env python3
"""helox-update against a system made of a few files in a folder, with a package server and a pkg that are
only pretended: which packages it asks for, what it says of them, and what becomes of the files no package has.
No VM: the paths in a copy of the program are moved into the folder. Ends with 0 when all passed."""
import json, os, pathlib, shutil, subprocess, sys, tempfile

PROGRAM = pathlib.Path(__file__).resolve().parent.parent / "recipe/webdesk/helox-update"
# What the real pkg does as far as this program can see: the packages named get the hash the server has,
# unless it breaks off, which it does without saying so in its status.
PKG = '''#!/usr/bin/env python3
import os, pathlib, re, sys
root = pathlib.Path(os.environ["ROOT"])
names = [a for a in sys.argv[1:] if not a.startswith("-")][1:]
(root / "asked").open("a").write(" ".join(sys.argv[1:]) + "\\n")
if (root / "pkg-breaks").exists():
    sys.exit(0)
offered = dict(re.findall(r'"?([\\w.-]+)"? = "([0-9a-f]+)"', (root / "server/x86_64-unknown-redox/repo.toml").read_text()))
state = root / "etc/pkg/packages.toml"
has = dict(re.findall(r'\\[installed\\."?([^"\\]]+)"?\\]\\nblake3 = "(\\w+)"', state.read_text()))
has |= {name: offered[name] for name in names}
state.write_text("".join(f'[installed.{chr(34) + n + chr(34) if "." in n else n}]\\nblake3 = "{h}"\\n\\n' for n, h in has.items()))
for path in (root / "comes").rglob("*"):
    if path.is_file():
        to = root / path.relative_to(root / "comes")
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(path.read_bytes())
'''
CURL = '#!/usr/bin/env bash\nfor last; do :; done\nexec cp "$ROOT/server/${last#*/pkg/}" "$(while [ "$1" != -o ]; do shift; done; echo "$2")"\n'
failed, passed = [], []


def check(name, ok, seen=""):
    print(f"{name}: {'passed' if ok else 'FAILED ' + str(seen)}")
    (passed if ok else failed).append(name)


class System:
    def __init__(self):
        self.root = pathlib.Path(tempfile.mkdtemp(prefix="helox-updater-"))
        text = PROGRAM.read_text()
        for place in ("/etc/", "/usr/share/helox", "/usr/lib/boot", "/usr/bin/helox-update", "/var/lib/helox", "/tmp/helox-update", "/scheme/"):
            text = text.replace(place, f"{self.root}{place}")
        text = text.replace("\nroot=\n", f"\nroot={self.root}\n")
        text = text.replace('"$(id -u)" = 0', "0 = 0")
        self.write("/usr/bin/helox-update", text, 0o755)
        self.write("/bin/pkg", PKG, 0o755)
        self.write("/bin/curl", CURL, 0o755)
        self.write("/scheme/sys/env", "DISK_LIVE_SIZE=0\n")
        self.write("/etc/pkg.d/10_helox", "https://helox-os.dev/pkg\n")
        self.write("/usr/lib/boot/bootloader.efi", "loader 1")
        self.write("/etc/helox-release", 'version = "v1"\n')
        self.installed(kernel="aa", base="aa", nano="77")
        self.serve("v1", dict(kernel="aa", base="aa"), "base kernel")

    def write(self, path, text, mode=0o644):
        file = self.root / path.lstrip("/")
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        file.chmod(mode)

    def read(self, path):
        file = self.root / path.lstrip("/")
        return file.read_text() if file.exists() else None

    def installed(self, **packages):
        self.write("/etc/pkg/packages.toml", "".join(f'[installed.{n}]\nblake3 = "{h}"\n\n' for n, h in packages.items()))

    def serve(self, version, packages, names):
        listed = "" if names is None else f'packages = "{names}"\n'
        self.write("/server/helox-release.toml", f'version = "{version}"\nbuilt = "today"\n{listed}')
        self.write("/server/x86_64-unknown-redox/repo.toml", "[packages]\n" + "".join(f'"{n}" = "{h}"\n' for n, h in packages.items()))

    def run(self, *args):
        env = dict(os.environ, ROOT=str(self.root), PATH=f"{self.root}/bin:{os.environ['PATH']}")
        done = subprocess.run([str(self.root / "usr/bin/helox-update"), *args], env=env, capture_output=True, text=True)
        return done.returncode, done.stdout + done.stderr

    def look(self):
        return json.loads(self.run("check", "--json")[1])


s = System()
s.run("settle")
seen = s.look()
check("nothing new is told as such", seen["packages"] == [] and seen["added"] == [] and seen["current"] == "v1", seen)

# A release that changes one package, brings another, and has one more that only its build needed.
s.serve("v2", {"kernel": "bb", "base": "aa", "fresh": "cc", "kernel.dev": "dd"}, "base fresh kernel")
seen = s.look()
check("what changes and what comes in", seen["packages"] == ["kernel"] and seen["added"] == ["fresh"], seen)
s.write("/comes/usr/lib/boot/bootloader.efi", "loader 2")
code, out = s.run("apply")
check("both are installed at once", code == 0 and s.read("/asked") == "install --yes kernel fresh\n", out)
check("the release is written down", 'version = "v2"' in s.read("/etc/helox-release"), out)
check("a newer boot loader is told of", "loader: " in out, out)
seen = s.look()
check("then there is nothing left", seen["packages"] == [] and seen["added"] == [], seen)

# The new one is taken out by whoever uses the system: it does not come back, while the next new one does.
s.installed(kernel="bb", base="aa", nano="77")
s.serve("v3", dict(kernel="bb", base="ee", fresh="cc", other="11"), "base fresh kernel other")
seen = s.look()
check("what was taken out stays out", seen["packages"] == ["base"] and seen["added"] == ["other"], seen)

# pkg breaks off, and its status does not say so.
s.write("/pkg-breaks", "")
code, out = s.run("apply")
check("a failed update is told as one", code != 0 and 'version = "v2"' in s.read("/etc/helox-release") and "base" in out, out)
(s.root / "pkg-breaks").unlink()
code, out = s.run("apply")
check("and can be done again", code == 0 and 'version = "v3"' in s.read("/etc/helox-release"), out)
check("no word of a boot loader that is the same", "loader: " not in out, out)

# A release with the same packages moves the version and nothing else.
s.serve("v4", dict(kernel="bb", base="ee", fresh="cc", other="11"), "base fresh kernel other")
code, out = s.run("apply")
check("the same packages in a newer release", code == 0 and 'version = "v4"' in s.read("/etc/helox-release"), out)

# The files that no package has. First on a system from before them, where nothing is known of what is there.
s = System()
s.write("/etc/pkg.d/10_helox", "https://helox-os.vercel.app/pkg/testing\n")
s.write("/etc/inputrc", "old")
s.write("/etc/same", "same")
for path, text in {"/etc/inputrc": "one", "/etc/same": "same", "/usr/lib/init.d/15_net": "one"}.items():
    s.write("/usr/share/helox/system" + path, text)
code, out = s.run("settle")
check("files are put in place", (s.read("/etc/inputrc"), s.read("/usr/lib/init.d/15_net")) == ("one", "one"), out)
check("what was there is kept", s.read("/var/lib/helox/replaced/etc/inputrc") == "old" and s.read("/var/lib/helox/replaced/etc/same") is None, out)
check("the server's older address is changed, its channel not", s.read("/etc/pkg.d/10_helox") == "https://helox-os.dev/pkg/testing\n", s.read("/etc/pkg.d/10_helox"))
check("nothing is left half done", not list(s.root.rglob("*.helox-new")), out)
check("a second time there is nothing to do", s.run("settle") == (0, ""), out)

# Changed by whoever uses the system: left alone, until a release brings another.
s.write("/etc/inputrc", "mine")
s.run("settle")
check("a file changed here is left alone", s.read("/etc/inputrc") == "mine")
s.write("/usr/share/helox/system/etc/inputrc", "two")
s.write("/usr/share/helox/system/usr/lib/init.d/15_net", "two")
s.run("settle")
check("a newer one takes its place, and it is kept", (s.read("/etc/inputrc"), s.read("/var/lib/helox/replaced/etc/inputrc")) == ("two", "mine"))
check("one nobody changed is simply replaced", s.read("/usr/lib/init.d/15_net") == "two" and s.read("/var/lib/helox/replaced/usr/lib/init.d/15_net") is None)

# Started from the stick: nothing is touched.
s = System()
s.write("/scheme/sys/env", "DISK_LIVE_SIZE=ff\n")
s.write("/usr/share/helox/system/etc/inputrc", "one")
s.run("settle")
check("a system on the stick is left as it is", s.read("/etc/inputrc") is None and s.look() == {"live": True})

for folder in pathlib.Path(tempfile.gettempdir()).glob("helox-updater-*"):
    shutil.rmtree(folder, ignore_errors=True)
print(f"{len(passed)} passed")
sys.exit(1 if failed else 0)
