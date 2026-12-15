#!/usr/bin/env bash
# Flash the mesh-enabled Xous image onto a Dabao sitting in its boot1 bootloader.
#
#   tools/flash.sh [firmware-dir]
#
# firmware-dir holds loader.uf2, xous.uf2 and apps.uf2: either your own build
# (<xous-core>/target/riscv32imac-unknown-xous-elf/release) or the tested
# images from this repo's GitHub release, unpacked into firmware/ (the default).
#
# Plug the Dabao in (it enters boot1 and mounts a BAOCHIP drive), then run this.
# It checks hashes when the directory has a SHA256SUMS (the release images do;
# a fresh build won't match them), copies the .uf2 files in order, syncs, tells
# boot1 to boot, and waits for the Xous console to answer `ver xous`.
#
# WARNING: a developer-signed image runs only in developer mode; entering
# developer mode erases the chip's factory secrets. Test secrets only.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
FW="${1:-$HERE/firmware}"
VOL="${BAOCHIP_VOLUME:-/Volumes/BAOCHIP}"
PY="${PYTHON:-python3}"

for f in loader.uf2 xous.uf2 apps.uf2; do
    [ -f "$FW/$f" ] || { echo "missing $FW/$f (build it, or download the release images)" >&2; exit 1; }
done
if [ -f "$FW/SHA256SUMS" ]; then
    (cd "$FW" && shasum -a 256 -c SHA256SUMS)
else
    echo "no SHA256SUMS in $FW: flashing without a hash check"
fi

wait_for() { # wait_for <test-expr> <what> <seconds>
    for _ in $(seq 1 $(( $3 * 4 ))); do eval "$1" && return 0; sleep 0.25; done
    echo "timed out waiting for $2" >&2; return 1
}

wait_for "[ -d '$VOL' ]" "the $VOL drive (is the board plugged in, in boot1?)" 30
for f in loader.uf2 xous.uf2 apps.uf2; do
    wait_for "[ -d '$VOL' ]" "$VOL" 30
    echo "copying $f"
    cp -X "$FW/$f" "$VOL/"      # -X: the UF2 drive rejects macOS extended attributes
    sync
    sleep 1
done

PORT="$(ls /dev/cu.usbmodem* 2>/dev/null | head -1)"
echo "booting via boot1 console on $PORT"
"$PY" "$HERE/tools/dabao_term.py" "$PORT" "boot" --wait 1 >/dev/null 2>&1 || true   # port drops as it reboots

wait_for "ls /dev/cu.usbmodem* >/dev/null 2>&1 && ! [ -d '$VOL' ]" "the Xous console" 30
sleep 1
PORT="$(ls /dev/cu.usbmodem* | head -1)"
"$PY" "$HERE/tools/dabao_term.py" "$PORT" "ver xous" --wait 2
