use super::Toolset;
use serde_json::{json, Value};

// ==================== MCP Tool Catalog (39 Tools) ====================

pub fn tool_definitions() -> Value {
    tool_definitions_for(Toolset::Full)
}

pub fn tool_definitions_for(toolset: Toolset) -> Value {
    let all = all_tool_definitions();
    let filtered: Vec<Value> = all
        .into_iter()
        .filter(|t| {
            t.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| toolset.allows(n))
        })
        .collect();
    Value::Array(filtered)
}

fn all_tool_definitions() -> Vec<Value> {
    vec![
        // ---------- Windows & Fingerprints (8) ----------
        json!({
            "name": "list_windows",
            "description": "分页查询 FingerBox 窗口列表（支持关键词、分组筛选，自动脱敏密码与 2FA 密钥）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page": { "type": "integer", "default": 0 },
                    "pageSize": { "type": "integer", "default": 20 },
                    "keyword": { "type": "string", "description": "按名称/备注/平台搜索" },
                    "groupId": { "type": "string", "description": "按分组 ID 筛选" }
                }
            }
        }),
        json!({
            "name": "get_window",
            "description": "查询单个窗口的指纹与基础配置（自动隐藏明文密码、2FA 密钥和代理密码）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "create_window",
            "description": "创建新的隔离指纹窗口（按真机模板无放回抽样，支持 stealth 高隐匿或 isolation 强隔离模式）。",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "osName": { "type": "string", "enum": ["Windows", "macOS", "Linux"], "default": "Windows" },
                    "noiseMode": { "type": "string", "enum": ["stealth", "isolation"], "default": "stealth" },
                    "groupId": { "type": "string" },
                    "platform": { "type": "string" },
                    "url": { "type": "string" },
                    "remark": { "type": "string" },
                    "tags": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "open_window",
            "description": "启动指定 ID 的隔离指纹浏览器窗口，并返回本机 CDP 调试端点（http 与 ws）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "close_window",
            "description": "关闭正在运行的指纹浏览器窗口并回写本地 Cookie。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "list_opened_windows",
            "description": "列出当前本机所有正在运行的指纹窗口及其序号、CDP 端点、活动页面 URL 与记忆标记。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "arrange_windows",
            "description": "将已打开的浏览器窗口按宫格自动平铺排列。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "seqlist": { "type": "array", "items": { "type": "integer" } }
                }
            }
        }),
        json!({
            "name": "bring_window_to_front",
            "description": "将指定运行中的指纹浏览器窗口置顶并聚焦（常用于人工扫码/验证码接管）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Proxy, Cookies & 2FA (4) ----------
        json!({
            "name": "check_proxy",
            "description": "检测代理连通性并识别出口 IP、国家/地区与时区。",
            "inputSchema": {
                "type": "object",
                "required": ["proxyType", "host", "port"],
                "properties": {
                    "proxyType": { "type": "string", "enum": ["http", "https", "socks5", "ssh"] },
                    "host": { "type": "string" },
                    "port": { "type": "integer" },
                    "proxyUserName": { "type": "string" },
                    "proxyPassword": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_cookies",
            "description": "读取指定窗口的本地 Cookie（运行中通过 CDP 实时导出，未运行则读取本机快照）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "clear_cache",
            "description": "清理指定窗口的本地浏览器缓存文件。",
            "inputSchema": {
                "type": "object",
                "required": ["ids"],
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "exceptExtensions": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "get_totp_code",
            "description": "为已绑定 2FA 密钥的窗口离线计算当前 6 位动态验证码（绝不向大模型暴露原始密钥）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Stealth Page Control (20) ----------
        json!({
            "name": "list_tabs",
            "description": "列出指定运行窗口当前打开的所有网页标签页（targetId、title、url）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "new_tab",
            "description": "在指定运行窗口中新建标签页并打开目标 URL。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "open_or_reuse_tab",
            "description": "幂等打开网址：若窗口已存在同域名/同路径标签页则复用并激活，避免重试产生重复标签。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "activate_tab",
            "description": "切换到指定运行窗口中的目标标签页。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "targetId"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "close_tab",
            "description": "关闭指定运行窗口中的目标标签页。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "targetId"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "navigate_page",
            "description": "将指定运行窗口的标签页导航到新 URL（仅允许 http/https）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "url"],
                "properties": {
                    "id": { "type": "string" },
                    "url": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "navigate_history",
            "description": "执行浏览器历史导航（后退 back / 前进 forward / 刷新 reload）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "action"],
                "properties": {
                    "id": { "type": "string" },
                    "action": { "type": "string", "enum": ["back", "forward", "reload"] },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "wait_for_page",
            "description": "轮询等待页面元素或指定文本达到目标状态（visible / hidden / attached）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string", "description": "支持 @N / loc=text: / CSS / >>>" },
                    "text": { "type": "string", "description": "等待正文出现或消失的关键词" },
                    "state": { "type": "string", "enum": ["visible", "hidden", "attached"], "default": "visible" },
                    "timeoutMs": { "type": "integer", "default": 10000 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "snapshot_page",
            "description": "在隔离世界中抓取页面结构化快照：穿透 Shadow DOM 与同源 iframe，暴露隐藏文件上传框，返回持久 @1/@2 元素引用、弹窗状态与分页正文摘要。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" },
                    "maxElements": { "type": "integer", "default": 100 },
                    "scope": { "type": "string", "enum": ["all", "viewport"], "default": "all" },
                    "includeText": { "type": "boolean", "default": true },
                    "textOffset": { "type": "integer", "default": 0 }
                }
            }
        }),
        json!({
            "name": "click_page",
            "description": "点击页面元素或坐标（支持 @1 引用、loc=text:、CSS、Shadow/iframe >>> 与跨源 iframe；支持 dialog='accept'|'dismiss' 原子处理弹窗，自动返回新开标签 popups）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string", "description": "@1 / loc=text:登录 / CSS / host >>> button" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "dialog": { "type": "string", "enum": ["accept", "dismiss"], "description": "可选：点击可能弹出 alert/confirm/prompt 时声明处理方式，防止阻塞" },
                    "promptText": { "type": "string", "description": "可选：dialog=accept 且为 prompt 弹窗时的填入文本" },
                    "purpose": { "type": "string", "description": "如为发布/提交/支付类点击可标明 publish_or_submit" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "fill_page",
            "description": "聚焦输入框并输入文本（支持 @1 引用与 Shadow/iframe；auto 模式在社媒页启用拟人击键与长文无剪贴板分段输入）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "text"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean", "default": true },
                    "submit": { "type": "boolean", "default": false },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "hover_page",
            "description": "将鼠标悬停到指定元素（@N / loc= / CSS）或坐标以触发下拉菜单/悬浮态。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "drag_page",
            "description": "将源元素拖拽到目标元素（支持 @N 引用与 CSS 选择器）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "fromSelector", "toSelector"],
                "properties": {
                    "id": { "type": "string" },
                    "fromSelector": { "type": "string" },
                    "toSelector": { "type": "string" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "select_option",
            "description": "为 <select> 下拉框按 value 或可见文案选择选项并触发原生 change 事件。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "value"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "value": { "type": "string", "description": "选项的 value 或显示文本" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "upload_file",
            "description": "直接向 <input type=\"file\">（含 snapshot_page 暴露的 hidden 控件）绑定本地绝对路径文件，无需操作系统弹窗。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "selector", "files"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "files": { "type": "array", "items": { "type": "string" } },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "handle_dialog",
            "description": "处理当前阻塞的浏览器 alert/confirm/prompt 弹窗。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "accept": { "type": "boolean", "default": true },
                    "promptText": { "type": "string" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "download_click",
            "description": "点击下载触发元素（@N / loc= / CSS / 坐标）并等待文件完整下载落盘到隔离下载目录，返回本地路径与文件大小。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "selector": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "timeoutSeconds": { "type": "integer", "default": 45 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "compare_windows_snapshots",
            "description": "并行抓取多个运行中指纹窗口（最多 8 个）的页面快照用于横向对比 URL、标题、弹窗与核心正文。",
            "inputSchema": {
                "type": "object",
                "required": ["ids"],
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" } },
                    "maxElements": { "type": "integer", "default": 30 }
                }
            }
        }),
        json!({
            "name": "ask_account_choice",
            "description": "当匹配到多个候选窗口无法唯一确定，或希望操作员直观勾选本次要操作的窗口时，向用户弹出可勾选的窗口选择卡片。",
            "inputSchema": {
                "type": "object",
                "required": ["question", "candidateWindowIds"],
                "properties": {
                    "question": { "type": "string" },
                    "candidateWindowIds": { "type": "array", "items": { "type": "string" } },
                    "allowMultiple": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "load_skill",
            "description": "按名称加载用户已挂载并启用的本地 SKILL.md 技能说明正文。",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "技能名称（来自系统提示中的本地技能目录）" }
                }
            }
        }),
        json!({
            "name": "press_key",
            "description": "向当前焦点发送原生按键事件（Enter / Tab / Escape / Backspace / ArrowDown 等）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "key"],
                "properties": {
                    "id": { "type": "string" },
                    "key": { "type": "string" },
                    "isSubmit": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "scroll_page",
            "description": "通过原生 CDP mouseWheel 滚动页面（deltaY > 0 向下，< 0 向上；auto/human 模式在社媒高风控页自动启用惯性动量分步滚动）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "deltaY": { "type": "integer", "default": 520 },
                    "deltaX": { "type": "integer", "default": 0 },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "screenshot_page",
            "description": "截取指定运行窗口的页面图像（JPEG Base64，支持 fullPage=true 截取整页长图，内置视觉闭环可直接看图决策）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "quality": { "type": "integer", "default": 72 },
                    "fullPage": { "type": "boolean", "default": false },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "capture_network_json",
            "description": "监听并捕获页面发出的 JSON 接口响应（可选先导航到指定 URL，按 urlPatterns 过滤）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "urlPatterns": { "type": "array", "items": { "type": "string" } },
                    "navigateUrl": { "type": "string" },
                    "waitMs": { "type": "integer", "default": 4000 },
                    "maxItems": { "type": "integer", "default": 8 },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "evaluate_page",
            "description": "在页面执行 JavaScript 表达式并返回序列化结果（默认 isolated=true 隔离世界执行）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "expression"],
                "properties": {
                    "id": { "type": "string" },
                    "expression": { "type": "string" },
                    "isolated": { "type": "boolean", "default": true },
                    "targetId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "autofill_login",
            "description": "在隔离世界中自动填充该窗口已保存的平台账号、密码和实时 2FA 验证码（全程凭据不出本机）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        // ---------- Human Handoff & Window Memory (4) ----------
        json!({
            "name": "request_human_takeover",
            "description": "遇到验证码、扫码登录、手机 2FA 或支付核验时置顶窗口请求人工接管；内置助手会弹出接管卡片暂停等待交还，外部 MCP 可通过 urlContains/textContains 自动等待人工完成后恢复。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "reason"],
                "properties": {
                    "id": { "type": "string" },
                    "reason": { "type": "string", "description": "简短原因，如：需要扫码登录 / Cloudflare 验证" },
                    "instructions": { "type": "string", "description": "给操作员的清晰指引" },
                    "urlContains": { "type": "string", "description": "可选：外部 MCP 模式下自动检测完成的目标 URL 片段" },
                    "textContains": { "type": "string", "description": "可选：外部 MCP 模式下自动检测完成的目标正文片段" },
                    "timeoutSeconds": { "type": "integer", "default": 120 }
                }
            }
        }),
        json!({
            "name": "read_window_memory",
            "description": "读取指定指纹窗口的独立持久记忆（账号人设 persona、标准操作流程 sopPlaybook、结构化 facts 与近期轨迹）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": { "id": { "type": "string" } }
            }
        }),
        json!({
            "name": "save_window_memory",
            "description": "保存或更新指定窗口的独立长期记忆（人设、SOP 流程、键值对事实，窗口之间完全隔离）。",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "persona": { "type": "string" },
                    "sopPlaybook": { "type": "string" },
                    "key": { "type": "string" },
                    "value": { "type": "string" },
                    "deleteKey": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "list_window_memories",
            "description": "列出本机所有已沉淀记忆或 SOP 的窗口摘要。",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        // ---------- Batch Automation (2) ----------
        json!({
            "name": "run_rpa_steps",
            "description": "在单次调用内执行多步可编程页面脚本（省 Token 与轮次），支持 open_or_reuse / open_url / wait / wait_for / snapshot / click / fill / select / upload / press / scroll / hover / autofill / screenshot，以及条件分支（if_exists / if_text）、循环（repeat）、跨窗口切换（switch_window）与变量提取（set_var / extract + {{var}}）。",
            "inputSchema": {
                "type": "object",
                "required": ["id", "steps"],
                "properties": {
                    "id": { "type": "string" },
                    "draftOnly": { "type": "boolean", "default": false, "description": "开启后物理拦截发布/提交/支付类点击" },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": { "type": "string", "enum": ["open_or_reuse", "open_url", "wait", "wait_for", "snapshot", "click", "fill", "input", "select", "upload", "press", "scroll", "hover", "autofill", "screenshot", "set_var", "extract", "if_exists", "if_text", "repeat", "switch_window"] },
                                "url": { "type": "string" },
                                "selector": { "type": "string" },
                                "text": { "type": "string" },
                                "value": { "type": "string" },
                                "files": { "type": "array", "items": { "type": "string" } },
                                "key": { "type": "string" },
                                "state": { "type": "string" },
                                "ms": { "type": "integer" },
                                "pixels": { "type": "integer" },
                                "submit": { "type": "boolean" },
                                "clear": { "type": "boolean" },
                                "purpose": { "type": "string" },
                                "var": { "type": "string" },
                                "expression": { "type": "string" },
                                "windowId": { "type": "string" },
                                "times": { "type": "integer" },
                                "then": { "type": "array", "items": { "type": "object" } },
                                "else": { "type": "array", "items": { "type": "object" } },
                                "steps": { "type": "array", "items": { "type": "object" } }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "batch_dispatch_windows",
            "description": "同时向多个运行中窗口分发操作任务（如统一打开网址、填充文案、快照对比或点击元素），每个窗口独立返回结果。",
            "inputSchema": {
                "type": "object",
                "required": ["tasks"],
                "properties": {
                    "draftOnly": { "type": "boolean", "default": false },
                    "mode": { "type": "string", "enum": ["auto", "human", "fast"], "default": "auto" },
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id"],
                            "properties": {
                                "id": { "type": "string" },
                                "url": { "type": "string" },
                                "autofill": { "type": "boolean" },
                                "clickSelector": { "type": "string" },
                                "fillSelector": { "type": "string" },
                                "text": { "type": "string" },
                                "key": { "type": "string" },
                                "snapshot": { "type": "boolean" },
                                "submit": { "type": "boolean" },
                                "purpose": { "type": "string" }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "parse_proxy_text",
            "description": "智能解析 Clash/Mihomo YAML、厂商 curl -U/-x 命令、端口段 (host:42001-42020) 或批量代理文本为结构化代理列表",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string", "description": "原始粘贴文本（支持 Clash YAML、curl 命令、端口段、URI 或 host:port:user:pass）" },
                    "defaultScheme": { "type": "string", "enum": ["socks5", "http", "https"], "description": "无协议前缀时的默认协议，默认 socks5" }
                }
            }
        }),
        json!({
            "name": "translate_page",
            "description": "免扩展原生整页双语/替换翻译（自动通过该窗口绑定代理发出翻译请求，不改 navigator.language / Accept-Language，带本地持久缓存）",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "已打开的窗口 ID" },
                    "targetId": { "type": "string", "description": "可选标签页 targetId" },
                    "targetLang": { "type": "string", "description": "目标语言，如 zh-CN / en / ja / ko（留空用全局默认）" },
                    "displayMode": { "type": "string", "enum": ["bilingual", "replace"], "description": "双语对照 bilingual 或 原位替换 replace" },
                    "engine": { "type": "string", "enum": ["auto", "google", "mymemory", "llm"], "description": "翻译引擎，默认 auto" }
                }
            }
        }),
        json!({
            "name": "restore_page_translation",
            "description": "一键还原 translate_page 对页面注入的双语对照译文或替换文本",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "已打开的窗口 ID" },
                    "targetId": { "type": "string", "description": "可选标签页 targetId" }
                }
            }
        }),
        json!({
            "name": "memory_pool_status",
            "description": "查看内存池自动休眠（Memory Governor）配置、运行中窗口闲置时长、已休眠窗口及估算节省内存",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "hibernate_window",
            "description": "手动休眠指定窗口：自动快照当前打开的 HTTP(S) 标签页并刷新保存 Cookie 后关闭浏览器进程以释放内存",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "要休眠的窗口 ID" }
                }
            }
        }),
        json!({
            "name": "wake_window",
            "description": "一键唤醒已休眠窗口并自动恢复休眠前打开的所有 HTTP(S) 标签页",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "要唤醒的窗口 ID" }
                }
            }
        }),
    ]
}

