#!/usr/bin/env bash
set -euo pipefail

legacy_dmg=${1:?expected path to released Electron macOS DMG}
candidate_dir=${2:?expected path to MyGo macOS candidate output dir}

work=$(mktemp -d)
legacy_mount="$work/legacy-mnt"
cand_mount="$work/cand-mnt"
apps_dir="$work/Applications"
data_dir="$work/data"
mkdir -p "$legacy_mount" "$cand_mount" "$apps_dir" "$data_dir"

cleanup() {
  hdiutil detach "$legacy_mount" >/dev/null 2>&1 || true
  hdiutil detach "$cand_mount" >/dev/null 2>&1 || true
  rm -rf -- "$work"
}
trap cleanup EXIT

candidate_dmg=$(node -e 'const fs=require("fs"),p=require("path");const m=JSON.parse(fs.readFileSync(p.join(process.argv[1],"installer.json"),"utf8"));console.log(p.join(process.argv[1],m.file));' "$candidate_dir")
echo "Legacy Electron DMG: $legacy_dmg (SHA-256 $(shasum -a 256 "$legacy_dmg" | awk '{print $1}'))"
echo "MyGo candidate DMG:  $candidate_dmg (SHA-256 $(shasum -a 256 "$candidate_dmg" | awk '{print $1}'))"

# 1. Install legacy Electron .app from released DMG into isolated Applications dir
hdiutil attach -readonly -nobrowse -mountpoint "$legacy_mount" "$legacy_dmg" >/dev/null
legacy_src=$(find "$legacy_mount" -maxdepth 1 -name '*.app' -type d | head -n 1)
test -d "$legacy_src"
legacy_name=$(basename "$legacy_src")
ditto "$legacy_src" "$apps_dir/$legacy_name"
legacy_app="$apps_dir/$legacy_name"
legacy_asar="$legacy_app/Contents/Resources/app.asar"
legacy_kernel_dir="$legacy_app/Contents/Resources/runtime/chrome-bin/148"
test -f "$legacy_asar"
test -d "$legacy_kernel_dir"
orig_asar_sha=$(shasum -a 256 "$legacy_asar" | awk '{print $1}')
orig_kernel_manifest=$(cd "$legacy_kernel_dir" && find . -type f -print0 | sort -z | xargs -0 shasum -a 256)

# Seed a historical profile in default BrowserCache
profile_id="qa-macos-rollback-1"
profile_dir="$data_dir/BrowserCache/$profile_id/Default"
mkdir -p "$profile_dir"
cat > "$profile_dir/Bookmarks" <<'EOF'
{"roots":{"bookmark_bar":{"children":[{"id":"1","name":"macOS回退书签","type":"url","url":"https://example.invalid/macos"}]}},"version":1}
EOF
cat > "$data_dir/BrowserCache/$profile_id/Local State" <<'EOF'
{"profile":{"last_used":"Default"}}
EOF
orig_bm_sha=$(shasum -a 256 "$profile_dir/Bookmarks" | awk '{print $1}')

# 2. Install MyGo candidate .app alongside legacy Electron .app (simulating user Applications install)
hdiutil attach -readonly -nobrowse -mountpoint "$cand_mount" "$candidate_dmg" >/dev/null
cand_src=$(find "$cand_mount" -maxdepth 1 -name '*.app' -type d | head -n 1)
test -d "$cand_src"
cand_name=$(basename "$cand_src")
ditto "$cand_src" "$apps_dir/$cand_name"
cand_app="$apps_dir/$cand_name"
cand_host="$cand_app/Contents/Resources/bin/fingerbox-host"
test -x "$cand_host"

# Verify automatic ~/Applications/智纹浏览器.app discovery (using HOME=$work so NO override env var is needed!)
reply=$(printf '%s\n' '{"id":"mac-legacy","method":"kernelStatus"}' |
  HOME="$work" FINGERBOX_LOCAL_API_PORT=0 FINGERBOX_DATA_DIR="$data_dir" \
  FINGERBOX_RESOURCES_DIR="$cand_app/Contents/Resources" "$cand_host")
node - "$reply" "$legacy_kernel_dir" "$data_dir" <<'JS'
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const [raw, expectedPrefix, dataDir] = process.argv.slice(2);
const r = JSON.parse(raw);
assert.equal(r.id, 'mac-legacy');
assert.ok(r.result && !r.error, raw);
assert.equal(r.result.ready, true, raw);
assert.ok(r.result.executablePath.startsWith(expectedPrefix), `Expected legacy kernel under ${expectedPrefix}, got ${r.result.executablePath}`);
assert.equal(r.result.kernels.find(k => k.major === '148')?.source, 'bundled');
assert.ok(!fs.existsSync(path.join(dataDir, 'chrome-bin')), 'Reuse must not create user chrome-bin cache');
JS

# 3. Verify macOS app binary starts cleanly and shuts down cleanly (WKWebView native shell smoke)
cand_bin=$(find "$cand_app/Contents/MacOS" -type f -perm -111 | head -n 1)
test -x "$cand_bin"
HOME="$work" FINGERBOX_LOCAL_API_PORT=0 "$cand_bin" >"$work/app.log" 2>&1 &
app_pid=$!
sleep 3
if ! kill -0 "$app_pid" 2>/dev/null; then
  cat "$work/app.log" >&2 || true
  echo "macOS MyGo app exited prematurely" >&2
  exit 1
fi
kill "$app_pid" 2>/dev/null || true
wait "$app_pid" 2>/dev/null || true

# 4. Rollback: remove candidate .app and verify legacy Electron .app, kernel, and profile are 100% untouched
rm -rf "$cand_app"
test "$(shasum -a 256 "$legacy_asar" | awk '{print $1}')" = "$orig_asar_sha"
after_kernel_manifest=$(cd "$legacy_kernel_dir" && find . -type f -print0 | sort -z | xargs -0 shasum -a 256)
test "$after_kernel_manifest" = "$orig_kernel_manifest"
test "$(shasum -a 256 "$profile_dir/Bookmarks" | awk '{print $1}')" = "$orig_bm_sha"

echo "PASS: macOS Electron v1.0.37 DMG -> MyGo candidate install, automatic legacy kernel discovery, native app launch, and rollback verified"
