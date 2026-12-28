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

if [[ "${skip_build}" == true ]]; then
    bundle_path="$("${script_dir}/package-macos.sh" --skip-build)"
else
    bundle_path="$("${script_dir}/package-macos.sh")"
fi

version="$(awk -F '"' '/^version = / { print $2; exit }' crates/gnsscope/Cargo.toml)"
architecture="$(uname -m)"
dist_dir="${repository_root}/target/release/dist"
dmg_path="${dist_dir}/GNSScope-v${version}-macos-${architecture}.dmg"

if [[ -z "${version}" ]]; then
    printf 'Unable to read Rune version\n' >&2
    exit 1
fi
if [[ ! -d "${bundle_path}" ]]; then
    printf 'GNSScope application bundle not found: %s\n' "${bundle_path}" >&2
    exit 1
fi
if [[ -d "${dmg_path}" ]]; then
    printf 'DMG destination is a directory: %s\n' "${dmg_path}" >&2
    exit 1
fi

mkdir -p "${dist_dir}"
scratch="$(mktemp -d "${dist_dir}/.dmg.XXXXXX")"
trap 'rm -rf "${scratch}"' EXIT
staging_dir="${scratch}/contents"
mkdir "${staging_dir}"
ditto "${bundle_path}" "${staging_dir}/GNSScope.app"
ln -s /Applications "${staging_dir}/Applications"

# A busy create can leave an incomplete image. Keep each attempt private
# and replace the previous DMG only after the new image verifies.
for attempt in 1 2 3; do
    image="${scratch}/attempt-${attempt}.dmg"
    status=0
    LC_ALL=C hdiutil create -volname GNSScope -srcfolder "${staging_dir}" -format UDZO "${image}" \
        >/dev/null 2>"${scratch}/create.log" || status=$?
    cat "${scratch}/create.log" >&2
    if (( status == 0 )); then
        break
    fi
    # Recent macOS versions can print a deprecation warning before the error.
    if [[ ${attempt} == 3 || "$(tail -n 1 "${scratch}/create.log")" != 'hdiutil: create failed - Resource busy' ]]; then
        exit "${status}"
    fi
    printf 'DMG creation attempt %d of 3 failed, retrying in %d s\n' "${attempt}" "${attempt}" >&2
    sleep "${attempt}"
done
hdiutil verify "${image}" >/dev/null
mv -f "${image}" "${dmg_path}"

printf '%s\n' "${dmg_path}"
