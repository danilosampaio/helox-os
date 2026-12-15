#!/usr/bin/env bash
# Another system's ext4 made smaller by helox-install, judged by Linux itself: a small virtual machine with this
# machine's own kernel makes a file system and uses it (directories all over it, files written and deleted,
# links, long names, attributes), the installer shrinks it here, which moves what lies at its end, and the
# machine mounts it again: every file as it was, new ones written. Then the same with the moving stopped at
# places all along it, as a power cut would: nothing may take the file system for a sound one then; the
# installer puts it back (stopped in the middle of that too, and begun again), and Linux finds it as it was,
# with nothing in lost+found.
#   vmtest/ext4-linux.sh [HOW-MANY-CUTS]
set -euo pipefail
cd "$(dirname "$0")/.."
cuts="${1:-12}"
work="$(mktemp -d "$PWD/installer/target/ext4-linux.XXXX")"
trap 'rm -rf "$work"' EXIT
kernel="$(uname -r)"
root="$work/root"
(cd installer && cargo build --quiet)
install="$PWD/installer/target/debug/helox-install"
HELOX_E2FS="$(installer/tests/e2fs-tools.sh)"
export HELOX_E2FS

mkdir -p "$root"/{bin,lib64,proc,sys,dev,mnt,tmp}
ln -s lib64 "$root/lib"
cp "$(command -v busybox)" "$root/bin/"
for program in mkfs.ext4 setfattr getfattr; do
    command -v "$program" > /dev/null || continue
    cp "$(command -v "$program")" "$root/bin/"
    ldd "$(command -v "$program")" | grep -o '/[^ ]*' | while read -r library; do cp -Ln "$library" "$root/lib64/" 2> /dev/null || true; done
done
cat > "$root/init" <<'INIT'
#!/bin/busybox sh
/bin/busybox --install -s /bin 2>/dev/null
export PATH=/bin LD_LIBRARY_PATH=/lib64
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev; mkdir -p /mnt/all
fail() { echo "RESULT BAD $*"; dmesg | tail -5; sync; poweroff -f; }
part=/dev/vda2
case "$(cat /proc/cmdline)" in
*do=make*)
    mkfs.ext4 -q -F -L linux $part && mount $part /mnt/all || fail mkfs
    cd /mnt/all; for d in usr home var etc opt srv boot; do mkdir $d; done
    i=0; while [ $i -lt 240 ]; do
        d=home/person$((i%7))/a-directory-with-a-rather-long-name-$i; s=usr/share$((i%40))/part$i; mkdir -p $d $s
        n=0; while [ $n -lt 10 ]; do dd if=/dev/urandom of=$d/f$n bs=4k count=$((1+(i*n)%60)) 2>/dev/null; echo "$i $n" > $s/t$n; n=$((n+1)); done
        ln $d/f1 $s/hard; ln -s ../part$i/t1 $s/soft; i=$((i+1)); done
    i=0; while [ $i -lt 6 ]; do dd if=/dev/urandom of=var/big$i bs=1M count=150 2>/dev/null; i=$((i+1)); done
    i=0; while [ $i -lt 240 ]; do rm -r home/person$((i%7))/a-directory-with-a-rather-long-name-$i; i=$((i+3)); done; rm var/big1 var/big3; sync
    command -v setfattr > /dev/null && setfattr -n user.kept -v yes etc
    find . -type f | sort | xargs sha256sum > /tmp/sums; find . -type l | sort | while read -r l; do echo "$l $(readlink $l)"; done > /tmp/links
    cp /tmp/sums SUMS; cp /tmp/links LINKS; cd /; umount /mnt/all || fail umount ;;
*do=check*)
    mount $part /mnt/all || fail "Linux does not mount it"
    grep -q "errors=" /proc/mounts || true
    cd /mnt/all; sha256sum -c SUMS > /tmp/out 2>&1 || fail "files differ: $(grep -vc OK /tmp/out)"
    [ "$(find lost+found -mindepth 1 | wc -l)" = 0 ] || fail "something in lost+found"
    find . -path ./lost+found -prune -o -type l -print | sort | while read -r l; do echo "$l $(readlink $l)"; done | cmp -s - LINKS || fail "links differ"
    find . -path ./lost+found -prune -o -type f -print | grep -v -e '^./SUMS$' -e '^./LINKS$' | wc -l > /tmp/count
    [ "$(cat /tmp/count)" = "$(wc -l < SUMS)" ] || fail "$(cat /tmp/count) files, not $(wc -l < SUMS)"
    # Names of one file: as many as it says it has, those in lost+found included.
    for one in $(find usr -name hard); do
        says="$(stat -c %h $one)" has="$(find . -type f -inum "$(stat -c %i $one)" | wc -l)"
        [ "$says" = "$has" ] || fail "$one says it has $says names and has $has"
    done
    if command -v getfattr > /dev/null; then [ "$(getfattr --only-values -n user.kept etc 2>/dev/null)" = yes ] || fail attribute; fi
    i=0; while [ $i -lt 20 ]; do dd if=/dev/urandom of=home/new$i bs=1M count=25 2>/dev/null || break; i=$((i+1)); done; sync
    [ $i -eq 20 ] || fail "only $i new files could be written"
    i=0; while [ $i -lt 300 ]; do mkdir -p srv/n$i/m; echo $i > srv/n$i/m/f; i=$((i+1)); done; sync
    sha256sum -c SUMS > /dev/null 2>&1 || fail "files differ in the end"
    dmesg | grep -q 'EXT4-fs error' && fail "Linux found errors in it"
    cd /; umount /mnt/all || fail umount ;;
esac
echo "RESULT OK"; sync; poweroff -f
INIT
chmod +x "$root/init"
(cd "$root" && find . | cpio -o -H newc --quiet | gzip -1 > "$work/init.gz")
# What stops resize2fs at its Nth write, and the installer with it, as a power cut would; and counts them.
cat > "$work/cut.c" <<'C'
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static long n;
static int ours(void) { extern char *program_invocation_short_name; return !strcmp(program_invocation_short_name, "resize2fs"); }
static void tick(void) { const char *at = getenv("CUT"); n++; if (at && ours() && n == atol(at)) { kill(getppid(), SIGKILL); kill(getpid(), SIGKILL); } }
__attribute__((destructor)) static void end(void) { const char *to = getenv("COUNT"); if (to && ours() && n > 10) { FILE *f = fopen(to, "w"); if (f) { fprintf(f, "%ld\n", n); fclose(f); } } }
#define REAL(name) static __typeof__(name) *real; if (!real) real = dlsym(RTLD_NEXT, #name)
ssize_t pwrite64(int f, const void *b, size_t c, off64_t o) { REAL(pwrite64); tick(); return real(f, b, c, o); }
ssize_t pwrite(int f, const void *b, size_t c, off_t o) { REAL(pwrite); tick(); return real(f, b, c, o); }
C
gcc -shared -fPIC -O1 -w -o "$work/cut.so" "$work/cut.c" -ldl

linux() { # make|check DISK
    timeout 300 qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 2048 -kernel "/boot/vmlinuz-$kernel" -initrd "$work/init.gz" \
        -append "console=ttyS0 quiet do=$1 panic=-1" -drive "file=$2,format=raw,if=virtio,cache=unsafe" -nographic -no-reboot 2>&1 \
        | tr -d '\r' | grep -a -A5 -o "RESULT.*" || echo "RESULT BAD no answer"
}
passed=0 failed=0
good() { passed=$((passed + 1)); }
bad() { failed=$((failed + 1)); echo "FAILED $1"; }
judged() { # WHAT DISK
    said="$(linux check "$2")"
    if [ "$said" = "RESULT OK" ]; then good; else bad "$1: $said"; fi
}

disk="$work/disk.img" tried="$work/tried.img"
truncate -s 24G "$disk"
printf 'label: gpt\nsize=200M,type=uefi\nsize=20G,type=linux,name="linux"\ntype=linux,name="after"\n' | sfdisk -q "$disk"
[ "$(linux make "$disk")" = "RESULT OK" ] || { echo "the file system could not be made"; exit 1; }
least="$("$install" look --disk "$disk" --partition 2 | grep -o '"least":[0-9]*' | cut -d: -f2)"
[ -n "$least" ] || { echo "the file system was refused: $("$install" look --disk "$disk" --partition 2)"; exit 1; }
shrink() { "$install" resize --disk "$tried" --partition 2 --sectors $((least / 512)) > "$work/said"; }

cp --sparse=always "$disk" "$tried"
if COUNT="$work/count" LD_PRELOAD="$work/cut.so" shrink; then
    # Judged on a copy: the judging writes to it.
    cp --sparse=always "$tried" "$work/judged.img"
    judged "made as small as it goes" "$work/judged.img"
else bad "shrinking: $(cat "$work/said")"; fi
writes="$(cat "$work/count")"
if "$install" resize --disk "$tried" --partition 2 --sectors $((20 * 1024 * 2048)) > "$work/said"; then judged "and large again" "$tried"; else bad "growing: $(cat "$work/said")"; fi

undone=0
for part in $(seq 1 "$cuts"); do
    at=$((part == 1 ? 1 : part == 2 ? 4 : writes * (part - 2) / (cuts - 1) + 1))
    cp --sparse=always "$disk" "$tried"
    if CUT=$at LD_PRELOAD="$work/cut.so" shrink; then bad "not stopped at write $at"; continue; fi
    if "$install" look --disk "$tried" --partition 2 | grep -q '"refused":"interrupted"'; then
        "$install" list "$tried" | grep -q '"interrupted":true' || bad "the list does not say it was interrupted"
        undone=$((undone + 1))
        # What a system that starts by itself would do with it: nothing.
        before="$(stat -c %.Y "$tried")"
        part_at=$(($(sfdisk --json "$tried" | grep -o '"start": *[0-9]*' | sed -n 2p | grep -o '[0-9]*') * 512))
        blkid -p -O "$part_at" "$tried" | grep -q ext4 && bad "stopped at write $at: taken for an ext4 still"
        "$install" look --disk "$tried" --partition 2 > /dev/null
        [ "$before" = "$(stat -c %.Y "$tried")" ] || bad "looking wrote to it"
        # Stopped again while it is put back, and begun again.
        HELOX_CUT_AT=$((part * 3)) "$install" repair --disk "$tried" --partition 2 > "$work/said" || true
        "$install" repair --disk "$tried" --partition 2 > "$work/said" || { bad "stopped at write $at of $writes, not put back: $(cat "$work/said")"; continue; }
    fi
    judged "stopped at write $at of $writes, and put back" "$tried"
done
echo "smallest: $((least >> 20)) MiB of 20480; $writes writes; stopped $cuts times, put back $undone"
echo "$passed passed, $failed failed"
[ "$failed" = 0 ]
