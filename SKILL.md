---
name: fingerbox-browser
description: Control FingerBox isolated anti-detect browser profiles, fingerprints, proxies, cookies, window memories, and web pages via native Rust MCP server (`fingerbox-host --mcp` or `http://127.0.0.1:54345/mcp`) and CLI batch runner (`fingerbox-host --cli`).
---

# FingerBox AI Agent & MCP Playbook

FingerBox ships a zero-dependency native Rust MCP server and Side Agent orchestrator inside `fingerbox-host` that reuses the logged-in desktop session, team RBAC permissions, and isolated `fingerprint-chromium` profiles.

## 1. One-Click Setup & Connecting via MCP

Start and sign in to the FingerBox desktop app first (default local loopback port: `54345`).

### Automatic One-Click Installer (Claude Code / Codex / Cursor / Antigravity / Windsurf / Gemini CLI / OpenCode / Claude Desktop)
```bash
# Auto-detect installed coding agents and write least-privilege MCP config + SKILL.md
/path/to/fingerbox-host --install-mcp --toolset safe --port 54345

# Or target specific agents with full toolset
/path/to/fingerbox-host --install-mcp --clients claude,codex,cursor,antigravity --toolset full
```

You can also click **一键装配** directly in FingerBox **设置 → AI Agent 与 MCP 服务接入**.

### Manual Client Snippets
```bash
# Claude Code (recommended least-privilege `safe` or `full`)
claude mcp add fingerbox -- /path/to/fingerbox-host --mcp --port 54345 --toolset safe
```

```toml
# OpenAI Codex (~/.codex/config.toml)
[mcp_servers.fingerbox]
command = "/path/to/fingerbox-host"
args = ["--mcp", "--port", "54345", "--toolset", "safe"]
```

```json
// Cursor / Antigravity / Claude Desktop
{
  "mcpServers": {
    "fingerbox": {
      "command": "/path/to/fingerbox-host",
      "args": ["--mcp", "--port", "54345", "--toolset", "safe"]
    }
  }
}
```

### Streamable HTTP JSON-RPC 2.0
```bash
curl -X POST "http://127.0.0.1:54345/mcp?toolset=safe" \
  -H 'Content-Type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

## 2. Lightweight CLI Batch Runner (`--cli`)

Batch multiple browser actions in a single invocation without multi-turn round-trips:

```bash
fingerbox-host --cli status
fingerbox-host --cli windows
fingerbox-host --cli open <windowId>
fingerbox-host --cli snapshot <windowId>

# Execute a multi-step flow in one shot (add --draft-only to physically block publish/submit/pay clicks)
fingerbox-host --cli run <windowId> --draft-only <<'EOF'
[
  {"type": "open_or_reuse", "url": "https://x.com/compose/post"},
  {"type": "wait_for", "selector": "loc=role:textbox", "ms": 8000},
  {"type": "snapshot"}
]
EOF
```

## 3. Available MCP Tools (39) & Toolset Tiers (`safe` / `core` / `full`)

| Domain | Tools |
| :--- | :--- |
| **Windows & Fingerprints (8)** | `list_windows`, `get_window`, `create_window`, `open_window`, `close_window`, `list_opened_windows`, `arrange_windows`, `bring_window_to_front` |
| **Proxy, Cookies & 2FA (4)** | `check_proxy`, `get_cookies` *(core/full)*, `clear_cache` *(full)*, `get_totp_code` |
| **Stealth Page Control (21)** | `list_tabs`, `new_tab`, `open_or_reuse_tab`, `activate_tab`, `close_tab`, `navigate_page`, `navigate_history`, `wait_for_page`, `snapshot_page`, `click_page`, `fill_page`, `hover_page`, `drag_page`, `select_option`, `upload_file`, `handle_dialog`, `press_key`, `scroll_page`, `screenshot_page`, `capture_network_json` *(core/full)*, `evaluate_page` *(core/full)*, `autofill_login` |
| **Human Handoff & Memory (4)** | `request_human_takeover`, `read_window_memory`, `save_window_memory`, `list_window_memories` |
| **Batch Automation (2)** | `run_rpa_steps`, `batch_dispatch_windows` |

## 4. Recommended Agent Workflow & Safety Rules

1. **Prefer `snapshot_page` + `@N` short refs**:
   - `snapshot_page` runs in an isolated V8 world (`Page.createIsolatedWorld`), pierces open Shadow DOM & same-origin `<iframe>` (`>>>`), exposes hidden `<input type="file">` controls, and caches FNV-1a guarded `@1`, `@2`, ... refs per tab.
   - Pass `@1`, `loc=text:Sign in`, `loc=href:/pricing`, or `>>>` selectors directly into `click_page`, `fill_page`, `select_option`, `upload_file`, `hover_page`, `drag_page`, and `wait_for_page`.
   - On `STALE_ELEMENT_REF` or `ELEMENT_OCCLUDED`, re-run `snapshot_page` before retrying.
2. **Adaptive input mode (`mode="auto"`, default)**:
   - Social media, e-commerce, payment, and auth pages automatically use Fitts/Bézier cursor trajectories, Gaussian hitbox sampling, and natural typing cadence (with long-text burst typing and zero clipboard `paste` events).
   - Regular pages and local QA run in low-latency direct CDP mode.
3. **Draft-only & publish safety**:
   - Pass `--draft-only` (or `draftOnly: true` in `run_rpa_steps` / `batch_dispatch_windows`) to physically block publish, post, submit, checkout, payment, and delete clicks while permitting `Save draft / 保存草稿`.
4. **Human takeover for CAPTCHA / QR / 2FA**:
   - Call `request_human_takeover(id, reason, instructions, urlContains=...)` to focus the isolated browser window and wait until the user finishes scanning or solving verification.
5. **Zero credential leakage**:
   - `list_windows` and `get_window` strip `password`, `faSecretKey`, `proxyPassword`, and `cookie`.
   - Use `autofill_login(id)` or `get_totp_code(id)` — never ask users to paste plaintext passwords into chat.
6. **Per-window isolated memory & SOP**:
   - Call `read_window_memory(id)` to retrieve account persona, reusable SOP playbooks, and facts; update with `save_window_memory(id, ...)`.
