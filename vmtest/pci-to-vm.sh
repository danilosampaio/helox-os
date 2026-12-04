#!/usr/bin/env bash
# Hands a PCI card of this machine to a VM, or gives it back to Linux. As root:
#   sudo vmtest/pci-to-vm.sh take 0000:63:00.0     Linux lets go of the card; QEMU may then be given it
#   sudo vmtest/pci-to-vm.sh give 0000:63:00.0     Linux's own driver takes it again
# For testing a Redox driver on the real card. The card must be alone in its IOMMU group, and the machine
# needs another way to the network meanwhile.
set -euo pipefail

what="$1"
card="/sys/bus/pci/devices/$2"
[ -d "$card" ] || { echo "no such card: $2" >&2; exit 1; }

if [ -e "$card/driver" ]; then
    echo "$2" > "$card/driver/unbind"
fi
case "$what" in
    take)
        modprobe vfio-pci
        echo vfio-pci > "$card/driver_override"
        echo "$2" > /sys/bus/pci/drivers_probe
        # Whoever called sudo starts the VM, so the card's group is made theirs.
        chown "${SUDO_USER:?run this with sudo}" "/dev/vfio/$(basename "$(readlink "$card/iommu_group")")"
        ;;
    give)
        echo > "$card/driver_override"
        echo "$2" > /sys/bus/pci/drivers_probe
        ;;
    *) echo "take or give?" >&2; exit 1 ;;
esac
echo "$2: $(basename "$(readlink "$card/driver" 2>/dev/null || echo none)")"
