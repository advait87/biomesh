#!/usr/bin/env bash
# Rebuild the BIO program and copy it into the xous-core fork (bio-lib/src/c/mesh).
# biomesh/bio/mesh is the source of truth; the xous copy is generated.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
XOUS="${XOUS:-$HERE/../ext/xous-core}"
"$HERE/tools/bio-build.sh" "$HERE/bio/mesh"
cp "$HERE/bio/mesh/main.c" "$HERE/bio/mesh/mesh.rs" "$XOUS/libs/bio-lib/src/c/mesh/"
echo "synced mesh BIO program into $XOUS/libs/bio-lib/src/c/mesh/"
