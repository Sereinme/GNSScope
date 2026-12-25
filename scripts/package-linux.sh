#!/usr/bin/env bash

set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repository_root="$(cd "${script_dir}/.." && pwd)"
skip_build=false

usage() {
    printf 'Usage: %s [--skip-build]\n' "$0"
}

while (($# > 0)); do
    case "$1" in
        --skip-build)
            skip_build=true
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            printf 'Unknown argument: %s\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done

cd "${repository_root}"

if [[ "${skip_build}" == false ]]; then
    cargo build --release --locked -p gnsscope --target-dir target
fi

version="$(awk -F '"' '/^version = / { print $2; exit }' crates/gnsscope/Cargo.toml)"
binary_path="${repository_root}/target/release/gnsscope"
dist_dir="${repository_root}/target/release/dist"
package_root="${repository_root}/target/release/package/linux/GNSScope-${version}"
deb_root="${repository_root}/target/release/package/deb"

if [[ -z "${version}" ]]; then
    printf 'Unable to read Rune version\n' >&2
    exit 1
fi
if [[ ! -x "${binary_path}" ]]; then
    printf 'GNSScope binary not found: %s\n' "${binary_path}" >&2
    exit 1
fi
for command_name in dpkg-deb objdump tar; do
    if ! command -v "${command_name}" >/dev/null 2>&1; then
        printf 'Required command not found: %s\n' "${command_name}" >&2
        exit 1
    fi
done

if ! LC_ALL=C objdump -f "${binary_path}" | grep -q 'file format elf64-x86-64$'; then
    printf 'Expected an x86-64 ELF binary for the amd64 package\n' >&2
    exit 1
fi
# libc6 also ships libm and the loader. Include their version needs, skipping weak references.
glibc_min="$(LC_ALL=C objdump -p "${binary_path}" |
    awk '$2 == "0x00" && $NF ~ /^GLIBC_[0-9]+(\.[0-9]+)+$/ { print substr($NF, 7) }' |
    sort -V | tail -n 1)"
if [[ -z "${glibc_min}" ]]; then
    printf 'No required GLIBC version found in %s\n' "${binary_path}" >&2
    exit 1
fi

install_desktop() {
    local share="$1/share"
    install -Dm 644 packaging/linux/io.gnsscope.desktop "${share}/applications/io.gnsscope.desktop"
    install -Dm 644 crates/gnsscope/assets/GNSScope.svg "${share}/icons/hicolor/scalable/apps/io.gnsscope.svg"
    install -Dm 644 crates/gnsscope/assets/GNSScope-256.png "${share}/icons/hicolor/256x256/apps/io.gnsscope.png"
}

rm -rf "${package_root}" "${deb_root}"
mkdir -p "${dist_dir}" "${package_root}/bin"
install -m 755 "${binary_path}" "${package_root}/bin/gnsscope"
install_desktop "${package_root}"
install -m 644 README.md README.zh-CN.md GUIDE.md GUIDE.zh-CN.md "${package_root}/"
install -d "${package_root}/licenses"
install -m 644 licenses/*.txt "${package_root}/licenses/"

archive_path="${dist_dir}/GNSScope-v${version}-linux-x86_64.tar.gz"
rm -f "${archive_path}"
tar -C "$(dirname "${package_root}")" -czf "${archive_path}" "$(basename "${package_root}")"

mkdir -p "${deb_root}/DEBIAN" "${deb_root}/usr/bin" "${deb_root}/usr/share/doc/gnsscope"
install -m 755 "${binary_path}" "${deb_root}/usr/bin/gnsscope"
install_desktop "${deb_root}/usr"
install -m 644 README.md README.zh-CN.md GUIDE.md GUIDE.zh-CN.md licenses/*.txt "${deb_root}/usr/share/doc/gnsscope/"

cat >"${deb_root}/DEBIAN/control" <<EOF
Package: gnsscope
Version: ${version/-dev/~dev}
Section: science
Priority: optional
Architecture: amd64
Maintainer: GNSScope contributors
Depends: libc6 (>= ${glibc_min}), libfontconfig1, libgcc-s1, libvulkan1, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxkbcommon0
Description: Offline software receiver for GPS L1 C/A, L2C and L5 recordings
 GNSScope processes one signal at a time from recorded I/Q samples.
 L1 C/A also supports real samples. The desktop workbench displays
 acquisition, tracking, navigation messages, observables and PVT solutions.
EOF

deb_path="${dist_dir}/GNSScope-v${version}-linux-x86_64.deb"
rm -f "${deb_path}"
dpkg-deb --build --root-owner-group "${deb_root}" "${deb_path}" >/dev/null

printf '%s\n%s\n' "${archive_path}" "${deb_path}"
