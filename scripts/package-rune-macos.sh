#!/usr/bin/env bash
# Keep the local workbench path and registry overrides used by the preview checks.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
exec "$here/package-macos.sh" --local -- "$@"
