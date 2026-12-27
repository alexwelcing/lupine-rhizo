#!/usr/bin/env bash
# Verify the local release binary before running suites that otherwise skip without FTLC.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)

# https://github.com/rysana-os/ftlc/blob/0.4.28/checksums.txt
case "$(uname -sm)" in
  "Linux x86_64") digest=aa745a5c199ed656c109e4dc41fb6d251168a2a8b29cbc4eab0aae382271665c ;;
  "Linux aarch64") digest=fec8eab0f11e528699080b9fb5a4b015d2828ad5bbcffb417e34193aec99351f ;;
  *) echo "Use Linux x86-64 or arm64." >&2; exit 1 ;;
esac
compiler=$(command -v "${FTLC:-ftlc}") || { echo "Set FTLC to the official 0.4.28 binary." >&2; exit 1; }
compiler=$(realpath "$compiler")
printf '%s  %s\n' "$digest" "$compiler" | sha256sum --check --status || {
  echo "FTLC 0.4.28 checksum mismatch." >&2
  exit 1
}
python3 -I -c 'import sys; sys.exit(0 if sys.version_info >= (3, 11) else "Python 3.11+ required")'

upstream=""
if [[ -n ${OPENSTRIKER:-} ]]; then
  upstream=$(realpath "$OPENSTRIKER")
  if [[ $(git -C "$upstream" rev-parse HEAD) != 7c0726b8adb92a072ceff1a818054b1e561969bd ]] ||
     ! git -C "$upstream" diff --quiet HEAD --; then
    echo "Use the pinned OpenStriker checkout with clean tracked files." >&2
    exit 1
  fi
else
  echo "Skipping two optional upstream comparisons. Set OPENSTRIKER to include them."
fi

for suite in test_materials.py loop/test_loop.py test_handoff.py; do
  env -i PATH="$PATH" TMPDIR="${TMPDIR:-/tmp}" FTLC="$compiler" OPENSTRIKER="$upstream" \
    PYTHONDONTWRITEBYTECODE=1 python3 -I -B "$here/$suite" -v
done
