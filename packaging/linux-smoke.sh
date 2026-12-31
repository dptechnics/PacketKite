#!/usr/bin/env bash
# Only for disposable GitHub-hosted Ubuntu runners.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
dist=$(realpath "$1")
deb=("$dist"/*.deb)
test "$(dpkg-deb -f "$deb" Architecture)" = "$(dpkg --print-architecture)"
sudo dpkg -i "$deb"
trap 'sudo dpkg --purge packetkite' EXIT
desktop-file-validate /usr/share/applications/packetkite.desktop
for exe in kite packetkite; do
    cmp "target/release/$exe" "/usr/bin/$exe"
done
if [[ $(uname -m) == x86_64 ]]; then
    temp=$(mktemp -d)
    (
        cd "$temp"
        "$dist"/*.AppImage --appimage-extract >/dev/null
        rpm2cpio "$dist"/*.rpm | cpio -id --quiet
        for exe in kite packetkite; do
            cmp "usr/bin/$exe" "/usr/bin/$exe"
            cmp "squashfs-root/usr/bin/$exe" "/usr/bin/$exe"
        done
    )
fi
export XDG_CONFIG_HOME=$(mktemp -d)
cp fixtures/postman/roundtrip.json "$XDG_CONFIG_HOME/collection.json"
xvfb-run -a bash -eu <<'SMOKE'
packetkite "$XDG_CONFIG_HOME/collection.json" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
window=$(timeout 25 xdotool search --sync --onlyvisible --name PacketKite | head -1)
test -n "$window"
timeout 20 kite --new-window
for i in {1..50}; do
    count=$(xdotool search --onlyvisible --name PacketKite | wc -l)
    if ((count >= 2)); then break; fi
    sleep .2
done
test "$count" -ge 2
grep -E '^(Rss|Private_Clean|Private_Dirty):' "/proc/$pid/smaps_rollup"
cmp fixtures/postman/roundtrip.json "$XDG_CONFIG_HOME/collection.json"
SMOKE
sudo dpkg --purge packetkite
trap - EXIT
test ! -e /usr/bin/packetkite
test ! -e /usr/bin/kite
