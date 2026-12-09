#!/usr/bin/env bash
# Puts Helox on a USB stick, from Linux: finds the stick, asks before anything is erased, writes the image,
# reads it back to check, and says how to start a machine from it.
#
#   ./make-stick.sh [IMAGE] [--dry-run]
#
# IMAGE is a live image (redox-live.iso, images/helox-live-*.iso), or the address of one (http..., which
# is downloaded; a file beside it with .sha256 added to its name is checked against, and an image whose
# name ends in .zst is unpacked). Without it: beside a copy of the repository, the newest image under
# images/, else the one the last build left; anywhere else, the image published on GitHub.
# --dry-run shows the commands that would erase and write, and runs none of them.
#
# It asks its questions on the terminal even when its own text comes down a pipe, which is how it is run
# without the repository:
#
#   curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/danilosampaio/helox-os/main/make-stick.sh | bash
set -euo pipefail

# The published image: redox-live.iso packed with zstd, and its SHA-256 beside it, in the release tagged
# "live" (not "the latest release": the repository has others, for the prebuilt packages of each day).
release="https://github.com/danilosampaio/helox-os/releases/download/live/helox-live.iso.zst"

say() { printf '%s\n' "$*"; }
fail() { printf 'make-stick: %s\n' "$*" >&2; exit 1; }

dry_run=0
image=""
for arg in "$@"; do
    case "$arg" in
        --dry-run) dry_run=1 ;;
        -h|--help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) fail "unknown option: $arg" ;;
        *) [ -z "$image" ] || fail "one image at a time"; image="$arg" ;;
    esac
done

[ "$(uname -s)" = Linux ] || fail "this script is for Linux (docs/real-hardware/README.md says how to write the image by hand)"
for tool in lsblk dd cmp stat; do
    command -v "$tool" > /dev/null || fail "'$tool' is needed and was not found"
done

# Answers come from the terminal; from standard input only when there is no terminal and this script is
# not itself arriving there.
if { : < /dev/tty; } 2> /dev/null; then
    answers=/dev/tty
elif [ -f "${BASH_SOURCE[0]:-}" ]; then
    answers=/dev/stdin
else
    fail "there is no terminal to ask on: save the script to a file and run it from a terminal"
fi
ask() {
    local reply
    printf '%s ' "$1" >&2
    IFS= read -r reply < "$answers" || reply=""
    printf '%s' "$reply"
}

as_root() {
    if [ "$dry_run" = 1 ]; then
        say "  would run: $*"
    elif [ "$(id -u)" = 0 ]; then
        "$@"
    else
        sudo "$@"
    fi
}

# ---- the image
if [ -z "$image" ] && [ -f "${BASH_SOURCE[0]:-}" ]; then
    here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    image="$(ls -1 "$here"/images/helox-live-*.iso 2> /dev/null | sort | tail -n 1 || true)"
    [ -n "$image" ] || image="$here/redox/build/x86_64/my-webdesk/redox-live.iso"
    [ -f "$image" ] || image=""
fi
[ -n "$image" ] || image="$release"
case "$image" in
    http://*|https://*)
        for tool in curl sha256sum; do
            command -v "$tool" > /dev/null || fail "'$tool' is needed to download the image and was not found"
        done
        cache="${XDG_CACHE_HOME:-$HOME/.cache}/helox"
        mkdir -p "$cache"
        file="$cache/$(basename "$image")"
        say "Downloading $image"
        curl --fail --location --proto '=https,http' --continue-at - --output "$file" "$image" \
            || fail "the image could not be downloaded from $image"
        if sum="$(curl --fail --silent --location "$image.sha256" 2> /dev/null)"; then
            [ "$(sha256sum "$file" | cut -d' ' -f1)" = "$(printf '%s' "$sum" | cut -d' ' -f1)" ] \
                || fail "the downloaded image is not the one published (its SHA-256 differs): delete $file and try again"
            say "The download is the image that was published (SHA-256 checked)."
        else
            say "No checksum is published beside the image: it is written as it came."
        fi
        image="$file"
        ;;
esac
case "$image" in
    *.zst)
        command -v zstd > /dev/null || fail "'zstd' is needed to unpack the image and was not found"
        say "Unpacking $(basename "$image")"
        zstd --decompress --force --quiet "$image" -o "${image%.zst}"
        image="${image%.zst}"
        ;;
esac
[ -f "$image" ] || fail "not a file: $image"
size="$(stat -c %s "$image")"
say "Image: $image ($(( size / 1000000 )) MB)"

# ---- the stick: a whole disk on USB, large enough, and not the one this system runs from
root_disk="$(lsblk -n -o PKNAME "$(findmnt -n -o SOURCE / 2> /dev/null)" 2> /dev/null | head -n 1 || true)"
sticks=()
small=()
while read -r name bytes tran type; do
    [ "$type" = disk ] && [ "$tran" = usb ] || continue
    [ "$name" != "$root_disk" ] || continue
    [ "$bytes" -gt 0 ] || continue
    if [ "$bytes" -ge "$size" ]; then sticks+=("$name"); else small+=("$name"); fi
done < <(lsblk -d -n -b -o NAME,SIZE,TRAN,TYPE)
if [ "${#sticks[@]}" = 0 ]; then
    needed="$(( size / 1000000000 + 1 )) GB"
    if [ "${#small[@]}" -gt 0 ]; then
        say "The USB disks plugged in are too small for the image, which needs $needed:"
        for name in "${small[@]}"; do
            say "  /dev/$name  $(lsblk -d -n -o SIZE,MODEL "/dev/$name" | sed 's/  */ /g')"
        done
    else
        say "No USB stick was found. The disks this system sees:"
        lsblk -d -o NAME,SIZE,TRAN,MODEL | sed 's/^/  /'
        say "A stick shows \"usb\" under TRAN. If yours is plugged in and not listed, try another port,"
        say "wait a few seconds and run this again; a card reader without a card does not count."
    fi
    fail "nothing to write to: plug in a stick of $needed or more"
fi

say ""
say "USB disks that the image fits on:"
number=0
for name in "${sticks[@]}"; do
    number=$(( number + 1 ))
    say "  $number) /dev/$name  $(lsblk -d -n -o SIZE,MODEL "/dev/$name" | sed 's/  */ /g')"
done
if [ "${#sticks[@]}" = 1 ]; then
    stick="${sticks[0]}"
else
    choice="$(ask "Which one? (1-${#sticks[@]})")"
    case "$choice" in
        ''|*[!0-9]*) fail "nothing chosen" ;;
    esac
    [ "$choice" -ge 1 ] && [ "$choice" -le "${#sticks[@]}" ] || fail "nothing chosen"
    stick="${sticks[$(( choice - 1 ))]}"
fi

say ""
say "What is on /dev/$stick now, ALL OF WHICH WILL BE ERASED:"
lsblk -o NAME,SIZE,FSTYPE,LABEL,MOUNTPOINTS "/dev/$stick" | sed 's/^/  /'
if lsblk -n -o LABEL "/dev/$stick" | grep -q 'HELOX LOGS'; then
    say "  (It is a Helox stick: the record of its last sessions goes too.)"
    [ ! -f "${BASH_SOURCE[0]:-}" ] || say "  (./read-stick-logs.py keeps a copy of that record.)"
fi
typed="$(ask "Type the disk's name ($stick) to erase it and write Helox, anything else to stop:")"
[ "$typed" = "$stick" ] || fail "stopped: nothing was written"

# ---- write, then read back
mounted="$(lsblk -n -o MOUNTPOINTS "/dev/$stick" | grep -c . || true)"
if [ "$mounted" -gt 0 ]; then
    say "Unmounting what is mounted of it"
    for part in $(lsblk -n -l -o NAME,MOUNTPOINTS "/dev/$stick" | awk 'NF > 1 { print $1 }'); do
        as_root umount "/dev/$part"
    done
fi
say "Writing (several minutes: the count shown is what is on the stick)"
as_root dd if="$image" of="/dev/$stick" bs=4M oflag=direct conv=fsync status=progress
say "Reading it back to compare"
as_root cmp -n "$size" "$image" "/dev/$stick"
if [ "$dry_run" = 1 ]; then
    say "Nothing was written: this was a dry run."
    exit 0
fi

say ""
say "Written correctly. To start a machine from the stick:"
say "  - restart with the stick in and press the key of the firmware's boot menu at power-on"
say "    (often F12, F10, F8, F7 or Esc), then choose the stick (\"UEFI: USB\" or its maker's name);"
say "  - Secure Boot has to be off in the firmware's setup;"
say "  - sign in as 'user', with no password."
if command -v mokutil > /dev/null && mokutil --sb-state 2> /dev/null | grep -qi enabled; then
    say "Secure Boot is ON on this machine: turn it off in the firmware's setup before starting from the stick here."
fi
