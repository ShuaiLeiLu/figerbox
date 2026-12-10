#!/usr/bin/env bash
set -euo pipefail

dir=${1:?expected a MyGo candidate output directory}
dir=$(cd "$dir" && pwd)
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
offline=false
if [[ ${2:-} == --offline ]]; then offline=true; fi
work=$(mktemp -d)
mounted=false
kernel_fixture_pid=
shell_pid=
cleanup() {
  if [[ -n $shell_pid ]]; then
    kill "$shell_pid" 2>/dev/null || true
    wait "$shell_pid" 2>/dev/null || true
  fi
  if [[ -n $kernel_fixture_pid ]]; then
    kill "$kernel_fixture_pid" 2>/dev/null || true
    wait "$kernel_fixture_pid" 2>/dev/null || true
  fi
  if [[ $mounted == true ]]; then hdiutil detach "$work/mount" || return 1; fi
  rm -rf -- "$work"
}
trap cleanup EXIT

archive=$(node - "$dir" "$offline" <<'JS'
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const dir = process.argv[2];
const offline = process.argv[3] === 'true';
const m = JSON.parse(fs.readFileSync(path.join(dir, 'installer.json')));
if (path.basename(m.file) !== m.file || m.platform !== process.platform ||
    m.architecture !== process.arch ||
    (offline ? m.bundledKernel !== '148.0.7778.215' || !m.kernelArchive
             : m.bundledKernel !== null || Object.hasOwn(m, 'kernelArchive'))) throw Error('unexpected candidate manifest');
for (const info of (m.platform === 'linux' ? [m, m.deb] : [m])) {
  if (!info || path.basename(info.file) !== info.file) throw Error('missing candidate file');
  const bytes = fs.readFileSync(path.join(dir, info.file));
  if (bytes.length !== info.bytes || crypto.createHash('sha256').update(bytes).digest('hex') !== info.sha256)
    throw Error('candidate size or checksum mismatch');
}
console.log(path.join(dir, m.file));
JS
)
case $(uname -s) in
  Linux)
    mkdir "$work/archive"
    tar -xzf "$archive" -C "$work/archive"
    roots=("$work/archive")
    deb=("$dir"/*.deb)
    test "${#deb[@]}" -eq 1
    dpkg-deb -f "${deb[0]}" Depends | grep -Fq 'libayatana-appindicator3-1'
    dpkg-deb -f "${deb[0]}" Depends | grep -Fq 'xz-utils'
    dpkg-deb -x "${deb[0]}" "$work/deb"
    roots+=("$work/deb")
    ;;
  Darwin)
    mkdir "$work/mount"
    hdiutil attach -readonly -nobrowse -mountpoint "$work/mount" "$archive"
    mounted=true
    roots=("$work/mount")
    ;;
  *) exit 2 ;;
esac
offline_index=0
for root in "${roots[@]}"; do
  host=$(find "$root" -type f -path '*/bin/fingerbox-host' -print)
  test -x "$host"
  node - "$dir/installer.json" "$host" <<'JS'
const fs = require('node:fs');
const crypto = require('node:crypto');
const [manifest, binary] = process.argv.slice(2);
const expected = JSON.parse(fs.readFileSync(manifest)).hostBinary;
if (expected) {
  const bytes = fs.readFileSync(binary);
  if (expected.file !== 'fingerbox-host' || bytes.length !== expected.bytes ||
      crypto.createHash('sha256').update(bytes).digest('hex') !== expected.sha256) {
    throw Error('packaged Rust host does not match the release manifest');
  }
}
JS
  resources=$(dirname "$(dirname "$host")")
  test -s "$resources/production.json"
  [[ ! -e "$resources/runtime/chrome-bin" && ! -L "$resources/runtime/chrome-bin" ]]
  if [[ $offline == true ]]; then
    offline_index=$((offline_index + 1))
    node - "$dir/installer.json" "$host" "$resources" "$work/offline-$offline_index" <<'JS'
const { spawn } = require('node:child_process');
const { createHash } = require('node:crypto');
const { once } = require('node:events');
const fs = require('node:fs');
const path = require('node:path');
const { createInterface } = require('node:readline');
const { setTimeout: delay } = require('node:timers/promises');
const [manifest, host, resources, work] = process.argv.slice(2);
const major = '148';
const file = `runtime/offline-kernels/${major}.archive`;
const data = path.join(work, 'data');
const emptyResources = path.join(work, 'empty-resources');
const noLegacy = path.join(work, 'empty-legacy-install');
const blockedProxy = 'http://127.0.0.1:1';

async function withHost(resourceDir, action) {
  const env = {
    ...process.env,
    FINGERBOX_DATA_DIR: data,
    FINGERBOX_RESOURCES_DIR: resourceDir,
    FINGERBOX_LEGACY_INSTALL_DIR: noLegacy,
    FINGERBOX_LOCAL_API_PORT: '0',
    // Fail closed if the installation tries the Internet instead of its archive.
    HTTP_PROXY: blockedProxy,
    HTTPS_PROXY: blockedProxy,
    ALL_PROXY: blockedProxy,
    http_proxy: blockedProxy,
    https_proxy: blockedProxy,
    all_proxy: blockedProxy,
    NO_PROXY: '',
    no_proxy: '',
  };
  const child = spawn(host, [], { env, stdio: ['pipe', 'pipe', 'inherit'] });
  const closed = once(child, 'close');
  // Retain spawn failures for the cleanup await without an unhandled rejection.
  void closed.catch(() => {});
  child.stdin.on('error', () => {});
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const watchdog = setTimeout(() => child.kill('SIGKILL'), 200_000);
  let sequence = 0;
  async function call(method, params = {}) {
    const id = String(++sequence);
    const request = JSON.stringify({ id, method, params }) + '\n';
    await new Promise((resolve, reject) => {
      child.stdin.write(request, error => error ? reject(error) : resolve());
    });
    const line = await lines.next();
    if (line.done) throw Error(`Rust host closed before replying to ${method}`);
    const reply = JSON.parse(line.value);
    if (reply.id !== id || !reply.result || reply.error) {
      throw Error(`Rust host failed ${method}: ${reply.error?.message ?? 'invalid reply'}`);
    }
    return reply.result;
  }
  try {
    return await action(call);
  } finally {
    child.stdin.end();
    try {
      const [exitCode, signal] = await closed;
      if (exitCode !== 0) throw Error(`Rust host ended unexpectedly: ${signal ?? exitCode}`);
    } finally {
      clearTimeout(watchdog);
    }
  }
}

function browser(status) {
  return status.kernels?.find(kernel => kernel.major === major);
}

async function main() {
  const expected = JSON.parse(fs.readFileSync(manifest)).kernelArchive;
  const archived = path.join(resources, file);
  const entry = fs.lstatSync(archived);
  const contents = fs.readdirSync(path.dirname(archived));
  if (expected?.file !== file || !entry.isFile() || expected.bytes !== entry.size ||
      contents.length !== 1 || contents[0] !== path.basename(archived)) {
    throw Error('offline package must carry exactly the declared kernel archive');
  }
  const digest = createHash('sha256');
  for await (const chunk of fs.createReadStream(archived)) digest.update(chunk);
  if (digest.digest('hex') !== expected.sha256) throw Error('offline kernel archive checksum mismatch');

  for (const dir of [data, emptyResources, noLegacy]) fs.mkdirSync(dir, { recursive: true });
  const executable = await withHost(resources, async call => {
    const initial = await call('kernelStatus');
    const available = browser(initial);
    if (initial.ready || available?.installed !== false || available.offlineAvailable !== true) {
      throw Error('a fresh offline package must offer the archive before installing the kernel');
    }
    const started = await call('downloadKernel', { version: major });
    if (started.started !== true || started.major !== major) throw Error('offline kernel installation did not start');
    const deadline = Date.now() + 180_000;
    while (Date.now() < deadline) {
      const status = await call('kernelStatus');
      const installed = browser(status);
      if (installed?.downloadFailed) throw Error(installed.downloadMessage ?? 'offline kernel installation failed');
      if (status.ready && installed?.installed) {
        const directory = path.join(fs.realpathSync(data), 'chrome-bin', major);
        if (installed.source !== 'downloaded' ||
            !fs.realpathSync(installed.executablePath).startsWith(directory + path.sep)) {
          throw Error('offline kernel was not installed into the persistent data directory');
        }
        fs.accessSync(installed.executablePath, fs.constants.X_OK);
        return installed.executablePath;
      }
      await delay(250);
    }
    throw Error('timed out waiting for the offline kernel installation');
  });

  await withHost(emptyResources, async call => {
    const status = await call('kernelStatus');
    const cached = browser(status);
    if (!status.ready || cached?.installed !== true || cached.offlineAvailable !== false ||
        cached.source !== 'downloaded' || cached.executablePath !== executable ||
        status.executablePath !== executable) {
      throw Error('installed kernel is not reusable after replacing the application resources');
    }
  });
}
main().catch(error => { console.error(error); process.exitCode = 1; });
JS
  else
    [[ ! -e "$resources/runtime/offline-kernels" && ! -L "$resources/runtime/offline-kernels" ]]
    reply=$(printf '%s\n' '{"id":"probe","method":"kernelStatus"}' |
      FINGERBOX_LOCAL_API_PORT=0 FINGERBOX_DATA_DIR="$work/data" FINGERBOX_RESOURCES_DIR="$resources" "$host")
    node -e 'const r=JSON.parse(process.argv[1]); if(r.id!=="probe" || !r.result) process.exit(1)' "$reply"
  fi
  node "$script_dir/verify-mygo-local-api.mjs" "$host" "$resources" "$work/local-api-$(basename "$root")"
done
if [[ $offline == true ]]; then exit 0; fi

# Use a disposable legacy installation and user data directory. The host
# only inventories the executable; the fixture is never launched.
legacy="$work/legacy install"
case $(uname -s) in
  Linux) relative=resources/runtime/chrome-bin/148/chrome ;;
  Darwin) relative=Contents/Resources/runtime/chrome-bin/148/Chromium.app/Contents/MacOS/Chromium ;;
esac
fixture="$legacy/$relative"
mkdir -p "$(dirname "$fixture")"
if [[ $(uname -s) == Darwin ]]; then
  cp /usr/bin/true "$fixture"
else
  touch "$fixture"
fi
chmod 755 "$fixture"
probe() {
  printf '%s\n' '{"id":"probe","method":"kernelStatus"}' |
    FINGERBOX_LOCAL_API_PORT=0 FINGERBOX_LEGACY_INSTALL_DIR="$legacy" FINGERBOX_DATA_DIR="$work/data" FINGERBOX_RESOURCES_DIR="$resources" "$host"
}
probe | node -e 'const r=JSON.parse(require("fs").readFileSync(0)).result;
  if (!r.ready || r.executablePath !== process.argv[1] || r.kernels.find(k=>k.major==="148")?.source !== "bundled") process.exit(1)' "$fixture"
mkdir -p "$work/data/chrome-bin/148"
cached="$work/data/chrome-bin/148/$(basename "$fixture")"
cp -p "$fixture" "$cached"
probe | node -e 'const r=JSON.parse(require("fs").readFileSync(0)).result;
  if (r.executablePath !== process.argv[1] || r.kernels.find(k=>k.major==="148")?.source !== "downloaded") process.exit(1)' "$cached"

if [[ $(uname -s) == Linux ]]; then
  delete_kernel() {
    printf '%s\n' '{"id":"delete","method":"deleteKernel","params":{"version":"148"}}' |
      FINGERBOX_LOCAL_API_PORT=0 FINGERBOX_LEGACY_INSTALL_DIR="$legacy" FINGERBOX_DATA_DIR="$work/data" FINGERBOX_RESOURCES_DIR="$resources" "$host"
  }
  cached_dir=$(dirname "$cached")
  helper="$cached_dir/test-helper"
  cp "$(command -v sleep)" "$helper"
  "$helper" 120 &
  kernel_fixture_pid=$!
  for _ in {1..100}; do
    [[ /proc/$kernel_fixture_pid/exe -ef $helper ]] && break
    sleep 0.02
  done
  test /proc/$kernel_fixture_pid/exe -ef "$helper"
  delete_kernel | node -e 'const r=JSON.parse(require("fs").readFileSync(0)); if (!r.error?.message.includes("正在使用")) process.exit(1)'
  test -x "$cached"
  kill "$kernel_fixture_pid"
  wait "$kernel_fixture_pid" || true
  kernel_fixture_pid=
  ln -s "$legacy" "$cached_dir/link-to-legacy"
  delete_kernel | node -e 'const r=JSON.parse(require("fs").readFileSync(0)); if (r.result?.executablePath !== process.argv[1]) process.exit(1)' "$fixture"
  test ! -e "$cached_dir"
  test -x "$fixture"
  delete_kernel | node -e 'const r=JSON.parse(require("fs").readFileSync(0)); if (!r.error?.message.includes("已下载内核")) process.exit(1)'
  # A previous process may have detached the user kernel before it exited.
  retired="$(dirname "$cached_dir")/.removed-148"
  mkdir "$retired"
  touch "$retired/unfinished"
  delete_kernel | node -e 'const r=JSON.parse(require("fs").readFileSync(0)); if (!r.result?.ready) process.exit(1)'
  test ! -e "$retired"
  mkdir "$cached_dir"
  ln -s "$fixture" "$cached"
  delete_kernel | node -e 'const r=JSON.parse(require("fs").readFileSync(0)); if (!r.error?.message.includes("安装目录之外")) process.exit(1)'
  test -x "$fixture"
  echo "PASS: Linux keeps the running helper and bundled kernel, then removes the idle user copy"
fi

if [[ ${2:-} == --window && $(uname -s) == Linux ]]; then
  # Run the packaged app with disposable user state. The headless display
  # and session bus are provided by the caller.
  mkdir -p "$work/home" "$work/run"
  chmod 700 "$work/run"
  app=$(find "$work/deb/opt" -type f -name fingerbox-lite -print)
  export HOME="$work/home" XDG_CONFIG_HOME="$work/home/.config" XDG_RUNTIME_DIR="$work/run"
  visible_window() {
    local id
    for id in $(xdotool search --onlyvisible --pid "$shell_pid" 2>/dev/null); do
      if [[ $(xdotool getwindowname "$id") == *FingerBox* ]]; then return 0; fi
    done
    return 1
  }
  wait_visible() {
    for _ in {1..100}; do
      kill -0 "$shell_pid" || return 1
      if visible_window; then return 0; fi
      sleep 0.2
    done
    return 1
  }
  FINGERBOX_LOCAL_API_PORT=0 "$app" >"$work/ui.log" 2>&1 &
  shell_pid=$!
  wait_visible
  kill "$shell_pid"
  wait "$shell_pid" || true
  shell_pid=
  ! grep -Fq '系统托盘不可用' "$work/ui.log"
  user_data="$XDG_CONFIG_HOME/FingerBox Lite"
  mkdir -p "$user_data"
  printf '%s\n' '{"softwareLaunch":"tray","closeAction":"exit"}' > "$user_data/window-behavior.json"
  # Use an isolated port to observe the sidecar eagerly starting in tray mode.
  tray_port=$(node -e 'const server = require("node:net").createServer();
    server.listen(0, "127.0.0.1", () => { console.log(server.address().port); server.close(); });')
  FINGERBOX_LOCAL_API_PORT="$tray_port" "$app" >"$work/tray.log" 2>&1 &
  shell_pid=$!
  for _ in {1..100}; do
    pgrep -P "$shell_pid" -x fingerbox-host >/dev/null && break
    sleep 0.2
  done
  pgrep -P "$shell_pid" -x fingerbox-host >/dev/null
  if visible_window; then echo 'Tray startup showed the main window' >&2; exit 1; fi
  FINGERBOX_LOCAL_API_PORT="$tray_port" timeout 10 "$app"
  wait_visible
  echo 'PASS: Linux starts visibly by default and a second launch restores the tray window'
fi
