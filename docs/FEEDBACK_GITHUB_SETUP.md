# 用户需求反馈与 GitHub Issue 同步配置说明

智纹浏览器（FingerBox）内置了完整的 **用户需求/Bug 反馈 → GitHub Issues 自动同步** 闭环（含一期 + 二期能力）：

- **站内先落库、后同步**：所有反馈先写入 PostgreSQL（`feedbacks` 表），同步失败不丢单，后台每分钟自动重试（最多 8 次），也支持在界面手动重试。
- **截图附件支持**：支持点击上传、拖拽、弹窗内 `Ctrl+V` 直接粘贴截图（最多 4 张，单张 ≤ 5 MB，服务端魔数校验 PNG/JPG/GIF/WebP）。配置公网访问基址后，截图会自动以带随机访问令牌的 Markdown 图片内嵌到 GitHub Issue 中。
- **隐私保护**：用户填写的联系方式仅保存在站内数据库，**不会写入 GitHub Issue 正文**；自动诊断信息仅含客户端版本、OS、内核版本与当前页面，不含 Cookie、代理账密等敏感信息。管理员也可关闭「向普通成员展示 GitHub Issue 链接」。
- **处理状态双向同步**：支持配置 GitHub Webhook 实时接收 Issue 的 `open` / `closed` 状态变更，并通过 SSE 实时推送到客户端；即使不配置 Webhook，后端也会每 5 分钟自动轮询同步一次，管理员也可在界面点击「同步状态」立即刷新。

---

## 1. 创建最小权限 GitHub Token

推荐使用 GitHub **Fine-grained Personal Access Token**：

1. 打开 GitHub → **Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate new token**。
2. **Repository access**：选择 `Only select repositories`，勾选目标仓库（默认 `ShuaiLeiLu/figerbox`，也可单独建一个私有仓库承接用户反馈）。
3. **Repository permissions**：仅需开启 **Issues: Read and write**（其余保持 `No access`）。
4. 生成并复制 Token（`github_pat_...`）。

---

## 2. 配置方式（二选一，环境变量优先级更高）

### 方式 A：直接在客户端界面配置（推荐，无需登录服务器）

使用主账号或管理员登录客户端，进入 **系统设置 → 需求反馈与 GitHub**：

1. 填写目标仓库（`owner/repo`，如 `ShuaiLeiLu/figerbox`）与上一步生成的 GitHub Token。
2. 如服务器位于国内访问 GitHub 不稳定，可选填 **GitHub API 反代地址** 或 **出站代理**（支持 `http://` / `https://` / `socks5h://`）。
3. 填写 **公网访问基址**（生产环境自动默认为 `https://47.102.96.126/fingerbox`），用于在 GitHub Issue 中内嵌截图链接。
4. 点击 **测试连接** 验证仓库连通性与 Issues 开关，确认无误后点击 **保存反馈配置**。

### 方式 B：通过环境变量或 Docker Secret 注入

| 环境变量 | 说明 | 默认值 |
| --- | --- | --- |
| `BIT_GITHUB_TOKEN` / `BIT_GITHUB_TOKEN_FILE` | GitHub PAT（优先读取文件） | 空 |
| `BIT_GITHUB_REPO` | 目标仓库 `owner/repo`（配置后界面锁定） | `ShuaiLeiLu/figerbox` |
| `BIT_GITHUB_API_BASE` | GitHub API 地址 | `https://api.github.com` |
| `BIT_GITHUB_PROXY` | 访问 GitHub 使用的代理地址 | 空 |
| `BIT_PUBLIC_BASE_URL` | 对外可访问的后端基址（用于 Issue 内嵌截图） | 空（生产自动注入） |
| `BIT_GITHUB_WEBHOOK_SECRET` / `BIT_GITHUB_WEBHOOK_SECRET_FILE` | Webhook HMAC-SHA256 验签密钥 | 空 |
| `BIT_GITHUB_EXPOSE_ISSUE_URL` | 是否向普通成员展示 Issue 链接（`true`/`false`） | `true` |

---

## 3. 配置 GitHub Webhook（可选，实现实时状态回传）

1. 在「系统设置 → 需求反馈与 GitHub」中设置一个随机高强度 **Webhook Secret** 并保存（或通过 `BIT_GITHUB_WEBHOOK_SECRET` 注入）。
2. 复制页面上展示的 Webhook URL（生产为 `https://47.102.96.126/fingerbox/webhook/github`）。
3. 在 GitHub 目标仓库中进入 **Settings → Webhooks → Add webhook**：
   - **Payload URL**：粘贴上一步的 Webhook URL
   - **Content type**：`application/json`
   - **Secret**：填入相同的 Webhook Secret
   - **Which events would you like to trigger this webhook?**：选择 `Let me select individual events`，仅勾选 **Issues**
4. 保存后 GitHub 会发送 `ping` 事件，返回 HTTP 200 即表示对接成功。

---

## 4. 自动附加的 GitHub Labels

后端创建 Issue 时会自动附加以下标签（GitHub 会自动创建不存在的标签，也可预先在仓库中配置颜色）：

- 类型：`bug`（缺陷报告）、`enhancement`（功能需求）
- 来源：`user-feedback`
- 模块：`area:browser`、`area:fingerprint`、`area:proxy`、`area:synchronizer`、`area:rpa`、`area:extensions`、`area:team`、`area:settings`、`area:other`
- 严重度（仅 Bug）：`severity:normal`、`severity:major`、`severity:blocker`
