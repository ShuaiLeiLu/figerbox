# 智纹浏览器（FingerBox）— Docker Rust 后端 + Electron 桌面端 + C++ 指纹内核

独立多开指纹浏览器桌面软件，聚焦三大核心模块：**浏览器窗口**、**分组管理**、**代理 IP**。

## 架构概览（后端全量运行在 Docker 容器内）

- **Docker Rust 后端容器（`bitbrowser-lite-backend`）**：`backend/Dockerfile` + `docker-compose.yml`
  - 监听 `127.0.0.1:54545`（独立端口，不与原版比特浏览器 `54345` 冲突），**不在本机编译或运行任何 `bitbrowser-backend.exe`**
  - **PostgreSQL 持久化**：后端通过 `BIT_DATABASE_URL` 或 `BIT_DATABASE_URL_FILE` 连接已有实例。Docker 数据卷用于缓存和本地文件。
  - **完整业务与指纹引擎**：`axum` 提供 1:1 兼容原版的 `/browser/*`、`/group/*`、`/proxy/*`、`/checkagent`、`/browser/build-args`、`/stats`、`/configs/*`、`/sse` 接口
- **Electron 桌面端（Windows 宿主机）**：`electron/main.cjs` + `electron/host-browser.cjs` + React 18 / Tailwind CSS
  - 仅连接 Docker 后端（`http://127.0.0.1:54545`），只负责宿主机桌面 GUI 能力：拉起本地 C++ 指纹内核 `adryfish/fingerprint-chromium 148.0.7778.215`、宿主机本地回环代理账密桥接（HTTP Basic / SOCKS5 RFC 1929 / SSH `-D`）、CDP 窗口宫格平铺/地理定位/优雅关闭、以及本地 `BrowserCache/<id>` 管理。

## 正式环境与发布

- GitHub 构建的 Windows 安装包预配置正式 API 地址。
- 推送至 `main` 会触发 GitHub Actions。工作流构建 Linux Docker 镜像和 Windows x64 安装包，通过 SSH 触发服务器下载并校验镜像归档，核验 HTTPS 后创建 GitHub Release。Release 附带安装包、Docker 镜像归档和 SHA-256 校验文件。
- 生产环境通过 Docker Compose 运行 `fingerbox-backend`，通过内部 Docker 网络连接已有 `postgres` 实例中的 FingerBox 独立数据库。连接信息存放在服务器的私有文件中。生产 HTTPS 由服务器 `/opt/caddy` 的共享 Caddy 提供。首次使用时，在登录页注册团队主账号。
- 生产部署使用 GitHub `production` 环境中的 `PRODUCTION_SSH_PRIVATE_KEY` 和 `PRODUCTION_SSH_KNOWN_HOSTS`。服务器上的受限 SSH 密钥调用 `/opt/fingerbox/deploy.sh`，健康检查失败时恢复到上一个可用版本。

## 界面设计

界面遵循 [docs/design](docs/design/README.md) 中的设计准则。改界面前请先阅读。

## 本地开发

```powershell
# 1. 启动 Docker 中的 Rust 后端（首次会自动构建镜像）
$env:BIT_DATABASE_URL = 'postgresql://USER:PASSWORD@host.docker.internal:5432/fingerbox?sslmode=disable'
docker compose up -d --build

# 2. 启动桌面端（或直接运行一键脚本，脚本会自动检查/启动 Docker 后端再打开 Electron）
.\scripts\start.ps1
```

## 常用维护命令

```powershell
# 查看 Docker 后端状态与日志
docker compose ps
docker compose logs -f backend

# 停止 Docker 后端
docker compose down

# 重新构建前端渲染层
npm run build:renderer
```

## 本地自动化 API（Docker 后端 `http://127.0.0.1:54545`）

在同一台 Windows 电脑启动 FingerBox 并登录。主账号可在「系统设置 → 网络与 Local API」启用 Local API Token，然后在脚本的 HTTP 请求中通过 `X-API-KEY` 传入 Token。关闭 Token 后，窗口操作和运行状态接口仍接受有效的 `Authorization: Bearer <登录会话>`。使用 Token 时，桌面客户端需以主账号登录。Token 重置后旧 Token 即失效。

向 `POST /browser/open` 发送 `{"id":"窗口ID"}`。响应提供桌面窗口的 `id`、`pid`、Chromium 主版本 `coreVersion` 和本机 CDP 地址 `http`、`ws`。脚本连接该 CDP 地址即可控制已打开的窗口。再次打开同一窗口会返回现有进程及连接地址。使用相同 ID 调用 `POST /browser/close` 关闭窗口。没有当前账号的桌面连接时，开关窗请求返回 HTTP 503。

| 接口 | 说明 |
| :--- | :--- |
| `GET /health` | 容器健康检查 |
| `GET /sse` | 实时事件流（`browser-opening-msg` / `browser-opened` / `browser-closed` / `sync-last-ip`） |
| `POST /browser/list` | 分页/分组/关键字/运行状态筛选窗口列表 |
| `POST /browser/add` / `/browser/update` | 创建或更新窗口与指纹配置 |
| `POST /browser/open` / `/browser/close` | 通过桌面端打开或关闭指定窗口 |
| `GET /browser/opened/list` | 查询当前账号有权操作的运行中窗口及本机 CDP 地址 |
| `POST /browser/build-args` | Rust 后端生成 C++ `fingerprint-chromium` 启动参数与 `Preferences` 补丁 |
| `POST /browser/fingerprint/random` | 生成自洽随机指纹配置 |
| `POST /group/list` / `/group/add` / `/group/edit` / `/group/delete` | 分组管理 |
| `POST /proxy/list` / `/proxy/add` / `/proxy/batch-add` / `/proxy/check` / `/checkagent` | 代理池管理与出口 IP 地理信息探测 |
