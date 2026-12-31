# FingerBox Real-Browser Verification & Risk-Control Audit

FingerBox ships a **100% Pure Rust, zero-Python/zero-Playwright** real-browser verification suite inside `fingerbox-host` (`desktop-host/src/verify/`) and `xtask` (`cargo run -p xtask -- verify-kernel`).

Every check launches real Chromium processes using FingerBox's own `fingerprint_launch`, `window_options`, `proxy_relay`, `cdp_client`, `cdp_agent`, and `mcp_server` code paths — verifying what web pages, Workers, and HTTP servers **actually observe**, not just unit-tested strings.

---

## 1. Quick Start

```bash
# 1) Offline real-browser verification (P0 + P1, deterministic, ~15-30s, zero internet needed)
cargo run -p xtask -- verify-kernel --out-dir ./verify-artifacts

# 2) Verify a specific installed fingerprint-chromium binary
cargo run -p xtask -- verify-kernel \
  --kernel /path/to/chrome \
  --out-dir ./verify-artifacts

# 3) Run directly from a packaged fingerbox-host binary (no Rust toolchain required)
/path/to/fingerbox-host --verify --kernel /path/to/chrome --out-dir ./verify-artifacts

# 4) Include Suite 6 public anti-bot detectors (Sannysoft / Rebrowser / CreepJS / BrowserScan / WebRTC)
cargo run -p xtask -- verify-kernel \
  --kernel /path/to/chrome \
  --online \
  --proxy socks5://user:pass@host:port \
  --out-dir ./verify-artifacts

# 5) Strict CI mode (exit non-zero on WARN as well as FAIL) + JSON output
cargo run -p xtask -- verify-kernel --kernel /path/to/chrome --strict --json
```

Artifacts produced under `--out-dir`:
- `verify-report.md` — Human-readable Markdown audit report (also published to `$GITHUB_STEP_SUMMARY` in CI)
- `verify-report.json` — Machine-readable full evidence bundle
- `screenshots/*.jpg` — Raw screenshots from `--online` public detectors

---

## 2. Verification Suites (P0 / P1 / P2)

| Suite | Tier | What It Verifies on Real Chromium |
| :--- | :---: | :--- |
| **1. Fingerprint Coherence & Isolation** (`fingerprint`) | **P0** | Launches Profile A (`Win11` / `en-US` / `America/New_York` / `1920x1080` / `8c`), restarts A (`A2`), launches Profile B (`macOS` / `ja-JP` / `Asia/Tokyo` / `1440x900@2` / `12c`), and Profile S (`Stealth` mode). Asserts UA ↔ HTTP header ↔ iframe ↔ Worker parity; clean `navigator.languages` (no `;q=0.x`); cross-OS platform & `Sec-CH-UA-Platform`; timezone/screen/core parity; Canvas/Audio/ClientRects determinism (`A == A2`) & isolation (`A != B`); Stealth solid-fill/silence purity; Cookie + `localStorage` + `IndexedDB` + `CacheStorage` dual-profile isolation; and explicitly audits upstream WebGL/WebGPU boundaries. |
| **2. CDP Stealth & Extension Audit** (`stealth`) | **P0** | Installs live anti-bot traps (`navigator.webdriver`, `Error.prepareStackTrace` side-channel, `console` object getter preview, `$cdc_*` globals, `Function.prototype.toString`) before driving real `cdp_agent::snapshot_page_ex` / `click_target` / `fill_target` / `scroll_target`. Verifies zero `Runtime.enable` leaks and zero MAIN-world pollution. Also audits built-in MV3 extensions (`AutoFillExt`, `BookmarkNewTabExt`) and flags wildcard `--remote-allow-origins=*`. |
| **3. Network, Proxy Relay & WebRTC** (`network`) | **P0** | Starts an embedded authenticating HTTP proxy + FingerBox's own `proxy_relay::Relay`, launches Chromium through the loopback relay, asserts upstream auth succeeds while the proxy password **never** appears in Chromium's process `argv` (`/proc/<pid>/cmdline`), and verifies `disable_non_proxied_udp` leaks zero private RFC1918 IPv4 candidates via WebRTC. |
| **4. Biomechanical Input Telemetry** (`behavior`) | **P1** | Drives real `human` mode clicks, typing, and scrolling via `cdp_agent` + `humanize.rs` and inspects actual DOM telemetry: 100% `isTrusted === true`, multi-step Bézier pointer arcs, 2D Gaussian click dispersion across repeated clicks, realistic inter-key typing intervals with `0` `paste` events, and multi-step inertial wheel scrolling. |
| **5. MCP & Local API Security Boundaries** (`security`) | **P1** | Verifies `sanitize_profile_for_ai` strips passwords/2FA/proxy secrets/cookies, `redact_secrets_for_cloud` scrubs API tokens, `--draft-only` blocks publish/payment/submit while permitting `Save draft`/`保存草稿`, `Toolset::Safe` excludes JS eval/cookies/network dump/cache wipe, and `LocalApi` rejects spoofed `Host` (DNS rebinding) & foreign `Origin` with HTTP `403`. |
| **6. Public Anti-Bot Detectors** (`online`) | **P2** | Optional (`--online`) audit against `bot.sannysoft.com`, `bot-detector.rebrowser.net`, `browserleaks.com/webrtc`, `abrahamjuliot.github.io/creepjs`, and `www.browserscan.net` with screenshot capture. |

---

## 3. Honest Kernel Capability Boundary (`fingerprint-chromium`)

Statuses distinguish real regressions (`FAIL`) from known upstream kernel boundaries (`UNSUPPORTED`) and exposure advisories (`WARN`):

- **Covered natively by `fingerprint-chromium` C++ flags**: `User-Agent`, `navigator.platform`, `Sec-CH-UA*`, `hardwareConcurrency`, `screen` + `DPR`, `timezone`, `language`/`Accept-Language`, Canvas 2D / WebGL pixel / Audio / ClientRects deterministic seed noise (`--disable-spoofing` selective toggle), `navigator.webdriver = false`, WebRTC `disable_non_proxied_udp`.
- **Known upstream `fingerprint-chromium` limits (explicitly reported as `UNSUPPORTED`)**:
  - Cross-OS WebGL `UNMASKED_VENDOR_WEBGL` / `UNMASKED_RENDERER_WEBGL` spoofing is not selectable via CLI on Windows/macOS (upstream supports GPU metadata spoofing on Linux only), and WebGPU `adapter.info` is not remapped to match profile GPU templates.
  - Cross-OS system font packs (e.g., emulating Windows system fonts on macOS/Linux) are not bundled in upstream `fingerprint-chromium`.
  - Stock Chrome/Chromium (when used as a fallback `--kernel`) will report `UNSUPPORTED` for C++ fingerprint spoofing checks while still validating storage isolation, CDP zero-leak stealth, proxy relay redaction, biometrics, and security boundaries.

---

## 4. CI & Release Gates

- **Release Gate ([`.github/workflows/release.yml`](../.github/workflows/release.yml))**: Runs `cargo test -p fingerbox-host -p xtask` and `cargo check -p bitbrowser-backend` before building desktop release binaries.
- **Kernel & Stealth Gate ([`.github/workflows/kernel-verify.yml`](../.github/workflows/kernel-verify.yml))**: Automatically runs on PRs modifying fingerprint flags, launch options, CDP/humanize/MCP modules, or `config/kernel-catalog.json` (and via manual `workflow_dispatch` when upgrading kernel versions). Downloads the SHA-256 verified `fingerprint-chromium` binary from `config/kernel-catalog.json`, executes the real-browser suite under `xvfb-run`, uploads `verify-report.md` / `verify-report.json`, and publishes the Markdown report to the workflow summary.
