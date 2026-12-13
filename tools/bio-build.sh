#!/usr/bin/env bash
# Build a BIO C program without `zig build` (Zig 0.15's build runner can't link
# natively on very new macOS SDKs; the riscv32 cross-compile itself is fine).
# Mirrors bio-sim/sw/build.zig exactly: zig cc -S -> clang2rustasm.py --emit-binary.
#
#   tools/bio-build.sh <module-dir>     e.g. tools/bio-build.sh bio/mesh
# Produces <module>/<name>.s, <name>.rs (Xous bio_code! macro) and <name>.bin.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
BIOSIM="${BIOSIM:-$HERE/../ext/bio-sim}"
SW="$BIOSIM/sw"
MOD_DIR="$(cd "$1" && pwd)"; NAME="$(basename "$MOD_DIR")"
ZIG="${ZIG:-python3 -m ziglang}"
# clang2rustasm.py works on <sw>/<name>/; link our module in.
ln -sfn "$MOD_DIR" "$SW/$NAME"
cd "$SW"
RESERVE=""; for r in $(seq 16 31); do RESERVE="$RESERVE+reserve_x$r"; done
FIXED=""; for r in $(seq 16 31); do FIXED="$FIXED -ffixed-x$r"; done
mkdir -p zig-out
$ZIG cc -S -fno-jump-tables -fverbose-asm -o "zig-out/$NAME.s" "$NAME/main.c" \
  -target riscv32-freestanding -mcpu=generic_rv32+zmmul+c$RESERVE \
  -I"$NAME" -Iinclude -std=c11 -Wall -Wextra -ffreestanding -fno-common \
  -ffunction-sections -fdata-sections -Os $FIXED
ZIG_EXE="$(python3 -c 'import ziglang,os;print(os.path.join(os.path.dirname(ziglang.__file__),"zig"))')"
python3 clang2rustasm.py "$NAME" --emit-binary --zig-exe "$ZIG_EXE"
