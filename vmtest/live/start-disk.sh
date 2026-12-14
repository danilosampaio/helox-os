#!/usr/bin/env bash
# The VM of start.sh, started from a disk image on an NVMe drive, as a system installed to a disk starts
# (the image `build-image.sh` leaves as harddrive.img), through a copy-on-write overlay:
#   RIG=folder start-disk.sh IMAGE
# KEEP=1 starts from the overlay the last run left (what that system wrote is still there). Returns at
# once; the system is up when its serial line says "redox login".
# CACHE (default writethrough) is QEMU's cache for the disk: with writethrough every write reaches the
# image file before the guest hears it is done, a disk without a write cache of its own; with writeback
# writes wait in QEMU until the guest asks the disk to flush, as in an NVMe drive's volatile cache.
set -euo pipefail
S="${RIG:?RIG: the folder for the state of the VM}"; img="$(realpath "$1")"
mkdir -p "$S"
[ -f "$S/qemu.pid" ] && kill "$(cat "$S/qemu.pid")" 2>/dev/null || true
python3 -c 'import time; time.sleep(1)'
rm -f "$S/serial.log" "$S/qmp.sock" "$S/serial.sock"
if [ "${KEEP:-}" != 1 ]; then rm -f "$S/disk.qcow2"; qemu-img create -q -f qcow2 -b "$img" -F raw "$S/disk.qcow2"; fi
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp "${SMP:-24}" -m "${MEM:-8192}" \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device VGA,xres=1920,yres=1080,edid=on \
  -device qemu-xhci -device usb-kbd -device usb-tablet \
  -device e1000,netdev=net0,addr=0x4 -netdev user,id=net0 \
  -drive file="$S/disk.qcow2",format=qcow2,if=none,id=nv,cache="${CACHE:-writethrough}" -device nvme,drive=nv,serial=helox1,bootindex=0 \
  -display none -qmp unix:"$S/qmp.sock",server,nowait \
  -chardev socket,id=ser,path="$S/serial.sock",server=on,wait=off,logfile="$S/serial.log" -serial chardev:ser \
  -daemonize -pidfile "$S/qemu.pid" -D "$S/qemu.log"
