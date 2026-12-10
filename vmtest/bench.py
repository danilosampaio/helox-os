#!/usr/bin/env python3
"""Measures a start of Helox, or of Redox as it comes, in the same virtual machine.

    RIG=folder bench.py helox|redox IMAGE

IMAGE is a hard-drive image (Helox: redox/build/x86_64/my-webdesk/harddrive.img; Redox: the desktop
image of its server). The machine: 4 processors, 4 GB, 1920x1080, the disk as NVMe. Prints one line of
JSON: seconds from power-on to the sign-in screen and from signing in to the desktop, memory in use at
both, the processor time all programs took in 30 seconds of a desktop left alone (percent of one
processor), and how much of the disk is in use.

"There" is the first moment from which the screen stays like the one seen at the end of the wait (less
than 3 in 100 points of a small copy differ by much): a desktop that moves a little counts as there.
For the sign-in screen the middle of the screen, where the name is asked for, must be there as well.
The screen is looked at twice a second, so the times are good to half a second.
Redox's boot loader waits at a list of screen sizes; Enter is pressed as soon as its text is on the
serial line. Helox gets a USB keyboard and pointer, as on a real machine; Redox as it comes gets the
PS/2 keyboard, its sign-in screen not always taking a key from the USB one in this machine.
"""
import json, os, re, subprocess, sys, time

from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "live"))
import qmp  # noqa: E402  (reads RIG)

kind, image = sys.argv[1], sys.argv[2]
rig = os.environ["RIG"]


def ser(line, wait=3, lines=40):
    return subprocess.run([os.path.join(HERE, "live", "ser.sh"), line, str(wait), str(lines)], capture_output=True, text=True, env=os.environ).stdout


def small():
    """The screen as two small grey copies: the whole of it, and its middle, where both systems ask for the name."""
    screen = Image.open(qmp.shot("bench")).convert("L")
    return screen.resize((240, 135)).tobytes(), screen.crop((760, 440, 1160, 700)).resize((200, 130)).tobytes()


def watch(seconds, until=None):
    """Small copies of the screen, each with its time, for that long (or until `until` says so, then 1 s more)."""
    seen, end = [], time.time() + seconds
    while time.time() < end:
        time.sleep(0.5)  # no oftener: taking the screen many times a second holds the guest's own drawing back
        seen.append((time.time(), small()))
        if until and until():
            end = min(end, time.time() + 1)
            until = None
    return seen


def there(seen, which=0, much=40, share=0.03):
    """The time of the first copy from which every later one is like the last."""
    last = seen[-1][1][which]
    when = seen[-1][0]
    for at, copies in reversed(seen):
        if sum(1 for a, b in zip(copies[which], last) if abs(a - b) > much) > share * len(last):
            break
        when = at
    return when


def memory():
    found = re.search(r"Mem:\s+(\d+)\s+(\d+)\s+(\d+)", ser("free", 3, 12))
    return round(int(found.group(2)) / 1024) if found else None


def processor_time():
    total = 0.0
    for line in ser("ps", 5, 4000).split("\n"):
        found = re.match(r"\d+\s+\d+\s+\d+\s+\S+\s+#\d+\s+\S+\s+(\d\d):(\d\d):(\d\d\.\d\d)\s", line)
        if found:
            total += int(found.group(1)) * 3600 + int(found.group(2)) * 60 + float(found.group(3))
    return total


for name in ("serial.log", "qmp.sock", "serial.sock", "disk.qcow2"):
    if os.path.exists(os.path.join(rig, name)):
        os.remove(os.path.join(rig, name))
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", os.path.abspath(image), "-F", "raw", os.path.join(rig, "disk.qcow2")], check=True)
subprocess.run(
    ["qemu-system-x86_64", "-machine", "q35", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "4096",
     "-bios", "/usr/share/edk2/ovmf/OVMF_CODE.fd", "-device", "VGA,xres=1920,yres=1080,edid=on",
     "-device", "qemu-xhci", *(["-device", "usb-kbd", "-device", "usb-tablet"] if kind == "helox" else []),
     "-device", "e1000,netdev=net0", "-netdev", "user,id=net0",
     "-drive", f"file={rig}/disk.qcow2,format=qcow2,if=none,id=drv0", "-device", "nvme,drive=drv0,serial=NVME_SERIAL,bootindex=0",
     "-display", "none", "-qmp", f"unix:{rig}/qmp.sock,server,nowait",
     "-chardev", f"socket,id=ser,path={rig}/serial.sock,server=on,wait=off,logfile={rig}/serial.log", "-serial", "chardev:ser",
     "-daemonize", "-pidfile", f"{rig}/qemu.pid", "-D", f"{rig}/qemu.log"], check=True)
on = time.time()
try:
    while not os.path.exists(f"{rig}/qmp.sock"):
        time.sleep(0.05)
    time.sleep(0.5)
    if kind == "redox":
        while b"enter select mode" not in open(f"{rig}/serial.log", "rb").read():
            time.sleep(0.05)
        time.sleep(0.2)
        qmp.key("ret")
    seen = watch(45)
    # The sign-in screen is there when the field in the middle is: Helox's backdrop comes seconds before it.
    to_sign_in = max(there(seen), there(seen, 1, 25, 0.004)) - on
    sign_in_screen = seen[-1]
    Image.open(qmp.shot("bench")).resize((640, 360)).save(f"{rig}/bench-{kind}-sign-in.png")
    ser("root", 2, 1), ser("password", 3, 1)
    time.sleep(8)
    at_sign_in = memory()

    if kind == "helox":  # the name, then the password, which is empty
        qmp.key("ret")
        time.sleep(2)
        qmp.key("ret")
    else:  # the name is filled in and the password is empty
        qmp.key("ret")
    asked = time.time()
    seen = watch(40)
    if there([sign_in_screen, seen[-1]]) == sign_in_screen[0]:
        sys.exit("bench: the screen after signing in is the sign-in screen still")
    to_desktop = there(seen) - asked
    Image.open(qmp.shot("bench")).resize((640, 360)).save(f"{rig}/bench-{kind}-desktop.png")
    time.sleep(20)
    before, since = processor_time(), time.time()
    time.sleep(30)
    busy = 100 * (processor_time() - before) / (time.time() - since - 5)  # each reading takes 5 s itself
    at_desktop = memory()
    disk = re.search(r"\s(\d+)\s+(\d+)\s+(\d+)\s+(\d+)%\s+/\s*$", ser("df /", 3, 6), re.M) or re.search(r"(\d+)\s+(\d+)\s+(\d+)\s+(\d+)%", ser("df", 3, 12))
    print(json.dumps({
        "system": kind, "to sign-in s": round(to_sign_in, 1), "to desktop s": round(to_desktop, 1),
        "memory at sign-in MB": at_sign_in, "memory at desktop MB": at_desktop, "desktop alone, % of one processor": round(busy, 1),
        "disk used MB": round(int(disk.group(2)) / 1024) if disk else None,
    }))
finally:
    subprocess.run(["kill", open(f"{rig}/qemu.pid").read().strip()])
