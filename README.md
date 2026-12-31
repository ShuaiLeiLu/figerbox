<div align="center">

<img src="build/logo.svg" width="88" height="88" alt="FingerBox Logo" />

# FingerBox

**100% Pure Rust 原生多环境指纹浏览器**

面向跨境电商、社媒矩阵运营、广告投放、多账号协作与自动化测试场景，提供 **全栈纯 Rust（GPUI 原生 GPU 桌面端 + 进程内本机引擎 + Axum 服务端 + Rust xtask 构建链）** 的一体化解决方案。

[![Rust](https://img.shields.io/badge/100%25-Pure%20Rust-000000?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-GPUI%20GPU%20Native-2563EB?style=flat-square)](https://gpui.rs)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20(x64%20%2F%20ARM64)-0078D4?style=flat-square)](https://github.com/ShuaiLeiLu/figerbox/releases)
[![Docker](https://img.shields.io/badge/Docker-ready-2496ED?style=flat-square&logo=docker)](https://www.docker.com/)

</div>

## 系统架构（100% Pure Rust）

```mermaid
flowchart LR
    Desktop["Rust GPUI 原生桌面端<br/>crates/desktop-app<br/>Liquid Glass 光泽界面 + 120FPS 动效"] -->|HTTP / Rustls| API["Rust Axum 服务端<br/>backend/"]
    API --> DB[("PostgreSQL")]

    Desktop -->|进程内直调| Host["Rust 本机引擎库<br/>desktop-host/<br/>代理桥接 + CDP 同步/RPA + MCP + AI Agent + Local API"]
    Host -->|纯 Rust CDP WebSocket| Chromium["fingerprint-chromium 148<br/>独立 UserDataDir"]

    Client["Playwright / Puppeteer / MCP Client"] -->|Local API + CDP| Host
```

- **零 WebView、零 Node.js、零 Go、零 Python、零 JS 扩展**：整个仓库源代码 100% 为 Rust。
- **GPU 加速光泽桌面 UI（`crates/desktop-app/`）**：基于 Zed 的 **GPUI + gpui-component**，具备镜面高光卡片、渐变质感按钮、微光呼吸状态点与平滑页面/弹窗动效，内置极简矢量新 Logo（`build/logo.svg`）。
- **单进程零 IPC 宿主融合（`desktop-host/`）**：原独立 JSON-RPC 后台进程已重构为可嵌入库 `fingerbox_host::EmbeddedHost`，与 GPUI 桌面端同进程直调；同时保留独立 CLI / MCP / Local API 二进制模式。
- **纯 Rust CDP 同步与自动化**：彻底移除 Chrome MV3 JS 扩展，点击/滚轮/文本输入/标签页同步与 RPA 全部走纯 Rust CDP 隔离世界。
- **纯 Rust 服务端（`backend/`）**：Axum 0.8 + Tokio + Rustls（无 OpenSSL C 依赖）+ PostgreSQL。
- **纯 Rust 构建与发版工具链（`crates/xtask/`）**：统一承载图标栅格化、打包发布、Ed25519 清单签名校验、Windows PE 静态 CRT 审计与旧 SQLite 迁移。

## 项目结构

```text
figerbox/
├─ Cargo.toml              # 统一 Rust Workspace
├─ crates/
│  ├─ desktop-app/         # 纯 Rust GPUI 原生桌面端（UI、登录、12 个业务页、AI Agent、Ed25519 更新器、Cron 调度）
│  └─ xtask/               # 纯 Rust 构建/打包/图标生成/签名/PE 审计/数据迁移工具
├─ desktop-host/           # 纯 Rust 本机宿主库与 CLI（Chromium 内核、Rustls 代理桥接、CDP、RPA、MCP、Local API）
├─ backend/                # 纯 Rust Axum 服务端
├─ build/                  # 极简矢量 Logo（logo.svg）与自动生成的 icon.png / icon.ico
├─ config/                 # 内核目录与生产服务地址配置
├─ deploy/                 # Docker Compose / Caddy / Systemd 部署配置
└─ .github/workflows/      # 纯 Rust 6 架构自动发版与生产部署工作流
```

## 快速开始

环境要求：仅需 **Rust 稳定版（Cargo）**（Linux 构建桌面端另需系统库 `libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev`）。

```bash
# 1. 启动纯 Rust 服务端（Docker）
export BIT_DATABASE_URL='postgresql://USER:PASSWORD@host.docker.internal:5432/fingerbox?sslmode=disable'
docker compose up -d --build

# 2. 直接运行纯 Rust GPUI 桌面端
RUST_FONTCONFIG_DLOPEN=1 cargo run -p fingerbox-desktop

# 3. 打包发行产物（自动生成图标并编译 release）
cargo run -p xtask -- dist

# 4. 重新从矢量 Logo 生成 PNG / ICO 图标
cargo run -p xtask -- generate-icons

# 5. 运行纯 Rust 实机指纹、CDP 隐蔽性、拟人行为与安全边界验收（详见 docs/VERIFICATION.md）
cargo run -p xtask -- verify-kernel --out-dir ./verify-artifacts
```
