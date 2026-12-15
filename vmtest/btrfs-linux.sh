#!/usr/bin/env bash
# Another system's btrfs made smaller by helox-install, judged by Linux itself: a small virtual machine with
# this machine's own kernel and btrfs tools makes a file system as Fedora's installer does (subvolumes,
# compression, a snapshot, files written and deleted), the installer shrinks it here, and the machine
# mounts it again: every file as it was, new ones written, a balance and a scrub without an error. Then
# the same with the power gone before each write of the shrinking, and with the first writes cut in half.
#   vmtest/btrfs-linux.sh
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d "$PWD/installer/target/btrfs-linux.XXXX")"
trap 'rm -rf "$work"' EXIT
kernel="$(uname -r)"
root="$work/root"
(cd installer && cargo build --quiet)
install="$PWD/installer/target/debug/helox-install"

mkdir -p "$root"/{bin,lib64,proc,sys,dev,mnt,tmp}
ln -s lib64 "$root/lib"
cp "$(command -v busybox)" "$root/bin/"
for program in btrfs mkfs.btrfs sha256sum; do
    cp "$(command -v "$program")" "$root/bin/"
    ldd "$(command -v "$program")" | grep -o '/[^ ]*' | while read -r library; do cp -Ln "$library" "$root/lib64/" 2> /dev/null || true; done
done
cat > "$root/init" <<'INIT'
#!/bin/busybox sh
/bin/busybox --install -s /bin 2>/dev/null
export PATH=/bin LD_LIBRARY_PATH=/lib64
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev; mkdir -p /mnt/all /mnt/home
fail() { echo "RESULT BAD $*"; dmesg | tail -5; sync; poweroff -f; }
part=/dev/vda2
case "$(cat /proc/cmdline)" in
*do=make*)
    mkfs.btrfs -q -f -L fedora $part && mount -o compress=zstd:1 $part /mnt/all || fail mkfs
    cd /mnt/all; btrfs -q subvolume create root; btrfs -q subvolume create home
    i=0; while [ $i -lt 40 ]; do dd if=/dev/urandom of=home/big$i bs=1M count=$((10+i)) 2>/dev/null; i=$((i+1)); done
    i=0; while [ $i -lt 2000 ]; do echo "file $i, said again: file $i" > root/small$i; i=$((i+1)); done
    btrfs -q subvolume snapshot -r root before; rm home/big1? home/big3?; sync
    i=40; while [ $i -lt 55 ]; do dd if=/dev/urandom of=home/big$i bs=1M count=20 2>/dev/null; i=$((i+1)); done
    find root home before -type f | sort | xargs sha256sum > /tmp/sums; cp /tmp/sums home/SUMS; cd /
    umount /mnt/all || fail umount ;;
*do=check*)
    mount -o compress=zstd:1,subvol=home $part /mnt/home && mount -o subvolid=5 $part /mnt/all || fail "Linux does not mount it"
    cd /mnt/all; sha256sum -c home/SUMS > /tmp/out 2>&1 || fail "files differ"
    i=0; while [ $i -lt 20 ]; do dd if=/dev/urandom of=home/new$i bs=1M count=25 2>/dev/null || break; i=$((i+1)); done; sync
    [ $i -eq 20 ] || fail "only $i new files could be written"
    btrfs balance start -dusage=10 -musage=10 /mnt/all > /dev/null || fail balance
    btrfs scrub start -B /mnt/all > /dev/null || fail scrub
    sha256sum -c home/SUMS > /dev/null 2>&1 || fail "files differ in the end"
    cd /; umount /mnt/home /mnt/all || fail umount ;;
esac
echo "RESULT OK"; sync; poweroff -f
INIT
chmod +x "$root/init"
(cd "$root" && find . | cpio -o -H newc --quiet | gzip -1 > "$work/init.gz")

linux() { # make|check DISK
    timeout 300 qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 3072 -kernel "/boot/vmlinuz-$kernel" -initrd "$work/init.gz" \
        -append "console=ttyS0 quiet do=$1 panic=-1" -drive "file=$2,format=raw,if=virtio,cache=unsafe" -nographic -no-reboot 2>&1 \
        | tr -d '\r' | grep -a -A5 -o "RESULT.*" || echo "RESULT BAD no answer"
}
passed=0 failed=0
judged() { # WHAT DISK
    said="$(linux check "$2")"
    if [ "$said" = "RESULT OK" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED $1: $said"; fi
}

disk="$work/disk.img" tried="$work/tried.img"
truncate -s 16G "$disk"
printf 'label: gpt\nsize=200M,type=uefi\nsize=14G,type=linux,name="fedora"\ntype=linux,name="after"\n' | sfdisk -q "$disk"
[ "$(linux make "$disk")" = "RESULT OK" ] || { echo "the file system could not be made"; exit 1; }
least="$("$install" look --disk "$disk" --partition 2 | grep -o '"least":[0-9]*' | cut -d: -f2)"
shrink() { "$install" resize --disk "$tried" --partition 2 --sectors $((least / 512)) > /dev/null; }

for write in $(seq 0 40); do
    cp --sparse=always "$disk" "$tried"
    if HELOX_CUT_AT=$write shrink; then
        judged "made as small as it goes" "$tried"
        break
    fi
    judged "the power gone before write $write" "$tried"
done
for write in 0 1; do
    cp --sparse=always "$disk" "$tried"
    HELOX_CUT_AT=$write HELOX_CUT_HALF=1 shrink || true
    judged "write $write cut in half" "$tried"
done
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ] && [ "$passed" -ge 8 ]
