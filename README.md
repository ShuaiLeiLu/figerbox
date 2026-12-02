# 智纹浏览器（FingerBox）— Docker Rust 后端 + Electron 桌面端 + C++ 指纹内核

独立多开指纹浏览器桌面软件，聚焦三大核心模块：**浏览器窗口**、**分组管理**、**代理 IP**。

## 架构概览（后端全量运行在 Docker 容器内）

- **Docker Rust 后端容器（`bitbrowser-lite-backend`）**：`backend/Dockerfile` + `docker-compose.yml`
  - 监听 `127.0.0.1:54545`（独立端口，不与原版比特浏览器 `54345` 冲突），**不在本机编译或运行任何 `bitbrowser-backend.exe`**
  - **SQLite 持久化**：容器内动态链接 `libsqlite3.so.0`（WAL 模式），数据持久化至 Docker Volume `bitbrowser_lite_data:/data/db.sqlite`
  - **完整业务与指纹引擎**：`axum` 提供 1:1 兼容原版的 `/browser/*`、`/group/*`、`/proxy/*`、`/checkagent`、`/browser/build-args`、`/stats`、`/configs/*`、`/sse` 接口
- **Electron 桌面端（Windows 宿主机）**：`electron/main.cjs` + `electron/host-browser.cjs` + React 18 / Tailwind CSS
  - 仅连接 Docker 后端（`http://127.0.0.1:54545`），只负责宿主机桌面 GUI 能力：拉起本地 C++ 指纹内核 `adryfish/fingerprint-chromium 148.0.7778.215`、宿主机本地回环代理账密桥接（HTTP Basic / SOCKS5 RFC 1929 / SSH `-D`）、CDP 窗口宫格平铺/地理定位/优雅关闭、以及本地 `BrowserCache/<id>` 管理。

## 快速启动

```powershell
# 1. 启动 Docker 中的 Rust 后端（首次会自动构建镜像）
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

| 接口 | 说明 |
| :--- | :--- |
| `GET /health` | 容器健康检查 |
| `GET /sse` | 实时事件流（`browser-opening-msg` / `browser-opened` / `browser-closed` / `sync-last-ip`） |
| `POST /browser/list` | 分页/分组/关键字/运行状态筛选窗口列表 |
| `POST /browser/add` / `/browser/update` | 创建或更新窗口与指纹配置 |
| `POST /browser/build-args` | Rust 后端生成 C++ `fingerprint-chromium` 启动参数与 `Preferences` 补丁 |
| `POST /browser/fingerprint/random` | 生成自洽随机指纹配置 |
| `POST /group/list` / `/group/add` / `/group/edit` / `/group/delete` | 分组管理 |
| `POST /proxy/list` / `/proxy/add` / `/proxy/batch-add` / `/proxy/check` / `/checkagent` | 代理池管理与出口 IP 地理信息探测 |
