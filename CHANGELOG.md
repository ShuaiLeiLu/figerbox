# 更新日志 (Changelog)

本文档记录 **智纹浏览器（FingerBox）** 每个版本的核心新增功能、指纹防护强化、性能优化与问题修复。

---

## [Unreleased]

### ✨ 窗口列表新增备注列
- **新增「备注」列并支持行内快捷编辑**：窗口列表在「名称」列右侧新增固定宽度备注列，支持单行截断与悬停查看完整备注；点击单元格即可就地输入修改（回车或失焦自动保存、`Esc` 取消）。

---

## [v1.0.36] - 2026-12-08

### 🎨 平台选择器浮层 UI 重构
- **Portal 浮层防裁切定位**：`PlatformPicker` 改用 `createPortal` 渲染并自动右对齐与边界防溢出（底部空间不足时自动向上弹出），彻底解决在编辑抽屉中被右侧滚动条裁切的问题。
- **消除横向滚动条与视觉打磨**：分类标签改为自动换行双行胶囊布局；重构磨砂浅色浮层、低饱和圆角徽章与防碰撞列表排版，并支持键盘方向键与回车快捷选择。

---

## [v1.0.36] - 2026-12-08

### 🔒 需求反馈配置内置与界面精简
- **移除客户端「需求反馈与 GitHub」设置面板**：不再在桌面端系统设置中暴露 GitHub 仓库、PAT Token、Webhook Secret、反代地址等运维参数，同步精简反馈弹窗提示文案。
- **服务端内置反馈默认配置与只读密钥挂载**：后端默认内置 `ShuaiLeiLu/figerbox` 仓库、`https://api.github.com` 与公网访问基址；生产编排 `deploy/compose.yml` 自动挂载宿主机只读密钥目录（`/opt/fingerbox/secrets`），实现客户端零配置、源码零密钥泄露。

---

## [v1.0.35] - 2026-12-08

### ✨ 用户反馈与批量建窗增强
- **新增应用内问题反馈与 GitHub Issue 双向同步**：支持顶栏快捷提交反馈、上传截图附件、查看提交记录、失败重试与 GitHub Webhook 状态自动回传（见 `docs/FEEDBACK_GITHUB_SETUP.md`）。
- **升级批量创建窗口体验**：拆分为独立的 `BatchCreateModal`，支持文本批量粘贴导入与解析（`textImportParser.ts`）并接入云登级可搜索平台选择器。

### 🎨 窗口配置与平台选择器升级
- **新增云登级可搜索平台选择器**：内置 8 大分类共 80+ 主流平台（邮箱服务、跨境电商、社交媒体、国内平台、支付金融、广告投放、AI 与开发、问卷网赚），支持按中文名、英文名、拼音简写与域名实时模糊搜索、分类筛选及自定义平台，并兼容已导入的云登平台名称（如 `Gmail邮箱`）准确回显与一键带入默认登录网址；同步接入批量创建窗口与安全工作台「一键启动」。
- **默认窗口尺寸统一升级为 `1920×1080`**：新建窗口、随机指纹与默认边界均升级为 `1920×1080`，并在编辑窗口修改宽高时自动同步更新已缓存的 `window_bounds`，彻底解决修改宽高后仍按旧缓存 `1280×720` 打开的问题。

---

## [v1.0.32] - 2026-12-08

### 🛡️ Google 登录防检测硬化（对标云登零 JS 污染架构）
- **原生内核零 MAIN 世界原型链注入**：在真实匹配的 `fingerprint-chromium`（如 `148` / `144` / `150` / `142`）内核下，指纹完全交由 C++ 底层启动参数完成，彻底移除经由 CDP `Page.addScriptToEvaluateOnNewDocument` 注入网页 `MAIN` 世界的 30+ 项原型链劫持（不再改写 `Function.prototype.toString`、不再给 `HTMLElement.prototype.style` 套 `Proxy`、不再篡改 `HTMLIFrameElement.prototype.contentWindow`、`fetch`/`XHR`/`WebSocket`/`WebGL`），避免触发 Google BotGuard「此浏览器或应用可能不安全」拦截。
- **消除常驻 CDP 调试暂停**：原生内核下不再对每个新标签页和 iframe 启用 `Target.setAutoAttach(waitForDebuggerOnStart: true)`，且跳过 `accounts.google.com` 与 `challenges.cloudflare.com` 等高敏认证域，保证零调试器附着痕迹。
- **账密自动填充迁移至扩展 `ISOLATED` 隔离世界**：参照云登 `Env/content.js` 架构，改为通过 MV3 内置扩展 `AutoFillExt`（默认 `ISOLATED` 沙箱、`document_idle`）执行自动填充，网页 `MAIN` 世界完全不可见。
- **修复 `navigator.languages` 带 `;q=0.9` 异常特征**：清理后端与客户端 `--accept-lang=` 参数中的权重后缀（由 `["en-US", "en;q=0.9"]` 修正为原生 `["en-US", "en"]`），并移除原生桌面内核下多余的 `--user-agent=` 强制覆盖以保持 `User-Agent` 与 `Sec-CH-UA` 完全原生一致。

---

## [v1.0.31] - 2026-12-07

### ✨ 全平台桌面端发布（Windows / macOS / Linux）
- **新增 macOS 桌面安装包**：内置真实 C++ 指纹内核 `Chromium 148.0.7778.215`，提供 `.dmg` 安装镜像与 `.zip` 绿色压缩包，支持 Dock 激活与原生应用图标。
- **新增 Linux 桌面安装包**：内置真实 C++ 指纹内核 `Chromium 148.0.7778.215`，提供 `.AppImage` 免安装版与 `.deb`（Ubuntu/Debian）安装包。
- **跨平台内核发现与按需下载**：`host-browser.cjs` 全面适配 Windows（`.zip` / `chrome.exe`）、macOS（`.dmg` / `Chromium.app`）与 Linux（`.tar.xz` / `chrome`）多内核自动下载、解压与进程管理。
- **优化 GitHub Release 发布说明**：每次发版自动生成结构化中文更新说明、分类变更清单、全平台产物清单与 SHA-256 校验指引。

### 🛡️ 指纹一致性与启动稳定性修复
- **强制真实内核大版本对齐**：启动期若遇上游无独立二进制的历史版本（如 `Chrome 147` / `141`），自动对齐实际运行的真实 Chromium 二进制版本并同步锁死 `User-Agent`、`--fingerprint-brand-version` 与 `Sec-CH-UA`，彻底消除跨版本 JS Hook 伪装特征。
- **Chromium 缓存防降级保护**：启动窗口前自动检测 `BrowserCache/<id>` 中的 `Last Version` / `Last Browser`，阻止低版本内核打开高版本缓存目录导致的白屏闪退。
- **外部导入自动对齐真实内核**：从比特浏览器、AdsPower、Dolphin、云登等外部指纹浏览器导入或深度采集时，自动将不可用版本号向上对齐到最近的真实可下载内核。
- **配置界面体验优化**：随机生成指纹不再保留无效旧版本；非目录内核警告条新增「一键对齐真实内核」快捷按钮。

---

## 历史核心能力演进汇总

### 🔒 C++ 引擎级防关联与指纹隔离
- **原生 C++ 指纹参数对齐**：支持屏幕分辨率、DPR、CPU 核心数、设备内存、WebGL/WebGPU 显卡参数表、扩展过滤、WebRTC 三模式（含公网 IP 替换与禁用非代理 UDP）、StorageQuota 与 Battery 隔离。
- **多内核自动下载管理**：内置 `Chromium 148`，并支持按需自动下载并校验多版本真实 `fingerprint-chromium` 内核。
- **跨上下文防泄露**：覆盖主窗口、同步 `about:blank`/`srcdoc` iframe 及 Web Worker / SharedWorker / ServiceWorker 一致性对齐。
- **OAuth 本地回环直连**：自动剥离 `<-loopback>`，确保本地 OAuth 回调地址（`localhost` / `127.0.0.1`）直连不走远程代理。

### 🔌 1:1 比特浏览器本地接口与 Cookie 体系
- **本机 Local API（`127.0.0.1:54345`）**：完全对齐比特浏览器本地端口与协议，自动复用桌面端已登录会话，无需重复配置 Token。
- **本地专属 Cookie 存储与实时同步**：Cookie 仅保存在本机不上传云端；支持运行中定期 CDP 快照、关闭窗口时自动回写、以及离线状态无头提取，保证 `/browser/detail` 持续返回最新 HttpOnly Cookie。
- **防覆盖注入保护**：引入基于哈希的首次注入保护，避免重启窗口时覆盖已登录的动态会话与 Google 轮换令牌。

### 🚀 启动性能与账号工作台体验
- **极速启动链路**：HTTPS Keep-Alive 连接复用、并行接口拉取、9 秒三节点并行 GeoIP 测速与缓存、SOCKS5 桥接 `TCP_NODELAY`、以及非阻塞状态上报。
- **账号安全工作台（启动页）**：实时展示出口 IP 与归属地、代理健康状态、纯 JS RFC 6238 离线 2FA 动态验证码、一键启动与实时运行时指纹检测。
- **自动填充与批量运维**：基于 CDP `Target.setAutoAttach` 的 SPA 账号/密码/2FA 自动填充；支持表格内一键修改/创建分组、窗口排序记忆、密码显隐切换与外部指纹浏览器一键迁移。
