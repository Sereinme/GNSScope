#!/bin/bash
# Run from the repository root. Every replay gets a fresh directory.
set -euo pipefail
set -C
base=target/rc070/signals
export CARGO_TARGET_DIR="$base/build"
python=${PYTHON:-python3}
export S1_REFERENCE="$base/pocket.py"
case "$#:${1:-}" in
    0:|1:--fetch-reference) ;;
    2:--reference) export S1_REFERENCE="$2"; shift 2 ;;
    *)
        echo 'Usage: bash scripts/s1_replay.sh [--reference PATH | --fetch-reference]' >&2
        exit 2 ;;
esac
mkdir -p "$base"
"$python" -B scripts/s1_reference.py "$@"
run=$(mktemp -d "$base/replay.XXXXXXXX")
export S1_RUN="${run##*/}"
echo "$run"
trap 'echo "S1 FAIL at $stage ($run)" >&2' ERR
stage=inputs
shasum -a 256 data/labsat4/File_L{2C,5}.dat > "$run/inputs.sha256"
"$python" -B scripts/s1_verify.py --preflight "$run"
for stage in controls signals windows continuity cnav i5; do
    "$python" -B "scripts/s1_${stage}.py" > "$run/$stage.log" 2>&1 || {
        cat "$run/$stage.log" >&2
        echo "S1 FAIL at $stage ($run)" >&2
        exit 1
    }
done
stage=verification
"$python" -B scripts/s1_verify.py "$run" > "$run/summary.md" 2>&1 || {
    cat "$run/summary.md" >&2
    exit 1
}
cat "$run/summary.md"
