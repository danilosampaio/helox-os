#!/usr/bin/env bash
# headless VM on a copy-on-write overlay of the built image; QMP and serial on unix sockets
set -euo pipefail
S="$(cd "$(dirname "$0")" && pwd)"; img="$1"
rm -f "$S/disk.qcow2" "$S/serial.log" "$S/qmp.sock" "$S/serial.sock"
qemu-img create -q -f qcow2 -b "$img" -F raw "$S/disk.qcow2"
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp 4 -m 4096 \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -vga std \
  -device e1000,netdev=net0 -netdev user,id=net0 \
  -drive file="$S/disk.qcow2",format=qcow2,if=none,id=drv0 -device nvme,drive=drv0,serial=NVME_SERIAL \
  -display none -qmp unix:"$S/qmp.sock",server,nowait \
  -chardev socket,id=ser,path="$S/serial.sock",server=on,wait=off,logfile="$S/serial.log" -serial chardev:ser \
  -daemonize -pidfile "$S/qemu.pid"
