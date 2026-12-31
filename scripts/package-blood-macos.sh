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
# Opening a recording can also require access to its INI and navigation
# files. Give macOS a reason for the request in both workbench languages.
mkdir -p "$resources/en.lproj" "$resources/zh-Hans.lproj"
english="$resources/en.lproj/InfoPlist.strings"
chinese="$resources/zh-Hans.lproj/InfoPlist.strings"
plutil -create binary1 "$english"
plutil -create binary1 "$chinese"
describe_file_access() {
    local key="NS${1}UsageDescription"
    local en="GNSScope reads recordings and companion files $2 and saves results there when you choose that location."
    local zh="GNSScope 需要访问$3，以便读取你选择的录制和配套文件，并在你指定的位置保存结果。"
    plutil -insert "$key" -string "$en" "$plist"
    plutil -insert "$key" -string "$en" "$english"
    plutil -insert "$key" -string "$zh" "$chinese"
}
describe_file_access DesktopFolder 'on your desktop' '桌面'
describe_file_access DocumentsFolder 'in your Documents folder' '“文稿”文件夹'
describe_file_access DownloadsFolder 'in your Downloads folder' '“下载”文件夹'
describe_file_access NetworkVolumes 'on network volumes' '网络卷'
describe_file_access RemovableVolumes 'on removable drives' '可移动存储设备'
plutil -lint "$english" "$chinese" >&2
plutil -lint "$plist" >&2
# Keep Swift's SDK-specific module cache local to this invocation. A stale
# module from a previous Xcode installation can crash the icon renderer.
xcrun swift -module-cache-path "$scratch/SwiftModules" crates/gnsscope/macos/WorkbenchIcon.swift "$scratch/Workbench.iconset" >&2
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
