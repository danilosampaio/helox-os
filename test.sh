#!/usr/bin/env bash
# Every test that runs on the build machine, one after another, and a line for each part:
#   ./test.sh            the desktop, the bridge, the installer, the updater, the Wayland host, the wireless crates,
#                        and the file system's own tests with our changes (when Redox's tree is fetched)
#   ./test.sh --vm IMAGE [--disk harddrive.img]
#                        and then another system's btrfs and ext4 made smaller and judged by Linux itself
#                        (vmtest/btrfs-linux.sh, vmtest/ext4-linux.sh), the tests in a virtual machine
#                        started from that live image, and the power cuts on an installed system's disk
#                        (vmtest/suite.py; minutes, not seconds)
set -euo pipefail
cd "$(dirname "$0")"
failed=()
part() {
    local name="$1"; shift
    printf '%-40s' "$name"
    if out="$("$@" 2>&1)"; then
        echo "ok   $(grep -Eo '(pass|passed) [0-9]+|[0-9]+ passed' <<<"$out" | grep -Eo '[0-9]+' | paste -sd+ | bc 2>/dev/null || true) tests"
    else
        echo "FAILED"
        printf '%s\n' "$out" | tail -n 30 | sed 's/^/    /'
        failed+=("$name")
    fi
}
part "desktop (shell)" bash -c 'cd shell && npm test --silent'
part "bridge" bash -c 'cd bridge && cargo test --quiet'
part "installer" bash -c 'cd installer && cargo test --quiet'
part "updater (helox-update)" python3 vmtest/updater.py
part "Wayland host (wayland/hosttest)" bash -c 'cd wayland/hosttest && cargo test --quiet'
part "WPA2 (wifi/wpa)" bash -c 'cd wifi/wpa && cargo test --quiet'
part "802.11 frames (wifi/ieee80211)" bash -c 'cd wifi/ieee80211 && cargo test --quiet'
part "wireless driver (iwlwifid/hosttest)" bash -c 'cd wifi/iwlwifid/hosttest && cargo test --quiet'
if [ -d redox/recipes/core/redoxfs/source ]; then
    part "file system (redoxfs + our patches)" bash -c 'cd redox/recipes/core/redoxfs/source && cargo test --quiet --features std,log --lib'
    # Every patch applies in order to its revision, and no source has edits that no patch keeps.
    part "our patches to Redox (patches.py)" bash -c './patches.py check && ./patches.py status'
else
    echo "file system (redoxfs)                   skipped: Redox's tree is not fetched (./build-image.sh does it)"
fi
if [ "${1:-}" = --vm ]; then
    shift
    part "a btrfs made smaller (Linux in a VM)" vmtest/btrfs-linux.sh
    part "an ext4 made smaller (Linux in a VM)" vmtest/ext4-linux.sh
    echo "in a VM ($*):"
    python3 vmtest/suite.py "$@" || failed+=("in a VM")
fi
if [ ${#failed[@]} -gt 0 ]; then
    echo "failed: ${failed[*]}"
    exit 1
fi
