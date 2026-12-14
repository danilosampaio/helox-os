#!/usr/bin/env python3
"""Takes what Helox kept of itself off the USB stick it was started from, and lays it out for reading.

    ./read-stick-logs.py                 the stick that is plugged in (its "HELOX LOGS" partition)
    ./read-stick-logs.py /dev/sdX4       that partition
    ./read-stick-logs.py FOLDER          a folder that holds helox.log and media.tar
    ... [--to FOLDER]                    where to put it (default: stick-logs/<now>/ beside this script)

Needs no root: the partition is mounted through udisks, read-only, and unmounted again.

For each start of the system that the stick has, a folder named after it:
    log.txt            the log of that start
    events.md          every screenshot and recording of it, with its time, its file, the line of log.txt
                       where it happened, and what the person wrote about it; then the lines of the log
                       that look like trouble, and what the log says of the machine itself (its cards and
                       the driver each got, or that it got none)
    E012-...png/.avi   the pictures and recordings themselves (their corner shows the same number and time)
    E012-...-frames/   for a recording, one picture of it every two seconds (when ffmpeg is here)
"""

import argparse
import datetime
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile

LABELS = ("HELOX LOGS", "HELOXLOGS")  # as it is named now, and as images before 2026-12-07 14:30 named it
START = re.compile(r"^======== Helox started; .*start (\S+) ========$")
HEADING = re.compile(r"^\[(\d\d:\d\d:\d\d) ([^\]]+)\]")
EVENT = re.compile(r"^([EA]\d{3}) (.*)$")
WORDS = re.compile(r"^([EA]\d{3}) description: (.*)$")
TROUBLE = re.compile(r"EXCEPTION RAISED|panicked at|\bERROR\b|\bFAIL|\bfailed\b|could not|did not|No address|no address|curl: \(|Abort|timed out|ended with status (?!0$|137$)")
# What is said at every start and is no trouble.
USUAL = re.compile(r"invalid path ''|audiod|GModule-CRITICAL|Scheme audio not found|setsockopt|socket_getsockopt|failed to send SIGCHLD")


def find_partition() -> str:
    listed = json.loads(subprocess.run(["lsblk", "-J", "-o", "PATH,LABEL"], check=True, capture_output=True, text=True).stdout)
    found = [device["path"] for device in listed["blockdevices"] if device.get("label") in LABELS]
    if not found:
        sys.exit(f"no partition named {LABELS[0]} here: is the stick plugged in?")
    return found[0]


def mounted_at(partition: str) -> str | None:
    place = subprocess.run(["findmnt", "-n", "-o", "TARGET", partition], capture_output=True, text=True).stdout.strip()
    return place or None


def copy_from_partition(partition: str, to: pathlib.Path) -> None:
    place = mounted_at(partition)
    ours = place is None
    if ours:
        subprocess.run(["udisksctl", "mount", "-b", partition, "-o", "ro", "--no-user-interaction"], check=True, stdout=subprocess.DEVNULL)
        place = mounted_at(partition)
    try:
        for name in ("helox.log", "media.tar"):
            shutil.copyfile(pathlib.Path(place, name), to / name)
    finally:
        if ours:
            subprocess.run(["udisksctl", "unmount", "-b", partition, "--no-user-interaction"], stdout=subprocess.DEVNULL)


def split_log(raw: pathlib.Path, to: pathlib.Path) -> dict[str, pathlib.Path]:
    """The log, one file for each start. What the file is filled up with (empty lines) is left out."""
    text = re.sub(r"\n{3,}", "\n\n", raw.read_bytes().decode(errors="replace")).strip("\n")
    starts: dict[str, pathlib.Path] = {}
    lines: list[str] = []
    name = "before-the-first-start"
    for line in text.split("\n") + [None]:
        begins = START.match(line) if line is not None else None
        if (line is None or begins) and lines and name != "before-the-first-start":
            folder = to / name
            folder.mkdir(parents=True, exist_ok=True)
            (folder / "log.txt").write_text("\n".join(lines) + "\n")
            starts[name] = folder
        if begins:
            name, lines = begins.group(1), []
        if line is not None:
            lines.append(line)
    return starts


def take_media(archive: pathlib.Path, to: pathlib.Path) -> int:
    count = 0
    try:
        with tarfile.open(archive) as members:
            for member in members:
                parts = pathlib.PurePosixPath(member.name).parts
                if not member.isfile() or len(parts) != 2 or parts[0].startswith("HELOX-MEDIA") or ".." in parts:
                    continue
                folder = to / parts[0]
                folder.mkdir(parents=True, exist_ok=True)
                with members.extractfile(member) as data, open(folder / parts[1], "wb") as file:
                    shutil.copyfileobj(data, file)
                count += 1
    except tarfile.ReadError:
        pass  # a member that was being written when the machine went off: what came before it is whole
    return count


def frames_of(recording: pathlib.Path) -> None:
    if not shutil.which("ffmpeg"):
        return
    folder = recording.with_name(recording.stem + "-frames")
    folder.mkdir(exist_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(recording), "-vf", "fps=1/2", str(folder / "at-%03d.png")], check=False)


def events_of(folder: pathlib.Path) -> tuple[list[tuple[str, str, str, int, str]], dict[str, str]]:
    """Every event the log of a start tells of (its number, the time, what it says, the line, its file),
    and what the person wrote about each (by its number)."""
    found = []
    words: dict[str, str] = {}
    time = ""
    capture = False
    for number, line in enumerate((folder / "log.txt").read_text().split("\n"), 1):
        heading = HEADING.match(line)
        if heading:
            time, capture = heading.group(1), heading.group(2) == "capture"
            continue
        said = WORDS.match(line)
        if said:
            words[said.group(1)] = " ".join(filter(None, [words.get(said.group(1)), said.group(2)]))
            continue
        event = EVENT.match(line) if capture else None
        if event:
            kept = re.search(r"kept as \S+/(\S+)", event.group(2))
            found.append((event.group(1), time, event.group(2), number, kept.group(1) if kept else ""))
    return found, words


MACHINE = re.compile(r"^(processor|screen|processors): |\] PCI [0-9A-Fa-f]{4}:|pcid-spawner: (spawn|no driver)|^(eth0|wlan0): mac |^network adapters: |^wireless: |USB HID driver: |Loading subdriver")


def machine_of(folder: pathlib.Path) -> list[str]:
    """What the log says of the machine itself, each line once: its processor and screen, every card and
    the driver it got (or that it got none), the network adapters, what is plugged into its USB ports."""
    seen: dict[str, int] = {}
    for number, line in enumerate((folder / "log.txt").read_text().split("\n"), 1):
        if MACHINE.search(line):
            said = re.sub(r"^\d{4}-\d\d-\d\dT[\d.-]+Z (\[@\S+ \w+\] )?", "", line.strip())[:200]
            seen.setdefault(said, number)
    return [f"- log.txt:{number}: `{said}`" for said, number in seen.items()][:200]


def trouble_of(folder: pathlib.Path) -> list[str]:
    """The lines of a start's log that look like trouble, each once, with the line it first came at."""
    seen: dict[str, tuple[int, int]] = {}
    time = ""
    for number, line in enumerate((folder / "log.txt").read_text().split("\n"), 1):
        heading = HEADING.match(line)
        if heading:
            time = heading.group(1)
        elif TROUBLE.search(line) and not USUAL.search(line):
            said = re.sub(r"^\d{4}-\d\d-\d\dT[\d.-]+Z ", "", line.strip())[:240]
            first, count = seen.get(said, (number, 0))
            seen[said] = (first, count + 1)
            seen.setdefault(said + "\0time", (0, 0))
            if count == 0:
                seen[said + "\0time"] = (int(time.replace(":", "") or 0), 0)
    lines = []
    for said, (first, count) in seen.items():
        if said.endswith("\0time"):
            continue
        at = f"{seen[said + chr(0) + 'time'][0]:06d}"
        lines.append(f"- log.txt:{first} ({at[:2]}:{at[2:4]}:{at[4:]}{f', {count} times' if count > 1 else ''}): `{said}`")
    return lines[:300]


def main() -> None:
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("source", nargs="?", help="a partition, or a folder with helox.log and media.tar")
    options.add_argument("--to", type=pathlib.Path, help="where to put it")
    given = options.parse_args()

    to = given.to or pathlib.Path(__file__).resolve().parent / "stick-logs" / f"{datetime.datetime.now():%Y%m%d-%H%M%S}"
    to.mkdir(parents=True, exist_ok=True)
    if given.source and pathlib.Path(given.source).is_dir():
        for name in ("helox.log", "media.tar"):
            shutil.copyfile(pathlib.Path(given.source, name), to / name)
    else:
        copy_from_partition(given.source or find_partition(), to)

    starts = split_log(to / "helox.log", to)
    pictures = take_media(to / "media.tar", to)
    (to / "media.tar").unlink()
    (to / "helox.log").unlink()

    print(f"{len(starts)} start(s) of the system, {pictures} picture(s) and recording(s), in {to}/")
    for name, folder in sorted(starts.items()):
        events, words = events_of(folder)
        for recording in sorted(folder.glob("*.avi")):
            frames_of(recording)
        rows = ["| event | time (UTC) | what | file | line of log.txt | what the person wrote |", "|---|---|---|---|---|---|"]
        rows += [f"| {number} | {time} | {what.split(', kept as')[0]} | {file} | {line} | {words.get(number, '') if file else ''} |"
                 for number, time, what, line, file in events]
        trouble = trouble_of(folder)
        (folder / "events.md").write_text(f"# Start {name}\n\n" + "\n".join(rows) + "\n\n## Lines of the log that look like trouble\n\n"
                                          + ("\n".join(trouble) if trouble else "None.") + "\n\n## The machine\n\n"
                                          + ("\n".join(machine_of(folder)) or "Nothing said.") + "\n")
        size = (folder / "log.txt").stat().st_size
        print(f"  {name}: log of {size // 1024} KB, {len(events)} event line(s), {len(trouble)} line(s) that look like trouble")
        for number, time, what, line, file in events:
            if file:
                print(f"    {number} {time}  {file}  (log.txt:{line})" + (f"  \"{words[number]}\"" if number in words else ""))


if __name__ == "__main__":
    main()
