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

## Local API

在桌面端进入 **系统设置 → 网络与 Local API**，启用 API 鉴权并生成 Token。请求时通过 `X-API-KEY` 传入 Token。

```powershell
$headers = @{
  'X-API-KEY'    = $env:FINGERBOX_API_KEY
  'Content-Type' = 'application/json'
}

$result = Invoke-RestMethod `
  -Method Post `
  -Uri 'http://127.0.0.1:54545/browser/list' `
  -Headers $headers `
  -Body '{"page":0,"pageSize":20}'

$result.data.list
```

打开指定窗口：

```powershell
$result = Invoke-RestMethod `
  -Method Post `
  -Uri 'http://127.0.0.1:54545/browser/open' `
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

> Local API 默认只应绑定本机回环地址。请勿将 `54545` 端口直接暴露到公网；生产环境应使用 HTTPS 反向代理、访问控制与独立 API Token。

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
