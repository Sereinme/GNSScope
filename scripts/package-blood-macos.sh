#!/usr/bin/env bash
# Package the standalone Blood workbench. The Rune bundle and library keep
# their own identities and are never inspected or updated here.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
name='GNSScope Blood'
identifier=org.gnsscope.blood
bundle="$root/artifacts/$name.app"
binary="$root/target/gnsscope-blood"
case "${1:-}" in
    -h|--help) printf 'Usage: %s [--skip-build]\n' "$0"; exit 0 ;;
    ''|--skip-build) ;;
    *) printf 'Unknown option %s\n' "$1" >&2; exit 2 ;;
esac
if (($# > 1)); then exit 2; fi
if [[ $(uname -s) != Darwin ]]; then echo 'macOS required' >&2; exit 1; fi
version=$(awk -F '"' '/^    version: / {print $2; exit}' blood/desktop/package.blood)
[[ "$version" =~ ^([0-9]+\.[0-9]+\.[0-9]+)-blood\.([0-9]+)$ ]] || { echo 'Invalid Blood preview version' >&2; exit 1; }
short=${BASH_REMATCH[1]}
build="${short}d${BASH_REMATCH[2]}"
toolchain=${BLOOD_TOOLCHAIN_DIR:-$(python3 -c 'from pathlib import Path; import shutil; print(Path(shutil.which("blood")).resolve().parent)')}
mkdir -p "$root/target" "$root/artifacts"
if [[ ${1:-} != --skip-build ]]; then
    (cd blood && blood build gnsscope.main --release --opt 3 --all-errors --frozen -o "$binary") >&2
fi
[[ -x "$binary" && "$("$binary" --version)" == "GNSScope $version" ]] || { echo 'Missing or stale Blood executable' >&2; exit 1; }
minos=$(xcrun vtool -show-build "$binary" | awk '$1=="minos" {print $2; exit}')
[[ -n "$minos" ]] || { echo 'Cannot determine the deployment target' >&2; exit 1; }
scratch=$(mktemp -d "$root/artifacts/.blood.XXXXXXXX")
cleanup() {
    if [[ -e "$scratch/previous.app" && ! -e "$bundle" ]]; then
        mv "$scratch/previous.app" "$bundle" || return 1
    fi
    rm -rf -- "$scratch"
}
trap cleanup EXIT
app="$scratch/$name.app"
contents="$app/Contents"
resources="$contents/Resources"
mkdir -p "$contents/MacOS" "$resources/Blood" "$scratch/Workbench.iconset"
install -m 755 "$binary" "$contents/MacOS/GNSScope"
plist="$contents/Info.plist"
install -m 644 packaging/macos/Info.plist.in "$plist"
plutil -replace CFBundleName -string "$name" "$plist"
plutil -replace CFBundleDisplayName -string "$name" "$plist"
plutil -replace CFBundleIdentifier -string "$identifier" "$plist"
plutil -replace CFBundleShortVersionString -string "$short" "$plist"
plutil -replace CFBundleVersion -string "$build" "$plist"
plutil -replace LSMinimumSystemVersion -string "$minos" "$plist"
plutil -lint "$plist" >&2
xcrun swift -module-cache-path "$root/target/SwiftModules" crates/gnsscope/macos/WorkbenchIcon.swift "$scratch/Workbench.iconset" >&2
iconutil -c icns -o "$resources/Workbench.icns" "$scratch/Workbench.iconset"
install -m 644 blood/paper/OFL.txt licenses/PocketSDR-BSD-2-Clause.txt "$resources/"
for notice in LICENSE THIRD-PARTY-NOTICES.md UNICODE-LICENSE.txt; do
    install -m 644 "$toolchain/$notice" "$resources/Blood/"
done
codesign --force --sign - --timestamp=none "$app" >&2
codesign --verify --strict --deep "$app" >&2
[[ "$("$contents/MacOS/GNSScope" --version)" == "GNSScope $version" ]]
if [[ -e "$bundle" || -L "$bundle" ]]; then
    if [[ -L "$bundle" || $(plutil -extract CFBundleIdentifier raw "$bundle/Contents/Info.plist") != "$identifier" ]]; then
        printf 'Refusing to replace an unrelated bundle at %s\n' "$bundle" >&2
        exit 1
    fi
    mv "$bundle" "$scratch/previous.app"
fi
mv "$app" "$bundle"
printf '%s\n' "$bundle"
