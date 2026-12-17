#!/usr/bin/env python3
"""The tests that need Helox itself running: a VM shaped like the PC (vmtest/live/start.sh) started from a
live image, the programs in vmtest/*.c built with Redox's compiler and fetched into it over the network,
and each check said as a line, "ok" or "FAILED" with what was seen. Ends with 0 when all passed.

    vmtest/suite.py IMAGE.iso [--disk harddrive.img [--cuts N]] [--logs FOLDER]

With --logs, what the system said and the last picture taken of its screen are kept there.

What it covers, and the change each check stands guard over (docs/redox-pitfalls/ tells the stories):
  network      the host is reached and files are fetched from it (the e1000 driver, the network stack)
  fslocks      locks that die with their program, EAGAIN, fsync on a folder (relibc and redoxfs, SQLite)
  portleak     a TCP port is free again once its program closed it (the network stack's port leak)
  udp ports    a UDP port the system chose is given back, and no other is taken for it (the network stack; a
               cable put back got no address, since DHCP's port was taken by a name lookup)
  signals      a signal that means nothing to the network card's driver does not end it (the library every driver
               waits with: an interrupted wait was taken for a failure, and the network was gone)
  forktest     a waiting thread is still woken after a fork (relibc's futexes after fork)
  jointest     a thread's end always wakes whoever joins it (relibc)
  timedwait    a timed wait on a condition variable ends on time (relibc's timed-wait defect)
  call_once    C++'s std::call_once inside another, with threads waiting for the outer one (relibc's
               pthread_once; without the change WebKit stopped for ever at one start in twenty)
  tls dlopen   thread-local storage of libraries opened with dlopen, in old and new threads (relibc)
  condvar      a timed wait on a condition variable set to the monotonic clock (relibc)
  small stack  a thread with a stack smaller than relibc's minimum, as Rust's std asks (relibc)
  fork locks   forks while other threads open, close and allocate: no child or thread stuck (relibc)
  mapped stale what a mapped file shows after it changed or was deleted, and reads at its end (redoxfs)
  lookups      many names looked up at once, from several threads, through the network's name server
  kept pages   whatever is done to a file, who maps or reads it gets what it holds now, with the pages of
               files used lately kept in memory (redoxfs); on the live system and, after `install`, on the
               NVMe disk, where every byte also goes through the driver's large transfers (nvmed)
  clipboard    a text longer than one read comes back from Orbital's clipboard whole, and ends (Orbital)
  files        2000 files written and read back, and the file system's queue tally is logged (redoxfs)
  sign-in      the sign-in page is up, signing in brings the desktop and its dock, with the installer's
               icon (the whole session)
  install      installing beside another system's partition, on a machine whose firmware guards its
               variables: the entry is made and the next start is Helox from the disk, with the stick still
               in; the other partition is as it was (the installer, the kernel's efivar, the boot loader)
  read whole   the browser's large files, read from that disk, are byte for byte what was built
  power cut    with --disk: an installed system's disk, cut off three times (or N) while it writes; after each
               cut the disk is opened on this machine and every file checked (redoxfs group commit)
"""
import hashlib, os, random, re, shutil, socket, subprocess, sys, tempfile, threading, time
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
# Elsewhere than on the machine the image was built on (.github/workflows/suite.yml), the folders of Redox's compiler
# and of the browser that is in the image are told.
CC = Path(os.environ.get("REDOX_GCC", ROOT / "redox/prefix/x86_64-unknown-redox/sysroot")) / "bin/x86_64-unknown-redox-gcc"
FIREFOX = [Path(os.environ["FIREFOX_LIB"])] if "FIREFOX_LIB" in os.environ else sorted((ROOT / "redox/recipes/wip/web/firefox-helox/target").glob("*/stage/usr/lib/firefox"))
FSTOOL = ROOT / "redox/build/fstools/bin/redoxfs"
PROGRAMS = ["fslocks", "portleak", "udp-ports", "futex-after-fork", "thread-join-storm", "timedwait", "keptpages",
            "tls-after-dlopen", "condvar-clock", "small-thread-stack", "fork-held-locks", "mapped-stale", "name-lookups"]
# Two libraries with thread-local storage, opened by tls-after-dlopen, built from one source twice.
LIBRARIES = {"libtlsa.so": ("a", "0x1111"), "libtlsb.so": ("b", "0x2222")}
CXX_PROGRAMS = ["callonce"]
# The file system's tally, which may also come in the middle of a line a program is writing (it split "lost: 0"
# in two): taken out with its end of line, so that the two halves are one line again.
TALLY = re.compile(r"redoxfs: in the last [^\n]*(\n|$)")
NOISE = re.compile(r"^(.*removing handle|inputd|.*[gs]etsockopt)")

results = []

def said(name, ok, seen=""):
    results.append(ok)
    print(f"{name:<12} {'ok' if ok else 'FAILED'}" + ("" if ok or not seen else "\n" + "\n".join("    " + line for line in seen.strip().splitlines()[-25:])), flush=True)


def type_in(rig, text):
    """Text to the serial line. QEMU drops what a client sends if it hangs up at once: it stays a moment."""
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(str(Path(rig) / "serial.sock"))
        s.sendall(text.encode())
        time.sleep(1)


class Serial:
    """The VM's serial line, where a root shell runs: a command in, what it printed out."""

    def __init__(self, rig):
        self.rig, self.count = Path(rig), 0

    def log(self):
        return (self.rig / "serial.log").read_bytes().replace(b"\0", b"").decode("utf-8", "replace")

    def run(self, command, limit=120):
        self.count += 1
        before = len(self.log())
        # The mark is written so that the echo of the command line itself does not contain it. (Nor should a
        # word a check looks for: the echo is not always the first line, a report of the system's may be.)
        # The line now and then says a letter twice ("END-10" came as "END-100", and a check that had passed was
        # waited for in vain): each command is a large letter and a small one, which may come more than once.
        tens, ones = chr(65 + self.count // 10), chr(97 + self.count % 10)
        line = f'{command} 2>&1; echo "SUITE""-END-{tens}{ones} $?"\n'
        type_in(self.rig, line)
        mark = re.compile("".join(f"{letter}+" for letter in f"SUITE-END-{tens}{ones} ") + r"(\d+)")
        end = time.time() + limit
        while time.time() < end:
            after = self.log()[before:]
            found = mark.search(after)
            if found:
                text = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]|\x1b\][^\x07]*\x07", "", after[: found.start()])
                text = TALLY.sub("", text)
                lines = [l.rstrip("\r") for l in text.splitlines()[1:] if not NOISE.match(l)]
                return int(found.group(1)), "\n".join(lines)
            time.sleep(0.5)
        return None, "no answer in %d s:\n%s" % (limit, self.log()[before:][-2000:])


def build(into):
    for name in PROGRAMS:
        subprocess.run([str(CC), "-O1", "-w", "-o", str(into / name), str(HERE / f"{name}.c"), "-lpthread"], check=True)
    for name in CXX_PROGRAMS:
        subprocess.run([str(CC).replace("-gcc", "-g++"), "-O1", "-w", "-o", str(into / name), str(HERE / f"{name}.cpp"), "-lpthread"], check=True)
    for library, (name, magic) in LIBRARIES.items():
        subprocess.run([str(CC), "-O1", "-w", "-shared", "-fPIC", f"-DNAME={name}", f"-DMAGIC={magic}", "-o", str(into / library), str(HERE / "tls-after-dlopen-lib.c")], check=True)


def serve(folder):
    class Quiet(SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=str(folder)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


# A machine's disk: an EFI partition, another system's partition, and free space; in sectors.
PC_EFI, PC_OTHER, PC_SECTORS = (2048, 200 * 2048), (201 * 2048, 100 * 2048), 8 * 1024 * 2048
PC_FREE = f"{301 * 2048}:{7 * 1024 * 2048}"


def digest(path, first, sectors):
    with open(path, "rb") as file:
        file.seek(first * 512)
        return hashlib.sha256(file.read(sectors * 512)).hexdigest()


def make_pc(path):
    """Makes that disk in a file; answers with the digest of the other system's partition."""
    with open(path, "wb") as file:
        file.truncate(PC_SECTORS * 512)
    table = f'label: gpt\nstart={PC_EFI[0]},size={PC_EFI[1]},type=uefi\nstart={PC_OTHER[0]},size={PC_OTHER[1]},type=linux,name="other"\n'
    subprocess.run(["sfdisk", "-q", str(path)], input=table.encode(), check=True)
    subprocess.run(["mkfs.vfat", "-F", "32", "-s", "1", f"--offset={PC_EFI[0]}", str(path), str(PC_EFI[1] // 2)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    with open(path, "r+b") as file:
        file.seek(PC_OTHER[0] * 512)
        file.write(random.randbytes(PC_OTHER[1] * 512))
    return digest(path, *PC_OTHER)


def live(image, rig, port):
    pc = rig.parent / "pc.img"
    other = make_pc(pc)
    env = dict(os.environ, RIG=str(rig), FIRMWARE="smm", EXTRA=f"-drive file={pc},format=raw,if=none,id=pc -device nvme,drive=pc,serial=pc1,bootindex=5")
    subprocess.run([str(HERE / "live/start.sh"), image], env=env, check=True, stdout=subprocess.DEVNULL)
    serial = Serial(rig)
    if "helox-report: end" not in serial.log():
        said("boot", False, serial.log()[-3000:])
        return
    said("boot", True)

    status, out = serial.run(f"mkdir -p /tmp/t && cd /tmp/t && for p in {' '.join(PROGRAMS + CXX_PROGRAMS + list(LIBRARIES))}; do curl -sS -f -o $p http://10.0.2.2:{port}/$p && chmod +x $p || echo MIS''SING $p; done; ls /tmp/t | wc -l", 120)
    said("network", status == 0 and "MISSING" not in out and out.strip().endswith(str(len(PROGRAMS + CXX_PROGRAMS) + len(LIBRARIES))), out)

    status, out = serial.run("/tmp/t/fslocks /tmp", 60)
    said("fslocks", status == 0 and "BAD" not in out, out)
    status, out = serial.run("/tmp/t/portleak 47123", 60)
    said("portleak", status is not None and "BAD" not in out and out.count("ok") >= 3, out)
    status, out = serial.run("/tmp/t/udp-ports 17000", 120)
    said("udp ports", status == 0 and "BAD" not in out and out.count("ok") >= 2, out)
    status, out = serial.run("C=/scheme/orbital/clipboard; head -c 60000 /dev/urandom | base64 > /tmp/t/c; cat /tmp/t/c > $C; "
                             "od -v -c $C > /tmp/t/c1; od -v -c /tmp/t/c > /tmp/t/c2; cmp /tmp/t/c1 /tmp/t/c2 && printf t > $C "
                             "&& [ $(od -An -c $C) = t ]", 60)
    said("clipboard", status == 0, out)
    status, out = serial.run("P=$(ps | grep e1000d | tr -s ' ' | cut -d' ' -f1 | head -1); for s in CONT WINCH CHLD URG; do kill -s $s $P; sleep 1; done; "
                             f"curl -sS -f -m 20 -o /dev/null http://10.0.2.2:{port}/fslocks && kill -s CONT $P", 60)
    said("signals", status == 0, out)
    status, out = serial.run("/tmp/t/futex-after-fork 200", 120)
    said("forktest", status == 0 and "wake-ups lost: 0" in out, out)
    status, out = serial.run("/tmp/t/thread-join-storm 4 300", 120)
    said("jointest", status == 0 and "no join was lost" in out, out)
    status, out = serial.run("/tmp/t/timedwait", 60)
    worst = [float(x) for x in re.findall(r"longest round so far ([0-9.]+) ms", out)]
    said("timedwait", status == 0 and len(worst) == 8 and worst[-1] < 200, out)

    status, out = serial.run("/tmp/t/callonce 1000", 120)
    said("call_once", status == 0 and "none stuck" in out and "BAD" not in out, out)

    # What Firefox needed of relibc and redoxfs (docs/redox, the pages of each fix), one program each.
    status, out = serial.run("/tmp/t/tls-after-dlopen late", 60)
    said("tls dlopen", status == 0 and "PASS" in out, out)
    status, out = serial.run("/tmp/t/condvar-clock", 60)
    said("condvar", "PASS" in out, out)
    status, out = serial.run("/tmp/t/small-thread-stack", 60)
    said("small stack", "-> PASS" in out, out)
    status, out = serial.run("/tmp/t/fork-held-locks 10", 120)
    said("fork locks", "PASS" in out, out)
    status, out = serial.run("/tmp/t/mapped-stale /home/user", 120)
    said("mapped stale", "PASS" in out and "FAIL" not in out, out)
    status, out = serial.run("/tmp/t/name-lookups 2 4", 180)
    said("lookups", status == 0 and re.search(r"failed=0\b", out) is not None, out)

    status, out = serial.run("/tmp/t/keptpages /home/user 3000", 400)
    said("kept pages", status == 0 and "all as they should be" in out and "BAD" not in out, out)

    status, out = serial.run(
        'mkdir -p /home/user/suite && cd /home/user/suite && i=0; while [ $i -lt 2000 ]; do i=$((i+1)); printf "file %s of the suite" $i > f$i; done; '
        'bad=0; i=0; while [ $i -lt 2000 ]; do i=$((i+1)); [ "$(cat f$i)" = "file $i of the suite" ] || bad=$((bad+1)); done; echo "files bad: $bad"; cd /; rm -rf /home/user/suite', 600)
    tally = "transactions written to the disk" in serial.log()
    said("files", status == 0 and "files bad: 0" in out and tally, out + ("" if tally else "\nno line of the file system's queue tally in the log"))

    sys.path.insert(0, str(HERE / "live"))
    os.environ["RIG"] = str(rig)
    import qmp
    from PIL import Image

    def dock_icons():
        """The dock's icons, by where bright colour stands in its row (the floor under them is dark)."""
        picture = Image.open(qmp.shot("suite")).convert("RGB")
        hits = [x for x in range(560, 1360) if max(sum(picture.getpixel((x, y))) for y in range(1012, 1058, 2)) > 420]
        runs = []
        for x in hits:
            if runs and x - runs[-1][1] < 20:
                runs[-1][1] = x
            else:
                runs.append([x, x])
        return len([1 for a, b in runs if b - a > 8])

    status, before_ps = serial.run("ps", 20)
    greeter = status == 0 and re.search(r"^\s*\d+\s+1000\s+1000\s.*webdesk-view", before_ps, re.M) is not None
    before = dock_icons()
    qmp.key("ret"); time.sleep(2); qmp.key("ret"); time.sleep(45)
    status, after_ps = serial.run("ps", 20)
    desktop = re.search(r"^\s*\d+\s+1001\s+1001\s.*webdesk-view", after_ps, re.M) is not None
    after = dock_icons()
    # Seven apps of the desktop's own and, on a live image, the installer.
    said("sign-in", greeter and desktop and before == 0 and after == 8,
         f"sign-in page running as greeter: {greeter}; desktop running as user: {desktop}; dock icons: {before} before, {after} after (8 wanted)")

    status, out = serial.run("helox-install list", 60)
    disk = re.search(r'"path":"(/scheme/disk[^"]*nvme/\d+)"', out)
    status, out = serial.run(f"helox-install install --disk {disk.group(1) if disk else 'none'} --free {PC_FREE} | grep -v copy", 300)
    made = re.search(r"^entry Boot[0-9A-F]{4}\s+next\s+done$", out, re.M) is not None
    mark = len(serial.log())
    type_in(rig, "echo reset > /scheme/sys/kstop\n")
    started = False
    for _ in range(120):
        since = serial.log()[mark:]
        started = re.search(r'starting Boot[0-9A-F]{4} "Helox"', since) is not None and "redox login:" in since
        if started:
            break
        time.sleep(1)
    untouched = digest(pc, *PC_OTHER) == other
    said("install", made and started and untouched, f"{serial.log()[mark:][-1500:]}\n{out}\nentry made: {made}; Helox started from the disk: {started}; the other partition as it was: {untouched}")
    if started:
        for word in ("root", "password", "bash"):
            type_in(rig, word + "\n")
            time.sleep(2)
        status, out = serial.run(f"curl -sS -f -o /tmp/keptpages http://10.0.2.2:{port}/keptpages && chmod +x /tmp/keptpages && /tmp/keptpages /home/user 3000 2", 400)
        said("on the disk", status == 0 and "all as they should be" in out and "BAD" not in out, out)
        # The browser's large files, as they were copied to the disk, against those that were built. They
        # are compared there: the serial line now and then says a letter twice.
        built = [folder / name for folder in FIREFOX for name in ("libxul.so", "omni.ja") if (folder / name).exists()]
        ok, said_there = len(built) == 2, ""
        for path in built:
            status, out = serial.run(f'echo "{hashlib.sha256(path.read_bytes()).hexdigest()}  /usr/lib/firefox/{path.name}" | sha256sum -c --status', 120)
            ok, said_there = ok and status == 0, said_there + f"{path.name}: {status} {out}\n"
        said("read whole", ok, said_there)
    subprocess.run(["kill", (rig / "qemu.pid").read_text().strip()])


def power_cut(disk, rig, cuts):
    """Three cuts while files are written; the disk is then read here, with RedoxFS's own tool. The disk
    keeps writes in a volatile cache until it is told to flush (QEMU's writeback cache, which a kill
    throws away), as an NVMe drive does: what lasts is what the system made last."""
    env = dict(os.environ, RIG=str(rig), CACHE="writeback")
    mount = rig / "mnt"
    mount.mkdir(parents=True, exist_ok=True)
    known_bad = set()
    for round_ in range(1, cuts + 1):
        subprocess.run([str(HERE / "live/start-disk.sh"), disk], env=dict(env, KEEP="0" if round_ == 1 else "1"), check=True)
        serial = Serial(rig)
        for _ in range(120):
            if "redox login" in serial.log():
                break
            time.sleep(1)
        for word in ("root", "password", "bash"):
            type_in(rig, word + "\n")
            time.sleep(2)
        complaints = len(re.findall(r"INCORRECT HASH|WRONG NUMBER|failed to mount|kept in memory could not", serial.log()))
        type_in(rig, (f'mkdir -p /home/user/cut; cd /home/user/cut; i=$(ls | wc -l); (while true; do i=$((i+1)); w=r{round_}f$i; s=""; '
                       'for k in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do s="$s$w-"; done; printf "%s" "$s" > $w; done) > /dev/null 2>&1 &\n'))
        wait = 5 + random.randrange(8)
        time.sleep(wait)
        subprocess.run(["kill", "-9", (rig / "qemu.pid").read_text().strip()])
        time.sleep(2)
        raw = rig / "cut.img"
        subprocess.run(["qemu-img", "convert", "-O", "raw", str(rig / "disk.qcow2"), str(raw)], check=True)
        # The file system begins 0x200 blocks into the disk image, after its partition table and EFI partition.
        said_by_tool = rig / "fuse.log"
        fuse = subprocess.Popen([str(FSTOOL), str(raw), str(mount), "200"], stdout=said_by_tool.open("w"), stderr=subprocess.STDOUT)
        for _ in range(30):
            if os.path.ismount(mount):
                break
            time.sleep(1)
        if not os.path.ismount(mount):
            fuse.kill()
            said(f"power cut {round_}", False, "the file system could not be opened after the cut:\n" + said_by_tool.read_text())
            return
        folder = mount / "home/user/cut"
        names = sorted(os.listdir(folder)) if folder.is_dir() else []
        bad = [n for n in names if (folder / n).read_text(errors="replace") != (n + "-") * 20]
        subprocess.run(["fusermount3", "-u", str(mount)])
        fuse.wait()
        raw.unlink()
        # The file being written at the instant of the cut may be cut short (and stays so: nobody writes
        # it again); any other is a loss.
        newest = max((int(n.split("f")[1]) for n in names if n.startswith(f"r{round_}f")), default=0)
        lost = [n for n in bad if n != f"r{round_}f{newest}" and n not in known_bad]
        known_bad.update(bad)
        said(f"power cut {round_}", complaints == 0 and not lost and len(names) > 0,
             f"cut after {wait} s; {complaints} complaints at the start; {len(names)} files, bad: {bad[:8]}")


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    image = os.path.abspath(sys.argv[1])
    disk = os.path.abspath(sys.argv[sys.argv.index("--disk") + 1]) if "--disk" in sys.argv else None
    work = Path(tempfile.mkdtemp(prefix="helox-suite-"))
    try:
        programs = work / "programs"
        programs.mkdir()
        build(programs)
        live(image, work / "live", serve(programs))
        if disk:
            power_cut(disk, work / "disk", int(sys.argv[sys.argv.index("--cuts") + 1]) if "--cuts" in sys.argv else 3)
    finally:
        for rig in (work / "live", work / "disk"):
            if (rig / "qemu.pid").exists():
                subprocess.run(["kill", (rig / "qemu.pid").read_text().strip()], stderr=subprocess.DEVNULL)
        if (work / "disk/mnt").is_dir() and os.path.ismount(work / "disk/mnt"):
            subprocess.run(["fusermount3", "-u", str(work / "disk/mnt")])
        time.sleep(1)
        if "--logs" in sys.argv:
            logs = Path(sys.argv[sys.argv.index("--logs") + 1])
            logs.mkdir(parents=True, exist_ok=True)
            for kept in [*work.glob("*/serial.log"), *work.glob("*/*.png")]:
                shutil.copy(kept, logs / f"{kept.parent.name}-{kept.name}")
        shutil.rmtree(work, ignore_errors=True)
    print(f"{results.count(True)} of {len(results)} checks passed", flush=True)
    sys.exit(0 if results and all(results) else 1)


if __name__ == "__main__":
    main()
