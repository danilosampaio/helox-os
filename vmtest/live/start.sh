#!/usr/bin/env bash
# A headless VM shaped like the PC (24 processors, 1920x1080, USB keyboard and tablet), started from a
# live image as from a USB stick, through a copy-on-write overlay:  RIG=folder start.sh IMAGE
# RIG is where its state goes (serial.log, the sockets, the overlay). SMP, MEM, NETDEV (default e1000:
# virtio-net's driver does not listen to its interrupt), EXTRA (more QEMU arguments), KEEP=1 (same overlay),
# GPU and DISPLAY_KIND (QEMU's arguments for the card and the display; a card that draws: docs/build).
# FIRMWARE=flash gives it a firmware that keeps its variables (the boot list) in a file of RIG's, across
# starts, as a machine does; FIRMWARE=smm one that also guards them in system management mode, as most
# PCs' do. Without it the firmware forgets them when the VM ends.
set -euo pipefail
S="${RIG:?RIG: the folder for the state of the VM}"; img="${1:+$(realpath "$1")}"
mkdir -p "$S"
[ -f "$S/qemu.pid" ] && kill "$(cat "$S/qemu.pid")" 2>/dev/null || true
python3 -c 'import time; time.sleep(1)'
rm -f "$S/serial.log" "$S/qmp.sock" "$S/serial.sock"
if [ -n "$img" ] && [ "${KEEP:-}" != 1 ]; then rm -f "$S/stick.qcow2"; qemu-img create -q -f qcow2 -b "$img" -F raw "$S/stick.qcow2"; fi
# The firmware's files, as Fedora keeps them or as Ubuntu does.
ovmf=/usr/share/edk2/ovmf; bios=$ovmf/OVMF_CODE.fd; size=""
[ -d "$ovmf" ] || { ovmf=/usr/share/OVMF; bios=/usr/share/ovmf/OVMF.fd; size=_4M; }
case "${FIRMWARE:-}" in
    flash) machine=q35; code=$ovmf/OVMF_CODE$size.fd ;;
    smm) machine=q35,smm=on; code=$ovmf/OVMF_CODE$size.secboot.fd ;;
    *) machine=q35; code="" ;;
esac
firmware=(-bios "$bios")
if [ -n "$code" ]; then
    [ -f "$S/vars.fd" ] || cp "$ovmf/OVMF_VARS$size.fd" "$S/vars.fd"
    firmware=(-global driver=cfi.pflash01,property=secure,value="$([ "$FIRMWARE" = smm ] && echo on || echo off)"
        -drive if=pflash,format=raw,unit=0,readonly=on,file="$code" -drive if=pflash,format=raw,unit=1,file="$S/vars.fd")
fi
qemu-system-x86_64 -machine "$machine" -enable-kvm -cpu host -smp "${SMP:-24}" -m "${MEM:-8192}" \
  "${firmware[@]}" ${GPU:--device VGA,xres=1920,yres=1080,edid=on} \
  -device qemu-xhci -device usb-kbd -device usb-tablet \
  -device "${NETDEV:-e1000}",netdev=net0,addr=0x4 -netdev user,id=net0 \
  -drive file="$S/stick.qcow2",format=qcow2,if=none,id=stick -device usb-storage,drive=stick,bootindex=0 ${EXTRA:-} \
  ${DISPLAY_KIND:--display none} -qmp unix:"$S/qmp.sock",server,nowait \
  -chardev socket,id=ser,path="$S/serial.sock",server=on,wait=off,logfile="$S/serial.log" -serial chardev:ser \
  -daemonize -pidfile "$S/qemu.pid" -D "$S/qemu.log"
# Up when the first report of the system is through, then a root shell on the serial line, and the US
# keyboard layout for what is typed through qmp.py (takes effect in programs started afterwards).
for _ in $(seq 240); do grep -a -q 'helox-report: end' "$S/serial.log" 2>/dev/null && break; python3 -c 'import time; time.sleep(1)'; done
here="$(cd "$(dirname "$0")" && pwd)"
"$here/ser.sh" 'root' 2 1 > /dev/null; "$here/ser.sh" 'password' 3 1 > /dev/null; "$here/ser.sh" 'bash' 1 1 > /dev/null
"$here/ser.sh" 'echo us > /etc/webdesk/keymap' 1 1 > /dev/null
