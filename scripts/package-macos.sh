#!/usr/bin/env bash
# Build Rune by default. The old layout fixtures explicitly select GPUI.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
profile=release
package=gnsscope
skip=false
local_app=false
while (($#)); do
    case "$1" in
        --debug) profile=debug ;;
        --skip-build) skip=true ;;
        --gpui) package=gnss-gui ;;
        --local) local_app=true ;;
        -h|--help)
            printf 'Usage: %s [--debug] [--skip-build] [--gpui | --local] [-- cargo options]\n' "$0"
            exit 0 ;;
        --) shift; break ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
    shift
done

build="$root/target/$profile"
bundle="$build/bundle/osx/GNSScope.app"
manifest=spikes/rune/Cargo.toml
executable=GNSScope
if [[ "$package" == gnss-gui ]]; then
    [[ "$local_app" == false ]] || { echo 'Choose either --gpui or --local' >&2; exit 2; }
    bundle="$build/bundle/osx/GNSScope-GPUI.app"
    manifest=crates/gnss-gui/Cargo.toml
    executable=gnss-gui
elif [[ "$local_app" == true ]]; then
    bundle="$root/artifacts/GNSScope Workbench.app"
fi
if [[ "$skip" == false ]]; then
    if [[ "$profile" == release ]]; then
        cargo build --locked --release -p "$package" --target-dir "$root/target" "$@" >&2
    else
        cargo build --locked -p "$package" --target-dir "$root/target" "$@" >&2
    fi
fi
version="$(awk -F '"' '/^version = / {print $2; exit}' "$manifest")"
[[ -n "$version" && -x "$build/$package" ]] || { echo "Missing version or executable for $package" >&2; exit 1; }

# Assemble from an empty directory so an older application cannot leak into a DMG.
mkdir -p "$(dirname "$bundle")"
scratch="$(mktemp -d "$build/bundle-build.XXXXXX")"
trap 'rm -rf "$scratch"' EXIT
contents="$scratch/GNSScope.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$build/$package" "$contents/MacOS/$executable"
plist="$contents/Info.plist"
install -m 644 packaging/macos/Info.plist.in "$plist"
plutil -replace CFBundleExecutable -string "$executable" "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
if [[ "$package" == gnsscope ]]; then
    plutil -replace CFBundleIdentifier -string org.gnsscope.workbench "$plist"
    plutil -insert CFBundleIconFile -string Workbench.icns "$plist"
    if [[ "$local_app" == true ]]; then
        plutil -replace CFBundleDisplayName -string 'GNSScope Workbench' "$plist"
        plutil -replace CFBundleName -string 'GNSScope Workbench' "$plist"
    fi
    mkdir -p "$scratch/Workbench.iconset"
    xcrun swift -module-cache-path "$root/target/SwiftModules" spikes/rune/macos/WorkbenchIcon.swift "$scratch/Workbench.iconset" >&2
    iconutil -c icns -o "$contents/Resources/Workbench.icns" "$scratch/Workbench.iconset" >&2
    install -m 644 licenses/rune-*.txt "$contents/Resources/"
fi
plutil -lint "$plist" >&2
codesign --force --sign - --timestamp=none "$scratch/GNSScope.app" >&2
codesign --verify --deep --strict "$scratch/GNSScope.app" >&2
if [[ -e "$bundle" ]]; then mv "$bundle" "$scratch/previous.app"; fi
if ! mv "$scratch/GNSScope.app" "$bundle"; then
    if [[ -d "$scratch/previous.app" ]]; then mv "$scratch/previous.app" "$bundle"; fi
    exit 1
fi
printf '%s\n' "$bundle"
