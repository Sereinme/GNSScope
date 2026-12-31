#!/usr/bin/env bash
# Run under gnsscope-storage from the repository root, on Linux with GTK3,
# Xvfb, xauth, xclip and xdotool. Never drive the interactive display.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/target/qa"
work=$(mktemp -d "$root/target/qa/blood-panels-XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cp -R "$root/blood" "$work/blood"
cp "$root/scripts/blood_panels_linux.blood" "$work/blood/desktop/main.blood"
clang -std=c17 -Wall -Wextra -Werror -fsyntax-only "$root"/blood/desktop/native/*_linux.c
clang -std=c17 -Wall -Wextra -Werror "$root/scripts/blood_drop_linux.c" -lxcb -o "$work/source"
cd "$work/blood"
blood build gnsscope.main --release --opt 3 --frozen --all-errors -o "$work/check"
cd "$work"
touch preset.JSON
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
export GDK_BACKEND=x11 GSETTINGS_BACKEND=memory HOME="$work" XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config"
export XDG_CACHE_HOME="$work/cache" XDG_RUNTIME_DIR="$work/run" GTK_USE_PORTAL=0
mkdir -m 700 "$XDG_RUNTIME_DIR"
xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' timeout 45 bash -euo pipefail <<'SH'
printf 'file:///tmp/%%E6%%B5%%8B%%E9%%87%%8F%%20%%231.ini\r\nfile://localhost/tmp/%%E6%%B5%%8B%%E9%%87%%8F%%20%%231.LS4\r\n' | xclip -selection clipboard -t text/uri-list -i
G_DEBUG=fatal-criticals ./check "$PWD" &
child=$!
trap 'kill "$child" 2>/dev/null || true' EXIT
focus() {
    local id
    id=$(timeout 10 xdotool search --sync --onlyvisible --name "^GNSScope $1$") || { wait "$child"; exit 10; }
    xdotool windowfocus --sync "$id" sleep 0.3
}
focus Open
# Paste the path as one edit. Synthesizing every slash and letter can send
# queued key events to GTK's completion popup after it has been destroyed.
printf '%s' "$PWD/preset.JSON" | xclip -selection clipboard -t UTF8_STRING -i
xdotool key ctrl+l sleep 0.3 key ctrl+v sleep 0.5 key --delay 0 Return
focus Save
xdotool key --delay 0 Return
focus Cancel
xdotool key --delay 0 Escape
id=$(timeout 15 xdotool search --sync --onlyvisible --name '^GNSScope$')
./source "$id"
wait "$child"
trap - EXIT
test ! -e '测量 1.csv'
SH
