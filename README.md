<div align="center">

# FingerBox · 智纹浏览器

**独立部署的多环境指纹浏览器**

面向跨境电商、社媒矩阵运营、广告投放、多账号协作与自动化测试场景，提供桌面端、服务端与 Chromium 指纹内核的一体化解决方案。

[![Release](https://img.shields.io/github/v/release/ShuaiLeiLu/figerbox?style=flat-square&logo=github)](https://github.com/ShuaiLeiLu/figerbox/releases)
[![Stars](https://img.shields.io/github/stars/ShuaiLeiLu/figerbox?style=flat-square&logo=github)](https://github.com/ShuaiLeiLu/figerbox/stargazers)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/ShuaiLeiLu/figerbox/releases)
[![Electron](https://img.shields.io/badge/Electron-33-47848F?style=flat-square&logo=electron)](https://www.electronjs.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?style=flat-square&logo=react&logoColor=black)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-Axum-000000?style=flat-square&logo=rust)](https://github.com/tokio-rs/axum)
[![Docker](https://img.shields.io/badge/Docker-ready-2496ED?style=flat-square&logo=docker)](https://www.docker.com/)

</div>

![FingerBox 浏览器窗口管理](docs/screenshots/browser-windows.png)

> 截图中账号、分组、代理 IP、团队动态等关键信息均已打码，窗口数据仅用于功能展示。

## 项目简介

FingerBox 是一套由 **Electron 桌面端 + Rust 服务端 + C++ Chromium 指纹内核** 组成的独立多开指纹浏览器。每个浏览器窗口拥有独立的 `UserDataDir`、Cookie、LocalStorage、IndexedDB 与缓存目录，并通过 C++ 层注入一致的浏览器指纹与网络环境，降低多账号操作中的环境关联风险。

系统支持 Docker 私有化部署、团队分级权限、代理池、窗口批量管理、CDP 自动化与 Local API，适合需要自主掌控数据与网络出口的团队使用。

## 界面预览

| 工作台 | 指纹配置 |
| :---: | :---: |
| ![工作台](docs/screenshots/dashboard.png) | ![指纹配置](docs/screenshots/fingerprint-settings.png) |
| 窗口、代理、团队与运行状态总览 | C++ 指纹内核参数与浏览器环境配置 |

## 核心能力

| 模块 | 能力 |
| :--- | :--- |
| **多开与隔离** | 独立 `UserDataDir`；Cookie、LocalStorage、IndexedDB、缓存完全隔离；支持批量创建、克隆、导入导出、标签、收藏与回收站 |
| **指纹引擎** | 基于 `fingerprint-chromium 148`；Canvas、WebGL、AudioContext、ClientRects 噪声；UA、Client Hints、时区、语言、地理位置、WebRTC、分辨率、DPR、CPU、内存与设备参数 |
| **代理网络** | HTTP / HTTPS / SOCKS5 / SSH；代理账密本地桥接；批量导入、连通性检测、GeoIP 识别、代理池分配与动态刷新 |
| **团队协作** | 主账号、管理员、经理、成员四级身份；RBAC 权限树；窗口分享、转移、分组授权与操作审计 |
| **效率工具** | 多窗口宫格排列、窗口同步器、RPA 自动化、扩展中心、Cookie 与缓存清理、启动前网络风控 |
| **自动化接入** | 兼容 BitBrowser 风格的 Local API；`/browser/open` 返回本机 CDP `http` 与 `ws` 地址，可接入 Playwright、Puppeteer、Selenium 等框架 |
| **私有化部署** | Rust 服务端运行于 Docker；PostgreSQL 持久化；支持 HTTPS 反向代理与 GitHub Actions 自动发布 |

## 适用场景

- 跨境电商店铺、广告账户与社媒账号的团队化环境管理
- 多地区网络出口验证、落地页与广告素材本地化测试
- 多账号浏览器环境的自动化回归、采集与 QA 测试
- 需要独立数据存储与网络出口的私有化部署场景

## 系统架构

```mermaid
flowchart LR
    Desktop["Electron 桌面端<br/>React + TypeScript"] -->|HTTP / SSE| API["Rust 服务端<br/>Axum + RBAC"]
    API --> DB[("PostgreSQL")]

    Desktop -->|IPC| Host["Host Browser Manager<br/>进程管理 + 代理桥接 + CDP"]
    Host --> Chromium["fingerprint-chromium 148<br/>独立 UserDataDir"]
    Host -->|CDP WebSocket| Chromium

    Client["Playwright / Puppeteer / Selenium"] -->|Local API + CDP| Desktop
```

- **Electron 桌面端**：负责桌面 GUI、本地 Chromium 进程、代理鉴权桥接、窗口排列、CDP 控制与本地缓存。
- **Rust 服务端**：负责认证、RBAC、窗口与分组、代理池、扩展、回收站、日志、RPA、配置与指纹参数生成。
- **C++ 指纹内核**：在 Chromium 层应用指纹与网络参数，避免仅依赖 JavaScript 注入导致的一致性问题。
- **PostgreSQL**：持久化团队、账号、窗口、代理、权限与审计数据。

## 技术栈

| 层级 | 技术 |
| :--- | :--- |
| 桌面端 | Electron 33、React 18、TypeScript 5、Vite 6、Tailwind CSS 3 |
| 服务端 | Rust、Axum 0.8、Tokio、PostgreSQL |
| 浏览器内核 | C++ `fingerprint-chromium 148`、Chromium CDP |
| 部署与发布 | Docker、Docker Compose、GitHub Actions、electron-builder、NSIS |

## 快速开始

### 环境要求

- Windows 10 / 11 x64
- Node.js 22+ 与 npm
- Docker Desktop
- 可访问的 PostgreSQL 实例

### 下载安装

从 [GitHub Releases](https://github.com/ShuaiLeiLu/figerbox/releases) 下载最新的 Windows 安装包：

```text
FingerBox-Setup-<version>-x64.exe
```

安装并启动后，在登录页注册团队主账号即可使用。发行包连接的服务端地址由构建时的 `BIT_BACKEND_URL` 或 `config/production.json` 决定。

### 本地开发

```powershell
git clone https://github.com/ShuaiLeiLu/figerbox.git
cd figerbox
npm ci

# 1. 配置 PostgreSQL，并启动 Docker 后端
$env:BIT_DATABASE_URL = 'postgresql://USER:PASSWORD@host.docker.internal:5432/fingerbox?sslmode=disable'
docker compose up -d --build

# 2. 将渲染层指向本地后端并构建
$env:BIT_BACKEND_URL = 'http://127.0.0.1:54545'
npm run build:renderer

# 3. 启动 Electron 桌面端
npm start
```

后端健康检查：

```powershell
Invoke-RestMethod 'http://127.0.0.1:54545/health'
```

健康响应中的 `data.service` 应为 `bitbrowser-lite-rust`。

### 构建 Windows 安装包

确保 `runtime/chrome-bin/148` 下已放置 Chromium 运行文件，然后执行：

```powershell
npm run dist:win
```

构建产物位于 `release/FingerBox-Setup-<version>-x64.exe`。

轻量化迁移第一阶段另提供 Windows x64 在线包。运行 `npm run dist:win:online`，产物位于 `release/online/FingerBox-Online-<version>-x64.exe`。在线包使用现有 Electron 客户端，首次打开缺少匹配内核的环境时下载内核。同安装范围覆盖升级时，安装程序从旧安装目录保留内置的 148 内核。用户目录中已下载的内核继续复用。断网部署请使用上面的含内核安装包，并将服务地址配置为可达的内网服务。

运行 `node --test scripts/verify-kernel-delivery.cjs` 可验证断流、并发、校验失败与重启复用。设置 `FINGERBOX_VERIFY_REAL_KERNEL=1` 可额外验证 Chromium 148 的真实下载、校验和解压。

### 构建 MyGo 桌面候选版

Windows、Linux 和 macOS 的源码均已接入普通 Chromium 窗口的手动启停。Linux/macOS 可在内核设置中选择本机 Chromium，macOS 也可选对应应用包；两平台待真机验收。新版 Rust 服务默认提供普通窗口启停接口，已有部署显式设置 `BIT_NATIVE_WINDOW_PREVIEW=0` 时继续关闭。本机需已安装匹配内核。首次启动会按窗口 ID 创建资料目录，之后重开沿用同一目录；已有目录结构异常时会提示检查。启用内存保护后，新启动遵守系统设置中的内存阈值。用窗口列表中的“启动”和“关闭”操作。普通窗口源码支持直连，以及手动配置或代理池绑定的 HTTP、HTTPS、SOCKS5 代理，含用户名密码认证。使用代理时，本机按原环境的网络错误、出口 IP 变化和国家/地区变化设置决定是否继续启动。即使改变了同一 IPv6 地址的书写形式，也按同一个地址比较。SSH 隧道使用本机 OpenSSH 密钥或代理进程，窗口和网络检测共用该隧道。工作区运行 `./scripts/verify-mygo-login.ps1 -Image <本次构建的后端镜像> -NativeWindows` 可在隔离数据库、测试账号及临时资料目录中复验，所需的 Windows 148 内核位置为 `runtime/chrome-bin/148`。

MyGo 的“清 Cookie”需要配套 Rust 服务提供 `POST /browser/cookies/clear-plan`。部署时先更新服务端，再分发候选客户端。服务端按当前账号和窗口状态确认清单，客户端只清理选中窗口的本机 Cookie 文件，保留书签和备份。旧服务缺少预检入口时会提示升级；Linux 和 macOS 的本机 Cookie 清理已接入源码，待真机验收。

MyGo 默认在 `127.0.0.1:54345` 启动 Local API。“系统设置”显示实际监听状态，本机可查询 `/health` 或 `/status`。登录后可调用已迁移的普通窗口接口。并行验收 Electron 和 MyGo 时，可为 MyGo 设置 `FINGERBOX_LOCAL_API_PORT` 指定测试端口，设为 `0` 可关闭监听。端口被其他应用占用时，每 5 秒在原端口重试。若配置的后端服务使用同一回环端口，客户端会提示端口冲突。

Windows 候选版使用系统 WebView2、现有 React 页面和随包提供的 Rust 本机进程。当前可验证登录、管理页面、文件选择、内核查找与下载、本地扩展导入。完整浏览器环境操作、Local API、RPA 和同步器仍在迁移，日常使用请继续选择正式版。需求及切换条件见[轻量化重构 PRD](docs/PRD-桌面端轻量化重构.md)。

Windows 候选版的系统设置支持按天数清理过期缓存，也可清空当前账号已关闭窗口的本地缓存。两项操作需要配套的新版 Rust 服务提供清理清单。团队配置中的网络共享或映射盘需要在本机“系统设置 → 缓存目录”中选择并保存，重启客户端或切换登录会话后需重新选择。其他系统保存的自定义路径在 Windows 上无法识别时，客户端会提示重新选择目录。

窗口列表的“清缓存”支持单选和多选，需要 Rust 服务提供 `/cache/clear/plan`。它清理已关闭窗口的本机资料目录和当前快照，保留备份。调用 `clearCache(ids, true)` 时会保留扩展及其设置；自定义缓存目录中的 `Local State` 会重置为空 JSON，供后续清理识别目录。

Windows 候选版可在窗口列表的“更多操作 → 彻底删除”中删除已关闭的窗口。此操作需要新版 Rust 服务提供 `/browser/delete/plan`；完成后会按服务端回执清理本机文件。若提示窗口已删除但本机清理未完成，窗口记录的删除已生效，提示对应的缓存文件可能仍在磁盘上。

在 Windows 候选版的“窗口回收站”可以彻底删除所选窗口，也可以清空回收站。部署时需同时更新 Rust 服务以提供 `/recycle/delete/plan` 和 `/recycle/delete/commit`。清空只处理确认时的窗口清单，期间已恢复或新移入的窗口会保留。

在 Windows x64 构建机安装 Go 1.27.3、Rust 稳定版及其原生链接工具、Node.js 22+，运行 `npm ci`。首次构建需要取得固定版本的 MyGo 与 Rust 依赖。

| 产物 | 构建命令 | 输出目录 |
| --- | --- | --- |
| MyGo 在线候选包 | `npm run dist:win:mygo` | `release/mygo/windows-amd64/` |
| MyGo 含内核候选包 | `npm run dist:win:mygo:offline` | `release/mygo-offline/windows-amd64/` |

打包脚本在同一输出卷生成整套候选文件及 `installer.json`，完成后才替换平台目录。构建期间可继续取用上一版。若 Windows 提示输出目录被占用，关闭占用该目录的程序后重试。构建进程若在目录替换过程中中断，下一次成功构建会处理保留的上一版备份。

Linux 的置前与排列支持由 X11 或 XWayland 管理的 Chromium 窗口，使用 Rust 直接访问 X 服务。原生 Wayland 窗口的位置由桌面合成器控制。

Linux x64 和 macOS Intel / Apple Silicon 在对应架构的原生构建机上运行 `npm run dist:mygo`。Linux 构建需要 OpenSSL 开发包和 pkg-config，产出 tar.gz 和 deb；macOS 构建需要 Xcode 命令行工具，产出 DMG。在线候选包包含 React 界面及 Rust 本机后台。Linux 运行时依赖 GTK 3、WebKitGTK 4.1 和 OpenSSL 3，系统托盘需要 Ayatana AppIndicator 3 或 AppIndicator 3，macOS 使用系统 WKWebView。执行 `bash scripts/verify-mygo-unix.sh "release/mygo/$(go env GOOS)-$(go env GOARCH)"` 可从打包文件校验摘要、解包并调用 Rust 后台。分平台正式切换条件见专项 PRD。

Debian 上可以同时安装正式包 `fingerbox-browser` 和候选包 `fingerbox-lite`。候选版会复用正式版随包的 148 内核。内核管理中的删除按钮只处理用户目录中的副本，内核或辅助程序运行时会提示关闭后重试。在已验证的 1.0.37 正式版环境中，卸载 `fingerbox-lite` 后仍可保留正式版及其内核。

Windows 在线和含内核包均需 WebView2。构建含内核包前，按发布流程校验 Chromium 148 归档并解压到 `runtime/chrome-bin/148`。内网部署在**构建时**设置 `BIT_BACKEND_URL` 为内网 Rust 服务地址，并在客户端预装 WebView2。安装器与 Rust 本机程序均由同一次构建生成。

已有官方 Windows x64 ZIP 时，可在构建机安装 PowerShell 7，将 `FINGERBOX_KERNEL_ARCHIVE` 指向该文件再执行 `dist:win:mygo:offline`。构建会校验固定 SHA-256，在临时目录解压并打包。候选包旁的 `installer.json` 可用于核验最终安装器。

Linux x64 和 macOS Apple Silicon 构建离线候选包时，将 `FINGERBOX_KERNEL_ARCHIVE` 指向内核目录对应的 Chrome 148 归档，再执行 `npm run dist:mygo:offline`。Linux 需要系统 tar 和 xz-utils，macOS 使用系统的磁盘镜像工具。构建阶段核对归档大小、SHA-256 及可执行文件架构。客户端在内核设置中可以从安装包安装，也可在首次打开需要该版本的环境时自动准备。Rust 将内核解包到用户内核目录，随后更新客户端可复用。`scripts/verify-mygo-unix.sh <输出目录> --offline` 核对安装器、随包归档及本机缓存复用。内网部署仍需配置可访问的 Rust 服务和系统 WebView 依赖。

使用已解压的 148 内核构建 MyGo 离线包时，构建器会校验暂存副本中每个文件的相对路径和 SHA-256。可信摘要来自同一份已验证的官方 ZIP。平铺目录及原归档的单层外包装目录均受支持。内核运行产生的根目录 `debug.log` 留在本机；文件缺失、内容改变、额外文件或链接会使构建失败。Windows 验收会从离线安装器重新解包并复核。运行 `node scripts/verify-electron-kernel.mjs` 可对正式壳的本地完整安装器做同样的校验。

安装 7-Zip 和 WebView2 后，运行 `node scripts/verify-mygo-windows.mjs` 可校验安装包摘要，解包并验证登录界面、Rust 进程异常退出后的恢复，以及关闭桌面端后的进程回收。`--legacy` 验证旧安装目录内核复用，`--offline` 验证含内核版本。构建机可加 `--verify-built-host`，沿用打包时的 Cargo 目标目录，将安装器内的 Rust 后台与本次编译文件逐字节比对。候选版优先使用用户目录中已下载的内核，再检查本版和旧版应用随包内核。Windows 查找登记的旧安装目录，Linux 查找原 deb 安装目录，macOS 查找用户和系统 Applications 中的旧应用包。

用 `./scripts/verify-mygo-login.ps1 -Image <待测服务镜像> -DeleteCompatibilityOnly` 可单独检查桌面端连接该版本服务时的删除行为。脚本创建临时 PostgreSQL、两个测试团队和本机缓存目录，分别核对数据库记录与缓存文件。

运行 `docker build -t fingerbox-refactor-qa:local ./backend` 后，执行 `./scripts/verify-mygo-login.ps1` 可在隔离的 PostgreSQL 和 Rust 服务上验证真实账号登录、分组页面、窗口改名、会话重连以及跨团队缓存清理和批量删除的权限。执行 `node scripts/verify-f01-production.mjs --packaged --skip-build --image fingerbox-refactor-qa:local` 可构建连接同类临时服务的 Electron 在线安装包，验证包内程序的环境打开、去重、关闭、服务端重启和权限。测试仅写入临时用户目录。

`./scripts/verify-mygo-login.ps1 -ServiceOnly` 可独立运行服务端回归，包含回收站批量恢复、清空、预检后记录变更和团队权限测试。Windows 的完整验收还会实际点击回收站的两个删除确认对话框，并核对测试目录中的文件。

## Local API

正式 Electron 客户端登录后，本机脚本可通过 `127.0.0.1:54345` 使用当前桌面会话。显式传入的凭证按当前桌面账号校验。共享生产服务使用登录会话；独立开发部署可在系统设置中启用服务端的 `X-API-KEY`。

```powershell
$headers = @{
  'Content-Type' = 'application/json'
}

$result = Invoke-RestMethod `
  -Method Post `
  -Uri 'http://127.0.0.1:54345/browser/list' `
  -Headers $headers `
  -Body '{"page":0,"pageSize":20}'

$result.data.list
```

打开指定窗口：

```powershell
$result = Invoke-RestMethod `
  -Method Post `
  -Uri 'http://127.0.0.1:54345/browser/open' `
  -Headers $headers `
  -Body '{"id":"窗口ID"}'

$result.data.http   # CDP HTTP Endpoint
$result.data.ws     # CDP WebSocket Endpoint
```

常用接口：

| 接口 | 说明 |
| :--- | :--- |
| `GET /health` | 服务健康检查 |
| `GET /sse` | 窗口打开、关闭与 IP 同步事件流 |
| `POST /browser/list` | 分页查询窗口 |
| `POST /browser/add` / `/browser/update` | 创建或更新窗口 |
| `POST /browser/open` / `/browser/close` | 打开或关闭窗口 |
| `GET /browser/opened/list` | 查询运行中的窗口与 CDP 地址 |
| `POST /browser/build-args` | 生成 Chromium 启动参数与 Preferences 补丁 |
| `POST /browser/fingerprint/random` | 生成自洽的随机指纹 |
| `POST /group/*` | 分组管理 |
| `POST /proxy/*` | 代理池管理与检测 |

> 桌面 Local API 监听本机回环地址。Docker 服务默认使用 `54545`，生产部署通过 HTTPS 反向代理和登录鉴权提供服务。

## 项目结构

```text
figerbox/
├─ src/                 # React 桌面端页面、组件与 API 客户端
├─ electron/            # Electron 主进程、Host Browser、Local API
├─ backend/             # Rust Axum 服务端
├─ config/              # 构建与服务端地址配置
├─ deploy/              # 生产部署脚本
├─ docs/                # PRD、设计规范与界面截图
├─ runtime/             # 本地 Chromium 运行时（不提交到 Git）
├─ scripts/             # 本地启动脚本
└─ .github/workflows/   # CI、镜像构建、发布与部署流程
```

更多产品与设计说明：

- [产品需求文档](docs/PRD.md)
- [界面设计准则](docs/design/README.md)

## 生产部署

仓库内置的 `.github/workflows/production.yml` 会在推送 `main` 分支后执行：

1. 构建并冒烟测试 Rust Docker 镜像。
2. 构建 Windows x64 NSIS 安装包。
3. 通过受限 SSH 部署到生产服务器，并进行 HTTPS 健康检查。
4. 创建 GitHub Release，附带安装包、Docker 镜像归档与 `SHA256SUMS.txt`。

生产环境需配置 GitHub `production` Environment 中的以下 Secrets：

| Secret | 用途 |
| :--- | :--- |
| `PRODUCTION_SSH_PRIVATE_KEY` | 部署服务器 SSH 私钥 |
| `PRODUCTION_SSH_KNOWN_HOSTS` | 部署服务器 Host Key |

服务端通过 `BIT_DATABASE_URL` 或 `BIT_DATABASE_URL_FILE` 连接 PostgreSQL；生产数据库建议使用独立实例与独立数据库，并限制网络访问来源。

## 安全说明

- 所有写操作均应在服务端校验 Token、RBAC 权限与团队归属，不能仅依赖前端隐藏按钮。
- 建议为团队主账号启用强密码，并定期轮换 Local API Token。
- 生产环境应使用 HTTPS，限制 `54545` 端口的访问来源，并关闭不必要的调试接口。
- 浏览器缓存、Cookie 与代理凭据均涉及敏感信息，请仅存储在受控设备与受控服务端。

## 合规声明

本项目仅用于合法授权的账号管理、隐私隔离研究、自动化测试与多环境运维。请遵守目标平台服务条款及所在地法律法规，不得用于欺诈、绕过平台风控、侵犯他人隐私或其他违法用途。

本项目与 BitBrowser 官方无任何关联。

## 许可证

当前仓库未附带开源许可证文件。未经作者书面授权，请勿用于商业分发或闭源再发布。

## Star 趋势

如果这个项目对你有帮助，欢迎点一个 Star ⭐

[![GitHub Stars](https://img.shields.io/github/stars/ShuaiLeiLu/figerbox?style=for-the-badge&logo=github)](https://github.com/ShuaiLeiLu/figerbox/stargazers)

[![Star History Chart](https://api.star-history.com/svg?repos=ShuaiLeiLu/figerbox&type=Date)](https://star-history.com/#ShuaiLeiLu/figerbox&Date)

---

<div align="center">
  <sub>FingerBox · Built for isolated browser environments.</sub>
</div>
