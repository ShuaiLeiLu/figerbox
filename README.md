<div align="center">

# FingerBox · 智纹浏览器

**独立部署的多环境指纹浏览器**

面向跨境电商、社媒矩阵运营、广告投放、多账号协作与自动化测试场景，提供跨平台原生桌面端、服务端与 Chromium 指纹内核的一体化解决方案。

[![Release](https://img.shields.io/github/v/release/ShuaiLeiLu/figerbox?style=flat-square&logo=github)](https://github.com/ShuaiLeiLu/figerbox/releases)
[![Stars](https://img.shields.io/github/stars/ShuaiLeiLu/figerbox?style=flat-square&logo=github)](https://github.com/ShuaiLeiLu/figerbox/stargazers)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20(x64%20%2F%20ARM64)-0078D4?style=flat-square)](https://github.com/ShuaiLeiLu/figerbox/releases)
[![Go](https://img.shields.io/badge/Go-MyGo-00ADD8?style=flat-square&logo=go&logoColor=white)](https://github.com/egoist/mygo)
[![React](https://img.shields.io/badge/React-18-61DAFB?style=flat-square&logo=react&logoColor=black)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-Axum-000000?style=flat-square&logo=rust)](https://github.com/tokio-rs/axum)
[![Docker](https://img.shields.io/badge/Docker-ready-2496ED?style=flat-square&logo=docker)](https://www.docker.com/)

</div>

## 项目简介

FingerBox 是一套由 **MyGo 原生桌面壳 + Rust 本机宿主进程 + Rust 服务端 + C++ Chromium 指纹内核** 组成的独立多开指纹浏览器。每个浏览器窗口拥有独立的 `UserDataDir`、Cookie、LocalStorage、IndexedDB 与缓存目录，并通过 C++ 层注入一致的浏览器指纹与网络环境，降低多账号操作中的环境关联风险。

系统支持全平台 6 大架构（Windows x64/ARM64、macOS Apple Silicon/Intel、Linux x64/ARM64）、Docker 私有化部署、团队分级权限、代理池、窗口批量管理、实时 CDP 同步器、RPA 自动化与 Local API。

## 核心能力

| 模块 | 能力 |
| :--- | :--- |
| **多开与隔离** | 独立 `UserDataDir`；Cookie、LocalStorage、IndexedDB、缓存完全隔离；支持批量创建、克隆、导入导出、标签、收藏与窗口回收站 |
| **指纹引擎** | 基于 `fingerprint-chromium 148`；Canvas、WebGL、AudioContext、ClientRects 噪声；UA、Client Hints、时区、语言、地理位置、WebRTC、分辨率、DPR、CPU、内存与设备参数 |
| **代理网络** | HTTP / HTTPS / SOCKS5 / SSH；代理账密本地桥接；批量导入、连通性检测、GeoIP 识别、代理池分配与动态刷新 |
| **团队协作** | 主账号、管理员、经理、成员四级身份；RBAC 权限树；窗口分享、转移、分组授权与操作审计 |
| **效率工具** | 多窗口宫格排列、实时 CDP 窗口同步器、RPA 自动化与 Cookie 机器人、扩展中心、启动安全台、自动填充助手、Cookie 与缓存清理、启动前网络风控 |
| **自动化接入** | 兼容 BitBrowser 风格的 Local API（`127.0.0.1:54345`）；`/browser/open` 返回本机 CDP `http` 与 `ws` 地址，可接入 Playwright、Puppeteer、Selenium 等框架 |
| **私有化部署** | Rust 服务端运行于 Docker；PostgreSQL 持久化；支持 HTTPS 反向代理与客户端签名一键在线更新 |

## 系统架构

```mermaid
flowchart LR
    Desktop["MyGo 桌面端<br/>系统 WebView + React"] -->|HTTP / SSE| API["Rust 服务端<br/>Axum + RBAC"]
    API --> DB[("PostgreSQL")]

    Desktop -->|JSON-RPC| Host["Rust 本机宿主进程<br/>进程管理 + 代理桥接 + CDP + Local API"]
    Host --> Chromium["fingerprint-chromium 148<br/>独立 UserDataDir"]
    Host -->|CDP WebSocket| Chromium

    Client["Playwright / Puppeteer / Selenium"] -->|Local API + CDP| Host
```

- **MyGo 桌面端（`desktop/` + `src/`）**：调用系统原生 WebView（WebView2 / WKWebView / WebKitGTK）渲染 React 界面，体积仅 5~7 MB，并内置 Ed25519 签名在线更新。
- **Rust 本机宿主（`desktop-host/`）**：负责本地 Chromium 进程、C++ 指纹参数、代理认证桥接、启动安全台、CDP 同步器/RPA、本地 Cookie 快照、窗口排列与 Local API。
- **Rust 服务端（`backend/`）**：负责认证、RBAC、窗口与分组、代理池、扩展、回收站、日志、RPA 任务、配置与指纹参数生成。
- **PostgreSQL**：持久化团队、账号、窗口、代理、权限与审计数据。

## 技术栈

| 层级 | 技术 |
| :--- | :--- |
| 桌面端 | Go 1.27 (MyGo)、React 18、TypeScript 5、Vite 6、Tailwind CSS 3 |
| 本机宿主 | Rust (`desktop-host`)、Hyper、Tokio、CDP WebSocket |
| 服务端 | Rust、Axum 0.8、Tokio、PostgreSQL |
| 浏览器内核 | C++ `fingerprint-chromium 148`、Chromium CDP |
| 部署与发布 | Docker、Docker Compose、GitHub Actions |

## 快速开始

### 下载安装

从 [GitHub Releases](https://github.com/ShuaiLeiLu/figerbox/releases) 下载对应系统与架构的安装包：

| 平台 | 架构 | 安装包 |
| :--- | :--- | :--- |
| **Windows** | x64 / ARM64 | `fingerbox-setup-<version>-amd64.exe` / `arm64.exe` |
| **macOS** | Apple Silicon / Intel | `fingerbox-<version>-arm64.dmg` / `amd64.dmg` |
| **Linux** | x64 / ARM64 | `fingerbox_<version>_<arch>.deb` / `fingerbox-<version>-linux-<arch>.tar.gz` |

> macOS 首次打开若提示无法验证开发者，可在终端执行 `xattr -cr "/Applications/FingerBox.app"`。

### 本地开发与打包

环境要求：Node.js 22+、Go 1.27.3、Rust 稳定版、Docker 与 PostgreSQL。

```bash
git clone https://github.com/ShuaiLeiLu/figerbox.git
cd figerbox
npm ci

# 1. 启动 Docker 后端
export BIT_DATABASE_URL='postgresql://USER:PASSWORD@host.docker.internal:5432/fingerbox?sslmode=disable'
docker compose up -d --build

# 2. 构建桌面端安装包（按当前平台与架构原生编译）
# Windows:
npm run dist:win:mygo
# macOS / Linux:
npm run dist:mygo
```

构建产物输出在 `release/mygo/<platform>-<arch>/`，并附带 `installer.json`。

Windows x64 和 ARM64 构建需要对应架构的 Rust MSVC 工具链与 Visual Studio C++ 生成工具。在线包和离线包都会将 CRT 静态链接到 `fingerbox-host.exe`。打包脚本会核对后台程序的架构、检查是否仍导入 VC++ 可再发行组件，并在临时数据目录中验证后台能响应状态请求。任一检查失败都会停止打包。客户端仍需要 WebView2 Runtime。

## Local API

桌面端登录后默认在 `127.0.0.1:54345` 启动 Local API（可通过 `FINGERBOX_LOCAL_API_PORT` 调整端口，设为 `0` 关闭）。

```bash
curl -X POST http://127.0.0.1:54345/browser/list \
  -H 'Content-Type: application/json' \
  -d '{"page":0,"pageSize":20}'
```

打开指定窗口并获取 CDP 连接地址：

```bash
curl -X POST http://127.0.0.1:54345/browser/open \
  -H 'Content-Type: application/json' \
  -d '{"id":"窗口ID"}'
```

常用接口：

| 接口 | 说明 |
| :--- | :--- |
| `GET /health` | 服务健康检查 |
| `POST /browser/list` | 分页查询窗口 |
| `POST /browser/add` / `/browser/update` | 创建或更新窗口 |
| `POST /browser/open` / `/browser/close` | 打开或关闭窗口（返回 `http` / `ws` CDP 端点） |
| `POST /browser/opened` | 查询运行中的窗口 |
| `POST /windowbounds/flexable` / `/windowbounds` | 窗口平铺与自定义排列 |
| `POST /cache/clear` / `/cookies/clear` | 清理本地缓存或 Cookie |
| `POST /group/*` / `/recycle/*` | 分组与回收站管理 |

## 项目结构

```text
figerbox/
├─ src/                 # React 桌面端页面、组件与 API 客户端
├─ desktop/             # MyGo 原生桌面壳、系统托盘与签名在线更新
├─ desktop-host/        # Rust 本机宿主进程（指纹内核、CDP、代理桥接、Local API）
├─ backend/             # Rust Axum 服务端
├─ build/               # 应用图标资源
├─ config/              # 内核目录、外部导入与生产服务地址配置
├─ deploy/              # 生产部署与迁移脚本
├─ scripts/             # 打包、更新清单签名与发版说明脚本
└─ .github/workflows/   # 生产部署与全平台发版工作流
```

## 生产部署

- `.github/workflows/production.yml`：推送 `main` 后自动构建并冒烟测试 Rust 后端 Docker 镜像，通过受限 SSH 部署至生产服务器并校验 HTTPS 健康状态。
- `.github/workflows/github-release-mygo.yml`：手动触发（`workflow_dispatch`）构建全平台 6 大架构客户端，生成 Ed25519 签名更新清单并发布 GitHub Release。

生产环境需在 GitHub `production` Environment 配置以下 Secrets：

| Secret | 用途 |
| :--- | :--- |
| `PRODUCTION_SSH_PRIVATE_KEY` | 部署服务器 SSH 私钥 |
| `PRODUCTION_SSH_KNOWN_HOSTS` | 部署服务器 Host Key |

## 安全与合规声明

- 所有写操作均在服务端校验 Token、RBAC 权限与团队归属；浏览器缓存、Cookie 与代理凭据仅存储在受控设备与受控服务端。
- 本项目仅用于合法授权的账号管理、隐私隔离研究、自动化测试与多环境运维，请遵守目标平台服务条款及所在地法律法规。
- 本项目与 BitBrowser 官方无任何关联。

---

<div align="center">
  <sub>FingerBox · Built for isolated browser environments.</sub>
</div>
