#!/usr/bin/env bash
# headless VM on a copy-on-write overlay of the built image; QMP and serial on unix sockets
set -euo pipefail
S="$(cd "$(dirname "$0")" && pwd)"; img="$1"
# KEEP=1 starts on the overlay as the last VM left it.
rm -f "$S/serial.log" "$S/qmp.sock" "$S/serial.sock"
if [ "${KEEP:-}" != 1 ]; then
    rm -f "$S/disk.qcow2"
    qemu-img create -q -f qcow2 -b "$img" -F raw "$S/disk.qcow2"
fi
qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -smp ${SMP:-4} -m ${MEM:-4096} \
  -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -vga std \
  ${NET:--device e1000,netdev=net0 -netdev user,id=net0} \
  -drive file="$S/disk.qcow2",format=qcow2,if=none,id=drv0 -device nvme,drive=drv0,serial=NVME_SERIAL,bootindex=0 \
  -display none -qmp unix:"$S/qmp.sock",server,nowait \
  -chardev socket,id=ser,path="$S/serial.sock",server=on,wait=off,logfile="$S/serial.log" -serial chardev:ser \
  -daemonize -pidfile "$S/qemu.pid" -D "$S/qemu.log"
