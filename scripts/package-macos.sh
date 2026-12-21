#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
profile=release
skip=false
local_app=false
while (($#)); do
    case "$1" in
        --debug) profile=debug ;;
        --skip-build) skip=true ;;
        --local) local_app=true ;;
        -h|--help)
            printf 'Usage: %s [--debug] [--skip-build] [--local] [-- cargo options]\n' "$0"
            exit 0 ;;
        --) shift; break ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
    shift
done

build="$root/target/$profile"
bundle="$build/bundle/osx/GNSScope.app"
if [[ "$local_app" == true ]]; then
    bundle="$root/artifacts/GNSScope Workbench.app"
fi
if [[ "$skip" == false ]]; then
    cargo_options=(--locked -p gnsscope --target-dir "$root/target")
    if [[ "$profile" == release ]]; then
        cargo_options+=(--release)
    fi
    cargo build "${cargo_options[@]}" "$@" >&2
fi
version="$(awk -F '"' '/^version = / {print $2; exit}' crates/gnsscope/Cargo.toml)"
[[ -n "$version" && -x "$build/gnsscope" ]] || { echo 'Missing version or executable for gnsscope' >&2; exit 1; }

# Assemble from an empty directory so an older application cannot leak into a DMG.
mkdir -p "$(dirname "$bundle")"
scratch="$(mktemp -d "$build/bundle-build.XXXXXX")"
trap 'rm -rf "$scratch"' EXIT
contents="$scratch/GNSScope.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$build/gnsscope" "$contents/MacOS/GNSScope"
plist="$contents/Info.plist"
install -m 644 packaging/macos/Info.plist.in "$plist"
# Bundle versions use Apple's numeric format. Keep the full Cargo version in the DMG name.
short_version="${version%%[-+]*}"
build_version="$short_version"
if [[ "$version" =~ -dev(\.([1-9][0-9]*))?$ ]]; then
    build_version="${short_version}d${BASH_REMATCH[2]:-1}"
fi
plutil -replace CFBundleShortVersionString -string "$short_version" "$plist"
plutil -replace CFBundleVersion -string "$build_version" "$plist"
if [[ "$local_app" == true ]]; then
    plutil -replace CFBundleDisplayName -string 'GNSScope Workbench' "$plist"
    plutil -replace CFBundleName -string 'GNSScope Workbench' "$plist"
fi
mkdir -p "$scratch/Workbench.iconset"
xcrun swift -module-cache-path "$root/target/SwiftModules" crates/gnsscope/macos/WorkbenchIcon.swift "$scratch/Workbench.iconset" >&2
iconutil -c icns -o "$contents/Resources/Workbench.icns" "$scratch/Workbench.iconset" >&2
install -m 644 licenses/rune-*.txt "$contents/Resources/"
plutil -lint "$plist" >&2
codesign --force --sign - --timestamp=none "$scratch/GNSScope.app" >&2
codesign --verify --deep --strict "$scratch/GNSScope.app" >&2
if [[ -e "$bundle" ]]; then mv "$bundle" "$scratch/previous.app"; fi
if ! mv "$scratch/GNSScope.app" "$bundle"; then
    if [[ -d "$scratch/previous.app" ]]; then mv "$scratch/previous.app" "$bundle"; fi
    exit 1
fi
printf '%s\n' "$bundle"
