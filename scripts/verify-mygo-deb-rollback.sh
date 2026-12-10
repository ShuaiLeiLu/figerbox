#!/usr/bin/env bash
# Run in a disposable Debian container with both packages' dependencies installed.
set -euo pipefail
legacy=${1:?expected a released Electron deb}
candidate=${2:?expected a MyGo deb}
[[ -f /.dockerenv && $(id -u) == 0 ]] || { echo 'This test installs packages inside a disposable Docker container.' >&2; exit 2; }
old=$(dpkg-deb -f "$legacy" Package)
new=$(dpkg-deb -f "$candidate" Package)
[[ $old != "$new" && $new == fingerbox-lite ]]
for pkg in "$old" "$new"; do
  if dpkg-query -W "$pkg" >/dev/null 2>&1; then echo "Test requires a fresh container without $pkg" >&2; exit 2; fi
done

dpkg -i "$legacy"
old_files=$(dpkg-query -L "$old")
bundle=$(awk '/\/resources\/runtime\/chrome-bin\/148$/ {sub(/\/148$/, ""); print; exit}' <<<"$old_files")
test -n "$bundle"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
# FingerBox caches are per OS user. Keep these fixtures outside both installations.
data="$work/home/.config/FingerBox"
mkdir -p "$data/BrowserCache/test-profile/Default"
echo '{"roots":{"bookmark_bar":{"children":[]}}}' > "$data/BrowserCache/test-profile/Default/Bookmarks"
sha256sum "$data/BrowserCache/test-profile/Default/Bookmarks" > "$work/bookmarks.sha256"
find "$bundle" -type f -exec sha256sum -- {} + > "$work/kernel.sha256"
test -s "$work/kernel.sha256"
old_app=$(sed -n '\@/resources/app.asar$@p' <<<"$old_files")
old_desktop=$(sed -n '\@/applications/.*\.desktop$@p' <<<"$old_files")
sha256sum "$old_app" "$old_desktop" > "$work/legacy-app.sha256"
check_legacy() {
  sha256sum --quiet -c "$work/bookmarks.sha256"
  sha256sum --quiet -c "$work/kernel.sha256"
  sha256sum --quiet -c "$work/legacy-app.sha256"
  [[ $(dpkg-query -W -f='${Status}' "$old") == 'install ok installed' ]]
}

dpkg -i "$candidate"
host=$(dpkg-query -L "$new" | sed -n '\@/bin/fingerbox-host$@p')
resources=$(dirname "$(dirname "$host")")
check_discovery() {
  local reply
  reply=$(printf '%s\n' '{"id":"upgrade","method":"kernelStatus"}' |
    env -u FINGERBOX_LEGACY_INSTALL_DIR FINGERBOX_DATA_DIR="$data" FINGERBOX_RESOURCES_DIR="$resources" "$host")
  node -e 'const r=JSON.parse(process.argv[1]); const p=r.result?.executablePath;
    if (!r.result?.ready || !p?.startsWith(process.argv[2]+"/") ||
      !r.result.kernels.some(k=>k.major==="148" && k.source==="bundled")) process.exit(1);' "$reply" "$bundle"
}
check_discovery
check_legacy
dpkg -i "$candidate"
check_discovery
dpkg --purge "$new"
test ! -e "$host"
check_legacy
echo "PASS: released $old $(dpkg-deb -f "$legacy" Version), candidate install/reinstall/purge, shared kernel discovery and fixture retention"
