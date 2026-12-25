#!/bin/bash
# From the repository root, exercise a clean start without touching any prior run.
set -euo pipefail
set -C
repo=$PWD
fixtures=$(cd "${GNSSCOPE_QA_FIXTURES:-.}" && pwd -P)
unset GNSSCOPE_QA_FIXTURES S1_OUTPUT
PYTHON=$("${PYTHON:-python3}" -B -c 'import sys; print(sys.executable)')
export PYTHON
case "$#:${1:-}" in
    0:) set -- --reference "$fixtures/target/rc070/signals/pocket.py" ;;
    2:--reference) [[ $2 == /* ]] || set -- --reference "$repo/$2" ;;
    1:--fetch-reference) ;;
    *) echo 'Usage: bash scripts/s1_first_run.sh [--reference PATH | --fetch-reference]' >&2; exit 2 ;;
esac
base=target/rc070/signals
mkdir -p "$base"
testroot=$(mktemp -d "$base/first-run.XXXXXXXX")
echo "$testroot"
cd "$testroot"
mkdir -p data/labsat4 scripts
ln -s "$repo"/scripts/s1_*.{py,sh} scripts/
ln -s "$fixtures"/data/labsat4/File_L{2C,5}.dat data/labsat4/
[[ ! -e target ]]
if bash scripts/s1_replay.sh > offline.log 2>&1; then
    echo 'Unexpected success without a reference' >&2
    exit 1
fi
grep -F 'missing. Use --reference' offline.log
[[ ! -e "$base/pocket.py" && ! -e "$base/inputs.sha256" ]]
bash scripts/s1_replay.sh "$@"
[[ ! -e "$base/inputs.sha256" ]]
"$PYTHON" -B scripts/s1_verify.py "$base"/replay.* > recheck.md
cmp "$base"/replay.*/summary.md recheck.md
