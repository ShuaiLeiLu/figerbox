//! Main GPUI Root View (`FingerBoxApp`): glossy TopBar with redesigned vector logo,
//! collapsible frosted Sidebar, fluid page switcher, Toast host, and complete
//! BackendClient + in-process EmbeddedHost business logic.

use crate::{
    api::BackendClient,
    assets::LOGO_PNG_PATH,
    models::*,
    shell::{LocalAuthStore, WindowBehavior, APP_VERSION},
    theme::{
        self, ambient_canvas, ghost_btn, ghost_danger_btn, soft_accent_btn, status_pill, v_divider,
    },
    updater::AppUpdater,
};
use fingerbox_host::EmbeddedHost;
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, rgba, size, svg, Animation, AnimationExt,
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, PathPromptOptions,
    Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::InputState;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

#[derive(Clone)]
pub struct ToastItem {
    pub id: u64,
    pub msg: String,
    pub kind: &'static str, // "success" | "error" | "info"
}

/// Lazily allocated inputs for the Create/Edit Profile modal (dropped on close to save memory).
pub struct ProfileModalInputs {
    pub name: Entity<InputState>,
    pub url: Entity<InputState>,
    pub proxy_type: String,
    pub proxy_host: Entity<InputState>,
    pub proxy_port: Entity<InputState>,
    pub proxy_user: Entity<InputState>,
    pub proxy_pass: Entity<InputState>,
    pub os: String,
    pub remark: Entity<InputState>,
}

/// Lazily allocated inputs for the Batch Create modal.
pub struct BatchCreateInputs {
    pub count: Entity<InputState>,
    pub prefix: Entity<InputState>,
    pub url: Entity<InputState>,
}

/// Lazily allocated inputs for the Feedback modal.
pub struct FeedbackInputs {
    pub title: Entity<InputState>,
    pub desc: Entity<InputState>,
}

/// Lazily allocated inputs for the AI Agent model & provider setup panel.
pub struct AgentConfigInputs {
    pub provider_id: String,
    pub protocol: String,
    pub quick_import: Entity<InputState>,
    pub base_url: Entity<InputState>,
    pub model: Entity<InputState>,
    pub api_key: Entity<InputState>,
}

pub struct FingerBoxApp {
    pub api: Arc<BackendClient>,
    pub host: EmbeddedHost,
    pub updater: Arc<AppUpdater>,
    pub data_dir: PathBuf,
    pub auth_store: LocalAuthStore,
    pub window_behavior: WindowBehavior,

    // Auth & Navigation
    pub user: Option<UserAccount>,
    pub active_tab: NavTab,
    pub sidebar_collapsed: bool,

    // Login state
    pub login_register_mode: bool,
    pub login_require_2fa: bool,
    pub login_busy: bool,
    pub login_error: String,
    pub login_user_input: Entity<InputState>,
    pub login_name_input: Entity<InputState>,
    pub login_pass_input: Entity<InputState>,
    pub login_totp_input: Entity<InputState>,

    // Live Data State
    pub overview: DashboardOverview,
    pub kernel: Option<KernelStatus>,
    pub local_api_status_text: String,
    pub update_status: AppUpdateStatus,

    pub browsers: Vec<BrowserProfile>,
    pub browsers_total: usize,
    pub browser_page: usize,
    pub browser_page_size: usize,
    pub browser_filter_group: String,
    pub selected_browser_ids: HashSet<String>,
    pub opening_browser_ids: HashSet<String>,
    pub opened_windows: Vec<OpenedWindowInfo>,
    pub browser_search_input: Entity<InputState>,

    pub groups: Vec<Group>,
    pub group_name_input: Entity<InputState>,
    pub group_remark_input: Entity<InputState>,

    pub proxies: Vec<ProxyItem>,
    pub proxy_protocol: String,
    pub proxy_line_input: Entity<InputState>,

    pub sync_status: SyncStatus,
    pub sync_master_id: String,
    pub sync_url_input: Entity<InputState>,
    pub sync_text_input: Entity<InputState>,

    pub rpa_tasks: Vec<RpaTask>,
    pub rpa_logs: Vec<RpaLogItem>,
    pub rpa_name_input: Entity<InputState>,
    pub rpa_url_input: Entity<InputState>,
    pub rpa_cron_input: Entity<InputState>,

    pub extensions: Vec<ExtensionItem>,
    pub ext_store_url_input: Entity<InputState>,

    pub bookmarks: Vec<BookmarkItem>,
    pub bookmark_title_input: Entity<InputState>,
    pub bookmark_url_input: Entity<InputState>,

    pub team_users: Vec<UserAccount>,
    pub roles: Vec<Role>,
    pub emp_user_input: Entity<InputState>,
    pub emp_name_input: Entity<InputState>,
    pub emp_pass_input: Entity<InputState>,

    pub recycled: Vec<RecycledProfile>,

    pub logs: Vec<OperationLogItem>,
    pub log_kind: String,
    pub log_search_input: Entity<InputState>,

    pub ext_settings: ExtendedSettings,
    pub memory_pool: MemoryPoolStatus,

    // Lazily allocated Modals & AI Agent Drawer (0 bytes when closed)
    pub editing_profile_id: Option<String>,
    pub profile_modal: Option<ProfileModalInputs>,
    pub batch_create_modal: Option<BatchCreateInputs>,

    pub kernel_modal_open: bool,
    pub update_modal_open: bool,
    pub feedback_modal: Option<FeedbackInputs>,

    pub ai_drawer_open: bool,
    pub ai_panel_wide: bool,
    pub ai_panel_expanded_px: f32,
    pub agent_config: AgentPublicConfig,
    pub agent_config_open: bool,
    pub agent_config_inputs: Option<AgentConfigInputs>,
    pub agent_fetched_models: Vec<String>,
    pub agent_fetching_models: bool,
    pub agent_selected_window_ids: Vec<String>,
    pub agent_running: bool,
    pub agent_active_run_id: Option<String>,
    pub agent_pending_gate: Option<AgentPendingGate>,
    pub agent_thread_id: Option<String>,
    pub agent_messages: Vec<AgentDisplayMessage>,
    pub agent_prompt_input: Option<Entity<InputState>>,

    // Toast stack
    pub toasts: Vec<ToastItem>,
    toast_seq: u64,
}

impl FingerBoxApp {
    pub fn new(
        api: Arc<BackendClient>,
        host: EmbeddedHost,
        updater: Arc<AppUpdater>,
        data_dir: PathBuf,
        auth_store: LocalAuthStore,
        window_behavior: WindowBehavior,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let update_status = updater.status(0);
        // Probe local installed Chromium kernels immediately (<1ms disk check, zero network)
        // so the topbar shows "内核就绪" on frame 1 instead of flashing "配置内核".
        let initial_kernel = host
            .invoke("kernelStatus", json!({}), "", "")
            .ok()
            .and_then(|v| serde_json::from_value::<KernelStatus>(v).ok());
        let initial_agent_cfg = host
            .invoke("agentGetConfig", json!({}), "", "")
            .ok()
            .and_then(|v| serde_json::from_value::<AgentPublicConfig>(v["config"].clone()).ok())
            .unwrap_or_default();

        let app = Self {
            api,
            host,
            updater,
            data_dir,
            auth_store,
            window_behavior,
            user: None,
            active_tab: NavTab::Browsers,
            sidebar_collapsed: false,
            login_register_mode: false,
            login_require_2fa: false,
            login_busy: false,
            login_error: String::new(),
            login_user_input: cx.new(|cx| InputState::new(window, cx).placeholder("请输入用户名")),
            login_name_input: cx.new(|cx| InputState::new(window, cx).placeholder("团队/个人昵称")),
            login_pass_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("请输入密码")
                    .masked(true)
            }),
            login_totp_input: cx.new(|cx| InputState::new(window, cx).placeholder("6 位动态验证码")),

            overview: DashboardOverview::default(),
            kernel: initial_kernel,
            local_api_status_text: "127.0.0.1:54345".into(),
            update_status,

            browsers: Vec::new(),
            browsers_total: 0,
            browser_page: 0,
            browser_page_size: 20,
            browser_filter_group: String::new(),
            selected_browser_ids: HashSet::new(),
            opening_browser_ids: HashSet::new(),
            opened_windows: Vec::new(),
            browser_search_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("搜索窗口名称、序号、备注或 IP...")
            }),

            groups: Vec::new(),
            group_name_input: cx.new(|cx| InputState::new(window, cx).placeholder("新分组名称")),
            group_remark_input: cx.new(|cx| InputState::new(window, cx).placeholder("分组备注（可选）")),

            proxies: Vec::new(),
            proxy_protocol: "socks5".into(),
            proxy_line_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("host:port:user:pass 或 socks5://user:pass@host:port")
            }),

            sync_status: SyncStatus::default(),
            sync_master_id: String::new(),
            sync_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com")),
            sync_text_input: cx.new(|cx| InputState::new(window, cx).placeholder("输入要同步广播到所有窗口的文本")),

            rpa_tasks: Vec::new(),
            rpa_logs: Vec::new(),
            rpa_name_input: cx.new(|cx| InputState::new(window, cx).placeholder("任务名称")),
            rpa_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("目标网址（如 https://www.google.com）")),
            rpa_cron_input: cx.new(|cx| InputState::new(window, cx).placeholder("Cron（可选，如 0 9 * * *）")),

            extensions: Vec::new(),
            ext_store_url_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("粘贴 Chrome 应用商店链接或扩展 ID")
            }),

            bookmarks: Vec::new(),
            bookmark_title_input: cx.new(|cx| InputState::new(window, cx).placeholder("书签标题")),
            bookmark_url_input: cx.new(|cx| InputState::new(window, cx).placeholder("https://...")),

            team_users: Vec::new(),
            roles: Vec::new(),
            emp_user_input: cx.new(|cx| InputState::new(window, cx).placeholder("登录账号")),
            emp_name_input: cx.new(|cx| InputState::new(window, cx).placeholder("成员姓名")),
            emp_pass_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("初始密码")
                    .masked(true)
            }),

            recycled: Vec::new(),
            logs: Vec::new(),
            log_kind: "action".into(),
            log_search_input: cx.new(|cx| InputState::new(window, cx).placeholder("按关键词筛选日志...")),
            ext_settings: ExtendedSettings::default(),
            memory_pool: MemoryPoolStatus::default(),

            editing_profile_id: None,
            profile_modal: None,
            batch_create_modal: None,

            kernel_modal_open: false,
            update_modal_open: false,
            feedback_modal: None,

            ai_drawer_open: false,
            ai_panel_wide: false,
            ai_panel_expanded_px: 0.0,
            agent_config: initial_agent_cfg,
            agent_config_open: false,
            agent_config_inputs: None,
            agent_fetched_models: Vec::new(),
            agent_fetching_models: false,
            agent_selected_window_ids: Vec::new(),
            agent_running: false,
            agent_active_run_id: None,
            agent_pending_gate: None,
            agent_thread_id: None,
            agent_messages: Vec::new(),
            agent_prompt_input: None,

            toasts: Vec::new(),
            toast_seq: 0,
        };

        // Attempt auto-login if a saved session token exists
        if !app.api.token().is_empty() {
            let api = Arc::clone(&app.api);
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { api.me() })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Ok(u) = res {
                        this.user = Some(u);
                        this.refresh_all_bg(cx);
                    } else {
                        this.api.set_token("");
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        // Background watcher: polls local EmbeddedHost opened-window state every 1.2s so
        // manually closing a browser window immediately flips Dashboard & Browsers status
        // back to "已关闭 / 打开" without waiting for a manual refresh.
        app.start_window_status_watcher(cx);

        app
    }

    fn start_window_status_watcher(&self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let mut tick: u64 = 0;
            let mut pending_remote_sync = false;
            loop {
                cx.background_executor().timer(Duration::from_millis(1200)).await;
                tick = tick.wrapping_add(1);
                let token = api.token();
                if token.is_empty() {
                    pending_remote_sync = false;
                    continue;
                }
                let host_c = host.clone();
                let token_c = token.clone();
                let opened_res = cx
                    .background_executor()
                    .spawn(async move {
                        host_c.invoke("nativeListOpened", json!({}), &token_c, "").ok()
                    })
                    .await;
                let Some(opened_val) = opened_res else {
                    continue;
                };
                let Ok(new_list) =
                    serde_json::from_value::<Vec<OpenedWindowInfo>>(opened_val["windows"].clone())
                else {
                    continue;
                };
                let mut should_sync_remote = false;
                let updated = this.update(cx, |this, cx| {
                    if this.user.is_none() {
                        return;
                    }
                    let prev_ids: HashSet<String> =
                        this.opened_windows.iter().map(|w| w.id.clone()).collect();
                    let new_ids: HashSet<String> =
                        new_list.iter().map(|w| w.id.clone()).collect();

                    let closed_ids: Vec<String> =
                        prev_ids.difference(&new_ids).cloned().collect();
                    let opened_ids: Vec<String> =
                        new_ids.difference(&prev_ids).cloned().collect();

                    let mut changed = !closed_ids.is_empty() || !opened_ids.is_empty();

                    // Immediately update local row statuses for any window that just opened/closed
                    if !closed_ids.is_empty() {
                        for b in &mut this.browsers {
                            if closed_ids.iter().any(|id| id == &b.id) && b.status != 0 {
                                b.status = 0;
                            }
                        }
                        pending_remote_sync = true;
                    }
                    if !opened_ids.is_empty() {
                        for b in &mut this.browsers {
                            if opened_ids.iter().any(|id| id == &b.id) && b.status != 1 {
                                b.status = 1;
                            }
                        }
                        pending_remote_sync = true;
                    }

                    if changed || this.opened_windows.len() != new_list.len() {
                        this.opened_windows = new_list;
                        changed = true;
                    }

                    // Reconcile with backend after local change or if any row still shows
                    // stale status == 1 while not running locally.
                    let has_stale_remote = this
                        .browsers
                        .iter()
                        .any(|b| b.status == 1 && !new_ids.contains(b.id.as_str()));
                    if pending_remote_sync && closed_ids.is_empty() && opened_ids.is_empty() {
                        pending_remote_sync = false;
                        should_sync_remote = true;
                    } else if has_stale_remote && tick % 3 == 0 {
                        should_sync_remote = true;
                    }

                    if changed {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
                if should_sync_remote {
                    let _ = this.update(cx, |this, cx| {
                        this.refresh_browsers_and_overview_bg(cx);
                    });
                }
            }
        })
        .detach();
    }

    fn refresh_browsers_and_overview_bg(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        let host = self.host.clone();
        let token = api.token();
        if token.is_empty() || self.user.is_none() {
            return;
        }
        let kw = self.browser_search_input.read(cx).value().trim().to_owned();
        let group = self.browser_filter_group.clone();
        let page = self.browser_page;
        let page_size = self.browser_page_size;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|s| {
                        let t_ov = s.spawn(|| api.dashboard_overview().ok());
                        let t_br =
                            s.spawn(|| api.list_browsers(page, page_size, &group, &kw, None).ok());
                        let t_mem =
                            s.spawn(|| host.invoke("memoryPoolStatus", json!({}), &token, "").ok());
                        (
                            t_ov.join().ok().flatten(),
                            t_br.join().ok().flatten(),
                            t_mem.join().ok().flatten(),
                        )
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (ov, br, mem) = res;
                if let Some(o) = ov {
                    this.overview = o;
                }
                if let Some(p) = br {
                    this.browsers = p.list;
                    this.browsers_total = p.total_num;
                }
                if let Some(mv) = mem {
                    if let Ok(mp) = serde_json::from_value::<MemoryPoolStatus>(mv) {
                        this.memory_pool = mp;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Toast notifications ─────────────────────────────────────────────────

    pub fn notify(&mut self, msg: impl Into<String>, kind: &'static str, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toasts.push(ToastItem {
            id,
            msg: msg.into(),
            kind,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(3600)).await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    // ── Auth actions ────────────────────────────────────────────────────────

    pub fn submit_login_or_register(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let username = self.login_user_input.read(cx).value().trim().to_owned();
        let password = self.login_pass_input.read(cx).value().to_string();
        let name = self.login_name_input.read(cx).value().trim().to_owned();
        let totp = self.login_totp_input.read(cx).value().trim().to_owned();
        if username.is_empty() || password.is_empty() {
            self.login_error = "请输入用户名和密码".into();
            cx.notify();
            return;
        }
        self.auth_store.server_url = self.api.base_url();
        self.login_busy = true;
        self.login_error.clear();
        cx.notify();

        let is_reg = self.login_register_mode;
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if is_reg {
                        api.register(&username, &password, &name)
                    } else {
                        api.login(&username, &password, Some(&totp))
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.login_busy = false;
                match res {
                    Ok(val) => {
                        if val["require2fa"].as_bool() == Some(true) {
                            this.login_require_2fa = true;
                            this.login_error = "请输入双因素认证 (2FA) 动态验证码".into();
                            cx.notify();
                            return;
                        }
                        let token = val["token"].as_str().unwrap_or("").to_owned();
                        let user: Option<UserAccount> =
                            serde_json::from_value(val["user"].clone()).ok();
                        if let (false, Some(u)) = (token.is_empty(), user) {
                            this.complete_login(token, u, cx);
                        } else {
                            this.login_error = "登录响应缺少用户信息".into();
                        }
                    }
                    Err(e) => {
                        this.login_error = e;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn login_with_saved_account(
        &mut self,
        acc: SavedAccount,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !acc.server_url.is_empty() {
            self.api.set_base_url(&acc.server_url);
        }
        self.api.set_token(&acc.token);
        self.login_busy = true;
        self.login_error.clear();
        cx.notify();

        let api = Arc::clone(&self.api);
        let token = acc.token;
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.me() }).await;
            let _ = this.update(cx, |this, cx| {
                this.login_busy = false;
                match res {
                    Ok(u) => this.complete_login(token, u, cx),
                    Err(e) => {
                        this.api.set_token("");
                        this.login_error = format!("已保存会话已失效：{e}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn complete_login(&mut self, token: String, user: UserAccount, cx: &mut Context<Self>) {
        self.api.set_token(&token);
        self.auth_store.active_token = token.clone();
        self.auth_store.server_url = self.api.base_url();
        self.auth_store
            .saved_accounts
            .retain(|a| a.username != user.username);
        self.auth_store.saved_accounts.insert(
            0,
            SavedAccount {
                username: user.username.clone(),
                name: user.name.clone(),
                role_name: user.role_badge().into(),
                token,
                server_url: self.api.base_url(),
            },
        );
        self.auth_store.saved_accounts.truncate(8);
        let _ = self.auth_store.save(&self.data_dir);
        self.user = Some(user);
        self.login_require_2fa = false;
        self.notify("登录成功，已连接纯 Rust 本机引擎", "success", cx);
        self.refresh_all_bg(cx);
    }

    pub fn logout(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.background_executor()
            .spawn(async move {
                let _ = api.logout();
            })
            .detach();
        self.api.set_token("");
        self.auth_store.active_token.clear();
        let _ = self.auth_store.save(&self.data_dir);
        self.user = None;
        self.notify("已安全退出登录", "info", cx);
        cx.notify();
    }

    // ── Navigation & Data Loading ───────────────────────────────────────────

    pub fn select_tab(&mut self, tab: NavTab, window: &mut Window, cx: &mut Context<Self>) {
        self.active_tab = tab;
        match tab {
            NavTab::Dashboard => self.refresh_all_bg(cx),
            NavTab::Browsers => {
                self.refresh_opened_windows(cx);
                self.load_browsers(window, cx);
            }
            NavTab::Synchronizer => self.refresh_opened_windows(cx),
            NavTab::Rpa => self.load_rpa_tasks(cx),
            NavTab::Groups => self.load_groups(cx),
            NavTab::Proxies => self.load_proxies(cx),
            NavTab::Extensions => self.load_extensions(cx),
            NavTab::Bookmarks => self.load_bookmarks(cx),
            NavTab::Employees => self.load_team(cx),
            NavTab::Recycle => self.load_recycle(cx),
            NavTab::Logs => self.load_logs(cx),
            NavTab::Settings => self.load_settings(cx),
        }
        cx.notify();
    }

    pub fn refresh_all_data(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_all_bg(cx);
        self.notify("正在刷新工作台数据...", "info", cx);
    }

    pub fn refresh_all_bg(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        let host = self.host.clone();
        let token = api.token();
        let group = self.browser_filter_group.clone();
        let page = self.browser_page;
        let page_size = self.browser_page_size;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    // Run remote API & local host queries concurrently instead of 9 serial round-trips.
                    std::thread::scope(|s| {
                        let t_ov = s.spawn(|| api.dashboard_overview().ok());
                        let t_grp = s.spawn(|| api.list_groups().ok().map(|p| p.list).unwrap_or_default());
                        let t_br = s.spawn(|| api.list_browsers(page, page_size, &group, "", None).ok());
                        let t_px = s.spawn(|| api.list_proxies("").ok().map(|p| p.list).unwrap_or_default());
                        let t_kern = s.spawn(|| host.invoke("kernelStatus", json!({}), &token, "").ok());
                        let local_api_val = host.invoke("getLocalApiStatus", json!({}), &token, "").ok();
                        let opened_val = host.invoke("nativeListOpened", json!({}), &token, "").ok();
                        let sync_val = host.invoke("syncStatus", json!({}), &token, "").ok();
                        let mem_val = host.invoke("memoryPoolStatus", json!({}), &token, "").ok();
                        (
                            t_ov.join().ok().flatten(),
                            t_grp.join().ok().unwrap_or_default(),
                            t_br.join().ok().flatten(),
                            t_px.join().ok().unwrap_or_default(),
                            t_kern.join().ok().flatten(),
                            local_api_val,
                            opened_val,
                            sync_val,
                            mem_val,
                        )
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (ov, groups, browsers, proxies, kernel_val, local_api_val, opened_val, sync_val, mem_val) = res;
                if let Some(o) = ov {
                    this.overview = o;
                }
                this.groups = groups;
                if let Some(bp) = browsers {
                    this.browsers = bp.list;
                    this.browsers_total = bp.total_num;
                }
                this.proxies = proxies;
                if let Some(kv) = kernel_val {
                    this.kernel = serde_json::from_value(kv).ok();
                }
                if let Some(la) = local_api_val {
                    if let Some(port) = la["port"].as_u64() {
                        let ok = la["listening"].as_bool().unwrap_or(false);
                        this.local_api_status_text = if ok {
                            format!("127.0.0.1:{port} (在线)")
                        } else {
                            format!("端口 {port} (未监听)")
                        };
                    }
                }
                if let Some(ov_w) = opened_val {
                    if let Ok(list) = serde_json::from_value::<Vec<OpenedWindowInfo>>(ov_w["windows"].clone()) {
                        this.opened_windows = list;
                    }
                }
                if let Some(sv) = sync_val {
                    if let Ok(st) = serde_json::from_value::<SyncStatus>(sv) {
                        this.sync_status = st;
                    }
                }
                if let Some(mv) = mem_val {
                    if let Ok(mp) = serde_json::from_value::<MemoryPoolStatus>(mv) {
                        this.memory_pool = mp;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_browsers(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let kw = self.browser_search_input.read(cx).value().trim().to_owned();
        let group = self.browser_filter_group.clone();
        let page = self.browser_page;
        let page_size = self.browser_page_size;
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.list_browsers(page, page_size, &group, &kw, None) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(p) => {
                        this.browsers = p.list;
                        this.browsers_total = p.total_num;
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_browser_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        let total_pages = self.browsers_total.div_ceil(self.browser_page_size).max(1);
        let clamped = page.min(total_pages.saturating_sub(1));
        if clamped != self.browser_page {
            self.browser_page = clamped;
            self.selected_browser_ids.clear();
            self.load_browsers(window, cx);
        }
    }

    pub fn set_browser_page_size(
        &mut self,
        page_size: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let size = page_size.clamp(10, 100);
        if size != self.browser_page_size {
            self.browser_page_size = size;
            self.browser_page = 0;
            self.selected_browser_ids.clear();
            self.load_browsers(window, cx);
        }
    }

    pub fn refresh_opened_windows(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let w = host.invoke("nativeListOpened", json!({}), &token, "");
                    let s = host.invoke("syncStatus", json!({}), &token, "");
                    (w, s)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(v) = res.0 {
                    if let Ok(list) = serde_json::from_value::<Vec<OpenedWindowInfo>>(v["windows"].clone()) {
                        this.opened_windows = list;
                    }
                }
                if let Ok(v) = res.1 {
                    if let Ok(st) = serde_json::from_value::<SyncStatus>(v) {
                        this.sync_status = st;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Browser lifecycle via EmbeddedHost ──────────────────────────────────

    pub fn open_browser(&mut self, id: String, _window: &mut Window, cx: &mut Context<Self>) {
        self.opening_browser_ids.insert(id.clone());
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res: Result<Value, String> = cx
                .background_executor()
                .spawn(async move {
                    let queued = host
                        .invoke(
                            "nativeQueueOpen",
                            json!({ "ids": [&id_c], "args": [], "chosenCacheDir": &cache }),
                            &token,
                            &cache,
                        )
                        .map_err(|e| e.to_string())?;
                    let ticket = queued["ticket"].as_str().unwrap_or("").to_owned();
                    loop {
                        let prog = host
                            .invoke("nativeOpeningProgress", json!({ "ticket": &ticket }), &token, &cache)
                            .map_err(|e| e.to_string())?;
                        if prog["done"].as_bool() == Some(true) {
                            if let Some(err) = prog["errors"].as_array().and_then(|a| a.first()) {
                                return Err(err["message"].as_str().unwrap_or("启动窗口失败").to_owned());
                            }
                            return Ok(prog);
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.opening_browser_ids.remove(&id);
                match res {
                    Ok(prog) => {
                        if let Some(arr) = prog["opened"].as_array() {
                            for item in arr {
                                if let Ok(info) = serde_json::from_value::<OpenedWindowInfo>(item.clone()) {
                                    if !info.id.is_empty()
                                        && !this.opened_windows.iter().any(|w| w.id == info.id)
                                    {
                                        this.opened_windows.push(info);
                                    }
                                }
                            }
                        }
                        this.notify("浏览器窗口已启动", "success", cx);
                        this.refresh_all_bg(cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn batch_open_browsers(&mut self, ids: Vec<String>, _window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.opening_browser_ids.insert(id.clone());
        }
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        let ids_c = ids.clone();
        cx.spawn(async move |this, cx| {
            let res: Result<usize, String> = cx
                .background_executor()
                .spawn(async move {
                    let queued = host
                        .invoke(
                            "nativeQueueOpen",
                            json!({ "ids": &ids_c, "args": [], "chosenCacheDir": &cache }),
                            &token,
                            &cache,
                        )
                        .map_err(|e| e.to_string())?;
                    let ticket = queued["ticket"].as_str().unwrap_or("").to_owned();
                    loop {
                        let prog = host
                            .invoke("nativeOpeningProgress", json!({ "ticket": &ticket }), &token, &cache)
                            .map_err(|e| e.to_string())?;
                        if prog["done"].as_bool() == Some(true) {
                            let n = prog["opened"].as_array().map(|a| a.len()).unwrap_or(0);
                            return Ok(n);
                        }
                        std::thread::sleep(Duration::from_millis(300));
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                for id in &ids {
                    this.opening_browser_ids.remove(id);
                }
                match res {
                    Ok(n) => {
                        this.notify(format!("批量打开完成：已启动 {n} 个窗口"), "success", cx);
                        this.refresh_all_bg(cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_browser(&mut self, id: String, _window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        let id_c = id.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("nativeCloseWindow", json!({ "id": id_c, "chosenCacheDir": &cache }), &token, &cache)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(_) => {
                        this.opened_windows.retain(|w| w.id != id);
                        for b in &mut this.browsers {
                            if b.id == id {
                                b.status = 0;
                            }
                        }
                        this.notify("窗口已关闭", "info", cx);
                        this.refresh_all_bg(cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_all_browsers(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("nativeCloseAllWindows", json!({ "chosenCacheDir": &cache }), &token, &cache)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(_) => {
                        let closed_ids: HashSet<String> =
                            this.opened_windows.iter().map(|w| w.id.clone()).collect();
                        this.opened_windows.clear();
                        for b in &mut this.browsers {
                            if closed_ids.contains(&b.id) {
                                b.status = 0;
                            }
                        }
                        this.notify("已关闭所有运行中的浏览器窗口", "info", cx);
                        this.refresh_all_bg(cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn bring_browser_to_front(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("nativeBringToFront", json!({ "id": id }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = res {
                    this.notify(e, "error", cx);
                }
            });
        })
        .detach();
    }

    pub fn arrange_windows_flexable(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("arrangeFlexable", json!({ "seqlist": [], "orderBy": "asc" }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => this.notify(
                    format!("已自动平铺排列 {} 个窗口", v["arranged"].as_u64().unwrap_or(0)),
                    "success",
                    cx,
                ),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn clear_browser_caches(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "clearCache",
                        json!({ "ids": ids, "exceptExtensions": false, "chosenCacheDir": &cache }),
                        &token,
                        &cache,
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.notify("已清理所选窗口本地缓存", "success", cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn clone_single_browser(&mut self, id: String, _window: &mut Window, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.clone_browser(&id, 1, true) })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已克隆窗口并生成全新随机指纹", "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn recycle_browsers(&mut self, ids: Vec<String>, _window: &mut Window, cx: &mut Context<Self>) {
        // Optimistic UI removal for instant tactile response
        let remove_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.browsers.retain(|b| !remove_set.contains(b.id.as_str()));
        self.selected_browser_ids.retain(|id| !remove_set.contains(id.as_str()));
        cx.notify();

        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.recycle_browsers(&ids) })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已移入窗口回收站", "info", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => {
                    this.notify(e, "error", cx);
                    this.refresh_all_bg(cx);
                }
            });
        })
        .detach();
    }

    // ── Two-Tier Memory Pool (Tier-1 CDP Light Freeze + Tier-2 Hibernation) ─

    pub fn refresh_memory_pool(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { host.invoke("memoryPoolStatus", json!({}), &token, "") })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(v) = res {
                    if let Ok(mp) = serde_json::from_value::<MemoryPoolStatus>(v) {
                        this.memory_pool = mp;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_memory_governor(&mut self, cx: &mut Context<Self>) {
        let next = !self.memory_pool.config.enabled;
        self.memory_pool.config.enabled = next;
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("memoryPoolSaveConfig", json!({ "enabled": next }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    if let Ok(mp) = serde_json::from_value::<MemoryPoolStatus>(v) {
                        this.memory_pool = mp;
                    }
                    this.notify(
                        if next { "已开启智能内存池自动休眠" } else { "已关闭自动休眠" },
                        "success",
                        cx,
                    );
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn set_memory_pool_preset(&mut self, max_concurrent: u32, idle_min: u32, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "memoryPoolSaveConfig",
                        json!({
                            "enabled": true,
                            "maxConcurrent": max_concurrent,
                            "idleHibernateMinutes": idle_min,
                        }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    if let Ok(mp) = serde_json::from_value::<MemoryPoolStatus>(v) {
                        this.memory_pool = mp;
                    }
                    this.notify(
                        format!("已应用省内存策略：上限 {max_concurrent} 窗口 · 闲置 {idle_min} 分钟自动休眠"),
                        "success",
                        cx,
                    );
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn freeze_browser(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("memoryPoolFreeze", json!({ "windowId": id }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    let n = v["frozenTabs"].as_u64().unwrap_or(0);
                    this.notify(format!("一级轻冻结完成（已压缩 {n} 个标签页内存，切回秒恢复）"), "success", cx);
                    this.refresh_memory_pool(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn hibernate_browser(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "memoryPoolHibernate",
                        json!({ "windowId": id, "reason": "manual" }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("窗口已深休眠（标签页与 Cookie 已保存，释放 ~280MB 内存）", "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn wake_browser(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "memoryPoolWake",
                        json!({ "windowId": id, "chosenCacheDir": &cache }),
                        &token,
                        &cache,
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    let tabs = v["restoredTabs"].as_u64().unwrap_or(0);
                    this.notify(format!("窗口已唤醒并恢复 {tabs} 个标签页"), "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn toggle_pin_browser(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("memoryPoolTogglePin", json!({ "windowId": id }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    let pinned = v["pinned"].as_bool().unwrap_or(false);
                    if let Ok(ids) = serde_json::from_value::<Vec<String>>(v["pinnedWindowIds"].clone()) {
                        this.memory_pool.config.pinned_window_ids = ids;
                    }
                    this.notify(
                        if pinned { "已钉选窗口（防自动休眠）" } else { "已取消钉选" },
                        "info",
                        cx,
                    );
                    this.refresh_memory_pool(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    // ── Lazily Allocated Modals & Drawer ────────────────────────────────────

    pub fn open_new_profile_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_profile_id = None;
        self.profile_modal = Some(ProfileModalInputs {
            name: cx.new(|cx| InputState::new(window, cx).placeholder("如：美区店铺-01")),
            url: cx.new(|cx| InputState::new(window, cx).placeholder("https://")),
            proxy_type: "noproxy".into(),
            proxy_host: cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1")),
            proxy_port: cx.new(|cx| InputState::new(window, cx).placeholder("7890")),
            proxy_user: cx.new(|cx| InputState::new(window, cx).placeholder("代理账号")),
            proxy_pass: cx.new(|cx| InputState::new(window, cx).placeholder("代理密码").masked(true)),
            os: "Windows".into(),
            remark: cx.new(|cx| InputState::new(window, cx).placeholder("窗口备注")),
        });
        cx.notify();
    }

    pub fn open_edit_profile_modal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.browsers.iter().find(|b| b.id == id).cloned() else {
            return;
        };
        let ptype = match p.proxy_type.trim().to_ascii_lowercase().as_str() {
            "socks5" => "socks5".into(),
            "http" => "http".into(),
            "https" => "https".into(),
            "ssh" => "ssh".into(),
            _ => "noproxy".into(),
        };
        let pport = if p.port == 0 { String::new() } else { p.port.to_string() };
        let pos = match p.browser_finger_print.os_name.trim() {
            "macOS" | "Mac" | "Darwin" => "macOS".into(),
            "Linux" => "Linux".into(),
            _ => "Windows".into(),
        };
        self.editing_profile_id = Some(p.id);
        self.profile_modal = Some(ProfileModalInputs {
            name: cx.new(|cx| InputState::new(window, cx).default_value(p.name)),
            url: cx.new(|cx| InputState::new(window, cx).default_value(p.url)),
            proxy_type: ptype,
            proxy_host: cx.new(|cx| InputState::new(window, cx).default_value(p.host)),
            proxy_port: cx.new(|cx| InputState::new(window, cx).default_value(pport)),
            proxy_user: cx.new(|cx| InputState::new(window, cx).default_value(p.proxy_user_name)),
            proxy_pass: cx.new(|cx| InputState::new(window, cx).default_value(p.proxy_password).masked(true)),
            os: pos,
            remark: cx.new(|cx| InputState::new(window, cx).default_value(p.remark)),
        });
        cx.notify();
    }

    pub fn open_batch_create_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.batch_create_modal = Some(BatchCreateInputs {
            count: cx.new(|cx| InputState::new(window, cx).default_value("5")),
            prefix: cx.new(|cx| InputState::new(window, cx).default_value("窗口")),
            url: cx.new(|cx| InputState::new(window, cx).placeholder("https://")),
        });
        cx.notify();
    }

    pub fn open_feedback_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.feedback_modal = Some(FeedbackInputs {
            title: cx.new(|cx| InputState::new(window, cx).placeholder("简要概括问题或建议")),
            desc: cx.new(|cx| InputState::new(window, cx).placeholder("详细复现步骤或功能诉求")),
        });
        cx.notify();
    }

    pub fn ai_panel_width(&self) -> f32 {
        if self.ai_panel_wide { 540.0 } else { 420.0 }
    }

    pub fn toggle_ai_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_drawer_open = !self.ai_drawer_open;
        if self.ai_drawer_open {
            self.load_agent_config(cx);
            if self.agent_prompt_input.is_none() {
                self.agent_prompt_input = Some(cx.new(|cx| {
                    InputState::new(window, cx).placeholder("例如：打开 #66 窗口并检查当前出口 IP")
                }));
            }
            if !window.is_maximized() && !window.is_fullscreen() {
                let cur = window.viewport_size();
                let cur_w = f32::from(cur.width);
                let panel_w = self.ai_panel_width();
                let max_w = window
                    .display(cx)
                    .map(|d| (f32::from(d.bounds().size.width) - 48.0).max(cur_w))
                    .unwrap_or(cur_w + panel_w);
                let target_w = (cur_w + panel_w).min(max_w);
                let delta = (target_w - cur_w).max(0.0);
                self.ai_panel_expanded_px = delta;
                if delta > 1.0 {
                    window.resize(size(px(target_w), cur.height));
                }
            } else {
                self.ai_panel_expanded_px = 0.0;
            }
        } else {
            if !self.agent_running {
                self.agent_prompt_input = None;
            }
            let shrink = self.ai_panel_expanded_px;
            self.ai_panel_expanded_px = 0.0;
            if shrink > 1.0 && !window.is_maximized() && !window.is_fullscreen() {
                let cur = window.viewport_size();
                let target_w = (f32::from(cur.width) - shrink).max(960.0);
                window.resize(size(px(target_w), cur.height));
            }
        }
        cx.notify();
    }

    pub fn toggle_ai_panel_width(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old_w = self.ai_panel_width();
        self.ai_panel_wide = !self.ai_panel_wide;
        let new_w = self.ai_panel_width();
        if self.ai_drawer_open && !window.is_maximized() && !window.is_fullscreen() {
            let cur = window.viewport_size();
            let cur_w = f32::from(cur.width);
            let max_w = window
                .display(cx)
                .map(|d| (f32::from(d.bounds().size.width) - 48.0).max(cur_w))
                .unwrap_or(cur_w + (new_w - old_w).max(0.0));
            let target_w = (cur_w + (new_w - old_w)).clamp(960.0, max_w);
            let actual_delta = target_w - cur_w;
            self.ai_panel_expanded_px = (self.ai_panel_expanded_px + actual_delta).max(0.0);
            if actual_delta.abs() > 1.0 {
                window.resize(size(px(target_w), cur.height));
            }
        }
        cx.notify();
    }

    pub fn clear_ai_conversation(&mut self, cx: &mut Context<Self>) {
        if self.agent_running {
            return;
        }
        self.agent_messages.clear();
        self.agent_thread_id = None;
        cx.notify();
    }

    pub fn submit_profile_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(inputs) = &self.profile_modal else {
            return;
        };
        let is_direct = inputs.proxy_type == "noproxy";
        let host = if is_direct {
            String::new()
        } else {
            inputs.proxy_host.read(cx).value().trim().to_owned()
        };
        let port = if is_direct {
            0
        } else {
            inputs
                .proxy_port
                .read(cx)
                .value()
                .trim()
                .parse::<u16>()
                .unwrap_or(0)
        };
        let proxy_user = if is_direct {
            String::new()
        } else {
            inputs.proxy_user.read(cx).value().trim().to_owned()
        };
        let proxy_pass = if is_direct {
            String::new()
        } else {
            inputs.proxy_pass.read(cx).value().to_string()
        };
        let mut payload = json!({
            "name": inputs.name.read(cx).value().trim(),
            "url": inputs.url.read(cx).value().trim(),
            "proxyMethod": 2,
            "proxyType": inputs.proxy_type,
            "host": host,
            "port": port,
            "proxyUserName": proxy_user,
            "proxyPassword": proxy_pass,
            "remark": inputs.remark.read(cx).value().trim(),
            "cookie": "",
        });
        let os_name = inputs.os.clone();
        if let Some(id) = &self.editing_profile_id {
            payload["id"] = json!(id);
        }
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if payload.get("id").is_none() {
                        if let Ok(fp) = api.random_fingerprint(if os_name.is_empty() { "Windows" } else { &os_name }) {
                            payload["browserFingerPrint"] = serde_json::to_value(fp).unwrap_or_default();
                        }
                    }
                    api.save_browser(&payload)
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.profile_modal = None;
                    this.notify("窗口配置已保存", "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn submit_batch_create(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(inputs) = &self.batch_create_modal else {
            return;
        };
        let count: usize = inputs.count.read(cx).value().trim().parse().unwrap_or(5).clamp(1, 100);
        let prefix = inputs.prefix.read(cx).value().trim().to_owned();
        let url = inputs.url.read(cx).value().trim().to_owned();
        let group_id = self.browser_filter_group.clone();
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    api.batch_create_browsers(&json!({
                        "count": count,
                        "namePrefix": prefix,
                        "groupId": group_id,
                        "url": url,
                        "osName": "Windows",
                    }))
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.batch_create_modal = None;
                    this.notify(format!("已成功批量创建 {count} 个指纹窗口"), "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    // ── CDP Synchronizer actions ────────────────────────────────────────────

    pub fn start_cdp_sync(&mut self, cx: &mut Context<Self>) {
        if self.opened_windows.len() < 2 {
            self.notify("需要至少 2 个已打开的窗口才能启动同步器", "error", cx);
            return;
        }
        let master = if !self.sync_master_id.is_empty()
            && self.opened_windows.iter().any(|w| w.id == self.sync_master_id)
        {
            self.sync_master_id.clone()
        } else {
            self.opened_windows[0].id.clone()
        };
        let followers: Vec<String> = self
            .opened_windows
            .iter()
            .filter(|w| w.id != master)
            .map(|w| w.id.clone())
            .collect();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "syncStart",
                        json!({
                            "masterId": master,
                            "followerIds": followers,
                            "clickDelayMin": 20,
                            "clickDelayMax": 80,
                            "typingDelayMs": 30,
                            "autoArrange": true,
                        }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("纯 Rust CDP 多窗口同步已启动", "success", cx);
                    this.refresh_opened_windows(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn toggle_pause_cdp_sync(&mut self, cx: &mut Context<Self>) {
        let next = !self.sync_status.paused;
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("syncPause", json!({ "paused": next }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.refresh_opened_windows(cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn stop_cdp_sync(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { host.invoke("syncStop", json!({}), &token, "") })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.notify("已停止多窗口同步", "info", cx);
                this.refresh_opened_windows(cx);
            });
        })
        .detach();
    }

    pub fn sync_tabs_action(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let url_text = self.sync_url_input.read(cx).value().trim().to_owned();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let params = if action == "open_urls" {
                        let urls: Vec<&str> = url_text.split_whitespace().collect();
                        json!({ "action": action, "urls": urls, "openFirstInCurrent": true })
                    } else {
                        json!({ "action": action })
                    };
                    host.invoke("syncTabsAction", params, &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.notify("同步标签页指令已下发", "success", cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn sync_broadcast_text(&mut self, clear_before: bool, cx: &mut Context<Self>) {
        let text = self.sync_text_input.read(cx).value().to_string();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "syncInputText",
                        json!({ "mode": "unified", "text": text, "clearBefore": clear_before }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => this.notify(
                    format!("已同步输入至 {} 个窗口", v["count"].as_u64().unwrap_or(0)),
                    "success",
                    cx,
                ),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    // ── RPA actions ─────────────────────────────────────────────────────────

    pub fn load_rpa_tasks(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_rpa_tasks() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(list) = res {
                    this.rpa_tasks = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn quick_create_rpa_task(&mut self, cx: &mut Context<Self>) {
        let name = self.rpa_name_input.read(cx).value().trim().to_owned();
        let url = self.rpa_url_input.read(cx).value().trim().to_owned();
        let cron = self.rpa_cron_input.read(cx).value().trim().to_owned();
        if name.is_empty() || url.is_empty() {
            self.notify("请填写任务名称和目标网址", "error", cx);
            return;
        }
        let browser_ids: Vec<String> = if !self.selected_browser_ids.is_empty() {
            self.selected_browser_ids.iter().cloned().collect()
        } else {
            self.browsers.iter().take(1).map(|b| b.id.clone()).collect()
        };
        let freq = if cron.is_empty() { "once" } else { "cron" };
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    api.save_rpa_task(&json!({
                        "name": name,
                        "taskType": "rpa",
                        "browserIds": browser_ids,
                        "frequency": freq,
                        "cronExpr": cron,
                        "concurrency": 2,
                        "timeoutSec": 120,
                        "steps": [
                            { "type": "open_url", "url": url, "waitMs": 3000 },
                            { "type": "scroll", "pixels": 600 },
                            { "type": "delay", "ms": 2000 }
                        ]
                    }))
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("RPA 自动化任务已创建", "success", cx);
                    this.load_rpa_tasks(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn run_rpa_task(&mut self, task: RpaTask, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let val = serde_json::to_value(&task).unwrap_or_default();
                    host.invoke(
                        "runRpaTask",
                        json!({ "task": val, "chosenCacheDir": &cache }),
                        &token,
                        &cache,
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("RPA 任务已启动", "success", cx);
                    this.load_rpa_tasks(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn stop_rpa_task(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { host.invoke("stopRpaTask", json!({ "taskId": id }), &token, "") })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.notify("已请求停止 RPA 任务", "info", cx);
                this.load_rpa_tasks(cx);
            });
        })
        .detach();
    }

    pub fn load_rpa_logs(&mut self, task_id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_rpa_logs(&task_id) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(list) = res {
                    this.rpa_logs = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_rpa_task(&mut self, id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.delete_rpa_tasks(&[id]) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已删除任务", "info", cx);
                    this.load_rpa_tasks(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    // ── Groups, Proxies, Extensions, Bookmarks, Team, Recycle, Logs, Settings ─

    pub fn load_groups(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_groups() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(p) = res {
                    this.groups = p.list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn create_group(&mut self, cx: &mut Context<Self>) {
        let name = self.group_name_input.read(cx).value().trim().to_owned();
        let remark = self.group_remark_input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.notify("请输入分组名称", "error", cx);
            return;
        }
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.add_group(&name, 0, &remark) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("分组已创建", "success", cx);
                    this.load_groups(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn delete_group(&mut self, id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.delete_group(&id) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("分组已删除", "info", cx);
                    this.load_groups(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_proxies(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_proxies("") }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(p) = res {
                    this.proxies = p.list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn add_proxies_from_input(&mut self, cx: &mut Context<Self>) {
        let ptype = self.proxy_protocol.clone();
        let line = self.proxy_line_input.read(cx).value().trim().to_owned();
        if line.is_empty() {
            self.notify("请输入代理地址", "error", cx);
            return;
        }
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    api.batch_add_proxies(if ptype.is_empty() { "socks5" } else { &ptype }, &line)
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("代理已导入", "success", cx);
                    this.load_proxies(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn check_proxy(&mut self, id: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("checkProxyById", json!({ "id": id }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("代理连通性检测完成", "success", cx);
                    this.load_proxies(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn delete_proxy(&mut self, id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.delete_proxy(&id) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已删除代理", "info", cx);
                    this.load_proxies(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_extensions(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_extensions("") }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(list) = res {
                    this.extensions = list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_store_extension(&mut self, cx: &mut Context<Self>) {
        let url = self.ext_store_url_input.read(cx).value().trim().to_owned();
        if url.is_empty() {
            self.notify("请粘贴 Chrome 商店链接或扩展 ID", "error", cx);
            return;
        }
        let host = self.host.clone();
        let api = Arc::clone(&self.api);
        let token = api.token();
        cx.spawn(async move |this, cx| {
            let res: Result<ExtensionItem, String> = cx
                .background_executor()
                .spawn(async move {
                    let meta = host
                        .invoke("fetchStoreExtension", json!({ "url": url }), &token, "")
                        .map_err(|e| e.to_string())?;
                    api.add_extension(&meta)
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(ext) => {
                    this.notify(format!("已导入扩展「{}」", ext.name), "success", cx);
                    this.load_extensions(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn pick_and_import_local_extension(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择本地 Chrome 扩展目录".into()),
        });
        let host = self.host.clone();
        let api = Arc::clone(&self.api);
        let token = api.token();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let res: Result<ExtensionItem, String> = cx
                .background_executor()
                .spawn(async move {
                    let meta = host
                        .invoke("inspectExtensionDir", json!({ "path": dir.to_string_lossy() }), &token, "")
                        .map_err(|e| e.to_string())?;
                    api.add_extension(&meta)
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(ext) => {
                    this.notify(format!("已导入本地扩展「{}」", ext.name), "success", cx);
                    this.load_extensions(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn toggle_extension(&mut self, id: String, enabled: bool, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.toggle_extension(&id, enabled) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.load_extensions(cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn delete_extension(&mut self, id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.delete_extension(&id) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("扩展已删除", "info", cx);
                    this.load_extensions(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_bookmarks(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.get_bookmarks() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(v) = res {
                    if let Ok(list) = serde_json::from_value::<Vec<BookmarkItem>>(v["bookmarks"].clone()) {
                        this.bookmarks = list;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn add_bookmark(&mut self, cx: &mut Context<Self>) {
        let title = self.bookmark_title_input.read(cx).value().trim().to_owned();
        let url = self.bookmark_url_input.read(cx).value().trim().to_owned();
        if title.is_empty() || url.is_empty() {
            self.notify("请输入书签标题和网址", "error", cx);
            return;
        }
        let mut next = self.bookmarks.clone();
        next.push(BookmarkItem {
            id: None,
            title,
            url,
            folder: "默认书签".into(),
            show_on_bookmark_bar: Some(true),
            remark: None,
        });
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.save_bookmarks(&next, "replace") }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("书签已保存", "success", cx);
                    this.load_bookmarks(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn remove_bookmark(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.bookmarks.len() {
            return;
        }
        let mut next = self.bookmarks.clone();
        next.remove(idx);
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.save_bookmarks(&next, "replace") }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.load_bookmarks(cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_team(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { (api.list_users(""), api.list_roles()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(u) = res.0 {
                    this.team_users = u;
                }
                if let Ok(r) = res.1 {
                    this.roles = r;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn create_employee(&mut self, cx: &mut Context<Self>) {
        let username = self.emp_user_input.read(cx).value().trim().to_owned();
        let name = self.emp_name_input.read(cx).value().trim().to_owned();
        let password = self.emp_pass_input.read(cx).value().to_string();
        if username.is_empty() || password.is_empty() {
            self.notify("请填写登录账号和初始密码", "error", cx);
            return;
        }
        let role_id = self.roles.first().map(|r| r.id.clone()).unwrap_or_default();
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    api.add_employee(&json!({
                        "username": username,
                        "name": if name.is_empty() { username.clone() } else { name },
                        "password": password,
                        "userType": 4,
                        "roleId": role_id,
                    }))
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("成员已添加", "success", cx);
                    this.load_team(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn toggle_employee_status(&mut self, id: String, status: i32, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.toggle_user_status(&id, status) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.load_team(cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn delete_employee(&mut self, id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.delete_employee(&id) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("成员已移除", "info", cx);
                    this.load_team(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_recycle(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_recycle() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(p) = res {
                    this.recycled = p.list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn recover_recycled(&mut self, ids: Vec<String>, group_id: String, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.recover_recycle(&ids, &group_id) }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("窗口已恢复", "success", cx);
                    this.load_recycle(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn purge_recycled(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "deleteRecycledProfiles",
                        json!({ "ids": ids, "chosenCacheDir": &cache }),
                        &token,
                        &cache,
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已彻底删除并清理本地缓存", "info", cx);
                    this.load_recycle(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn empty_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("emptyRecycleBin", json!({ "chosenCacheDir": &cache }), &token, &cache)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("回收站已清空", "info", cx);
                    this.load_recycle(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_logs(&mut self, cx: &mut Context<Self>) {
        let kind = self.log_kind.clone();
        let kw = self.log_search_input.read(cx).value().trim().to_owned();
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.list_logs(&kind, &kw) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(p) = res {
                    this.logs = p.list;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_settings(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.get_extended_settings() }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(s) = res {
                    this.ext_settings = s;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_cache_directory(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择浏览器缓存根目录".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(dir) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                this.auth_store.chosen_cache_dir = dir.to_string_lossy().into_owned();
                let _ = this.auth_store.save(&this.data_dir);
                this.notify("已更新本机缓存目录", "success", cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_all_local_cache(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("clearAllLocalCache", json!({ "chosenCacheDir": &cache }), &token, &cache)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.notify("已清理全部闲置窗口本地缓存", "success", cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn set_launch_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.window_behavior.software_launch = mode.to_owned();
        let _ = self.window_behavior.save(&self.data_dir);
        self.notify(format!("已保存启动样式：{mode}"), "success", cx);
        cx.notify();
    }

    pub fn reset_local_api_token(&mut self, cx: &mut Context<Self>) {
        let api = Arc::clone(&self.api);
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { api.reset_local_api_token() }).await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已重置 Local API 访问令牌", "success", cx);
                    this.load_settings(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn auto_install_mcp_clients(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "mcpInstallClients",
                        json!({ "toolset": "core", "installSkill": true }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => this.notify("已自动写入本机 MCP 客户端配置", "success", cx),
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    // ── Kernel, Updater, Feedback & AI Agent actions ────────────────────────

    pub fn download_kernel(&mut self, major: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("downloadKernel", json!({ "version": major }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已启动内核下载任务", "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn delete_kernel(&mut self, version: String, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("deleteKernel", json!({ "version": version }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已移除内核", "info", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn pick_custom_kernel(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择本机 Chromium / Chrome 可执行文件".into()),
        });
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(file) = paths.into_iter().next() else { return };
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "setKernelPath",
                        json!({ "kernelPath": file.to_string_lossy(), "picked": true }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.notify("已配置自定义指纹内核路径", "success", cx);
                    this.refresh_all_bg(cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn check_app_update(&mut self, cx: &mut Context<Self>) {
        let updater = Arc::clone(&self.updater);
        let running = self.opened_windows.len();
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { updater.check(running) }).await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(st) => this.update_status = st,
                    Err(e) => {
                        this.update_status = this.updater.status(running);
                        this.notify(e, "error", cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn download_app_update(&mut self, cx: &mut Context<Self>) {
        let updater = Arc::clone(&self.updater);
        let running = self.opened_windows.len();
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move { updater.download(running) }).await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(st) => {
                        this.update_status = st;
                        this.notify("更新包已下载并 SHA-256 校验通过", "success", cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn apply_app_update(&mut self, cx: &mut Context<Self>) {
        let updater = Arc::clone(&self.updater);
        let running = self.opened_windows.len();
        match updater.apply(running, true) {
            Ok(st) => {
                self.update_status = st;
                self.host.shutdown();
                cx.quit();
            }
            Err(e) => self.notify(e, "error", cx),
        }
    }

    pub fn submit_feedback(&mut self, cx: &mut Context<Self>) {
        let Some(inputs) = &self.feedback_modal else {
            return;
        };
        let title = inputs.title.read(cx).value().trim().to_owned();
        let desc = inputs.desc.read(cx).value().trim().to_owned();
        if title.is_empty() {
            self.notify("请填写反馈标题", "error", cx);
            return;
        }
        let api = Arc::clone(&self.api);
        let tab = self.active_tab.key().to_owned();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    api.submit_feedback(&json!({
                        "kind": "bug",
                        "module": tab,
                        "severity": "normal",
                        "title": title,
                        "description": desc,
                        "includeEnv": true,
                        "env": {
                            "appVersion": APP_VERSION,
                            "platform": std::env::consts::OS,
                            "arch": std::env::consts::ARCH,
                            "activeTab": tab,
                        }
                    }))
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(_) => {
                    this.feedback_modal = None;
                    this.notify("反馈已提交，感谢您的建议！", "success", cx);
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn load_agent_config(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { host.invoke("agentGetConfig", json!({}), &token, "") })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(v) = res {
                    if let Ok(cfg) = serde_json::from_value::<AgentPublicConfig>(v["config"].clone()) {
                        this.agent_config = cfg;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_agent_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_config_open = true;
        let provider_id = self
            .agent_config
            .active()
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "deepseek".into());
        self.populate_agent_config_inputs(&provider_id, window, cx);
        cx.notify();
    }

    pub fn populate_agent_config_inputs(
        &mut self,
        provider_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = self
            .agent_config
            .providers
            .iter()
            .find(|x| x.id == provider_id)
            .cloned()
            .unwrap_or_default();
        let key_placeholder = if p.base_url.contains("127.0.0.1") || p.base_url.contains("localhost")
        {
            "本地模型无需 API Key".to_owned()
        } else if p.has_api_key && !p.api_key_hint.is_empty() {
            format!("已配置 {}（留空保持不变）", p.api_key_hint)
        } else {
            "输入 API Key（sk-...）".to_owned()
        };
        self.agent_fetched_models.clear();
        self.agent_config_inputs = Some(AgentConfigInputs {
            provider_id: if p.id.is_empty() {
                provider_id.to_owned()
            } else {
                p.id
            },
            protocol: if p.protocol.is_empty() {
                "openai".into()
            } else {
                p.protocol
            },
            quick_import: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("粘贴 API Key / 接口地址 / curl 自动识别")
            }),
            base_url: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("https://api.deepseek.com/v1")
                    .default_value(p.base_url)
            }),
            model: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("deepseek-chat / gpt-4o-mini / claude-sonnet-4-20250514")
                    .default_value(p.model)
            }),
            api_key: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(key_placeholder)
                    .masked(true)
            }),
        });
    }

    pub fn select_agent_provider(
        &mut self,
        provider_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.populate_agent_config_inputs(&provider_id, window, cx);
        cx.notify();
    }

    pub fn quick_import_agent_provider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inputs) = &self.agent_config_inputs else {
            return;
        };
        let raw = inputs.quick_import.read(cx).value().trim().to_owned();
        if raw.is_empty() {
            self.notify("请先粘贴 API Key、接口地址或 curl 示例", "error", cx);
            return;
        }
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("agentQuickImportProvider", json!({ "text": raw }), &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    if let Ok(cfg) = serde_json::from_value::<AgentPublicConfig>(v["config"].clone()) {
                        this.agent_config = cfg;
                    }
                    let label = v["detected"]["providerId"]
                        .as_str()
                        .unwrap_or("模型服务商");
                    this.agent_config_open = false;
                    this.notify(format!("已智能识别并启用：{label}"), "success", cx);
                    cx.notify();
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
        let _ = window;
    }

    pub fn fetch_agent_models(&mut self, cx: &mut Context<Self>) {
        let Some(inputs) = &self.agent_config_inputs else {
            return;
        };
        let base_url = inputs.base_url.read(cx).value().trim().to_owned();
        let api_key = inputs.api_key.read(cx).value().trim().to_owned();
        let protocol = inputs.protocol.clone();
        self.agent_fetching_models = true;
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut payload = json!({ "baseUrl": base_url, "protocol": protocol });
                    if !api_key.is_empty() {
                        payload["apiKey"] = json!(api_key);
                    }
                    host.invoke("agentFetchModels", payload, &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.agent_fetching_models = false;
                match res {
                    Ok(v) => {
                        let models: Vec<String> = v["models"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|m| m.as_str().map(str::to_owned))
                                    .take(24)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let n = models.len();
                        this.agent_fetched_models = models;
                        this.notify(format!("已拉取 {n} 个可用模型"), "success", cx);
                    }
                    Err(e) => this.notify(e, "error", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_fetched_agent_model(
        &mut self,
        model: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(inputs) = &mut self.agent_config_inputs {
            inputs.model = cx.new(|cx| InputState::new(window, cx).default_value(model));
            cx.notify();
        }
    }

    pub fn save_agent_config(&mut self, cx: &mut Context<Self>) {
        let Some(inputs) = &self.agent_config_inputs else {
            return;
        };
        let provider_id = inputs.provider_id.clone();
        let protocol = inputs.protocol.clone();
        let base_url = inputs.base_url.read(cx).value().trim().to_owned();
        let model = inputs.model.read(cx).value().trim().to_owned();
        let api_key = inputs.api_key.read(cx).value().trim().to_owned();
        if base_url.is_empty() || model.is_empty() {
            self.notify("请填写接口地址（Base URL）和模型名称", "error", cx);
            return;
        }
        let mut patch = json!({
            "activeProvider": provider_id,
            "protocol": protocol,
            "baseUrl": base_url,
            "model": model,
        });
        if !api_key.is_empty() {
            patch["apiKey"] = json!(api_key);
        }
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke("agentSaveConfig", patch, &token, "")
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(v) => {
                    if let Ok(cfg) = serde_json::from_value::<AgentPublicConfig>(v["config"].clone()) {
                        this.agent_config = cfg;
                    }
                    this.agent_config_open = false;
                    this.notify("AI 模型配置已保存并加密存储", "success", cx);
                    cx.notify();
                }
                Err(e) => this.notify(e, "error", cx),
            });
        })
        .detach();
    }

    pub fn set_agent_safety_mode(
        &mut self,
        require_approval: bool,
        draft_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.agent_config.require_approval = require_approval;
        self.agent_config.draft_only = draft_only;
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    host.invoke(
                        "agentSaveConfig",
                        json!({
                            "requireApproval": require_approval,
                            "draftOnly": draft_only,
                        }),
                        &token,
                        "",
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(v) = res {
                    if let Ok(cfg) = serde_json::from_value::<AgentPublicConfig>(v["config"].clone()) {
                        this.agent_config = cfg;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_agent_window_target(&mut self, window_id: String, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .agent_selected_window_ids
            .iter()
            .position(|id| id == &window_id)
        {
            self.agent_selected_window_ids.remove(pos);
        } else {
            self.agent_selected_window_ids.push(window_id);
        }
        cx.notify();
    }

    pub fn stop_agent_run(&mut self, cx: &mut Context<Self>) {
        let Some(run_id) = self.agent_active_run_id.clone() else {
            return;
        };
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    let _ = host.invoke("agentStopRun", json!({ "runId": run_id }), &token, "");
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.agent_pending_gate = None;
                this.notify("已请求停止 AI 执行", "info", cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn respond_agent_gate(&mut self, approved: bool, cx: &mut Context<Self>) {
        let Some(gate) = self.agent_pending_gate.take() else {
            return;
        };
        cx.notify();
        let host = self.host.clone();
        let token = self.api.token();
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    let _ = host.invoke(
                        "agentRespondGate",
                        json!({
                            "runId": gate.run_id,
                            "gateId": gate.gate_id,
                            "approved": approved,
                            "note": if approved { "" } else { "用户拒绝了该敏感操作" },
                        }),
                        &token,
                        "",
                    );
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.notify(
                    if approved { "已批准执行敏感操作" } else { "已拒绝该操作" },
                    "info",
                    cx,
                );
                cx.notify();
            });
        })
        .detach();
    }

    pub fn send_agent_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agent_config.is_ready() {
            self.open_agent_config(window, cx);
            self.notify("请先配置 AI 模型与 API Key（或切换本地 Ollama）", "info", cx);
            return;
        }
        let Some(prompt_ent) = &self.agent_prompt_input else {
            return;
        };
        let prompt = prompt_ent.read(cx).value().trim().to_owned();
        if prompt.is_empty() || self.agent_running {
            return;
        }
        self.agent_prompt_input = Some(cx.new(|cx| {
            InputState::new(window, cx).placeholder("例如：打开 #66 窗口并检查当前出口 IP")
        }));
        self.agent_messages.push(AgentDisplayMessage {
            id: format!("u-{}", self.agent_messages.len()),
            role: "user".into(),
            content: prompt.clone(),
            ..Default::default()
        });
        let assistant_msg_id = format!("a-{}", self.agent_messages.len());
        self.agent_messages.push(AgentDisplayMessage {
            id: assistant_msg_id.clone(),
            role: "assistant".into(),
            content: "正在思考…".into(),
            ..Default::default()
        });
        self.agent_running = true;
        self.agent_pending_gate = None;
        cx.notify();

        let host = self.host.clone();
        let token = self.api.token();
        let cache = self.auth_store.chosen_cache_dir.clone();
        let tid = self.agent_thread_id.clone();
        let window_ids = self.agent_selected_window_ids.clone();
        cx.spawn(async move |this, cx| {
            let start_res = cx
                .background_executor()
                .spawn({
                    let host = host.clone();
                    let token = token.clone();
                    let cache = cache.clone();
                    async move {
                        host.invoke(
                            "agentStartTurn",
                            json!({
                                "prompt": prompt,
                                "threadId": tid,
                                "windowIds": window_ids,
                                "chosenCacheDir": &cache,
                            }),
                            &token,
                            &cache,
                        )
                        .map_err(|e| e.to_string())
                    }
                })
                .await;

            let (run_id, thread_id) = match start_res {
                Ok(v) => (
                    v["runId"].as_str().unwrap_or("").to_owned(),
                    v["threadId"].as_str().unwrap_or("").to_owned(),
                ),
                Err(e) => {
                    let _ = this.update(cx, |this, cx| {
                        this.agent_running = false;
                        if let Some(m) = this.agent_messages.iter_mut().find(|m| m.id == assistant_msg_id) {
                            m.content = format!("启动失败：{e}");
                            m.is_error = Some(true);
                        }
                        cx.notify();
                    });
                    return;
                }
            };

            let _ = this.update(cx, |this, cx| {
                this.agent_active_run_id = Some(run_id.clone());
                if !thread_id.is_empty() {
                    this.agent_thread_id = Some(thread_id.clone());
                }
                cx.notify();
            });

            let mut cursor = 0usize;
            let mut streamed = String::new();
            let mut final_err: Option<String> = None;

            for _ in 0..800 {
                let poll = cx
                    .background_executor()
                    .spawn({
                        let host = host.clone();
                        let run_id = run_id.clone();
                        let token = token.clone();
                        let cache = cache.clone();
                        async move {
                            host.invoke(
                                "agentPollRun",
                                json!({ "runId": &run_id, "cursor": cursor }),
                                &token,
                                &cache,
                            )
                            .map_err(|e| e.to_string())
                        }
                    })
                    .await;

                let Ok(poll_val) = poll else {
                    final_err = poll.err();
                    break;
                };
                cursor = poll_val["cursor"].as_u64().unwrap_or(cursor as u64) as usize;
                let done = poll_val["done"].as_bool() == Some(true);

                if let Some(evts) = poll_val["events"].as_array() {
                    if !evts.is_empty() {
                        let evts_owned = evts.clone();
                        let run_id_c = run_id.clone();
                        let _ = this.update(cx, |this, cx| {
                            for ev in &evts_owned {
                                match ev["type"].as_str() {
                                    Some("text_delta") => {
                                        if let Some(d) = ev["delta"].as_str() {
                                            streamed.push_str(d);
                                            if let Some(m) = this
                                                .agent_messages
                                                .iter_mut()
                                                .find(|m| m.id == assistant_msg_id)
                                            {
                                                m.content = streamed.clone();
                                            }
                                        }
                                    }
                                    Some("tool_start") => {
                                        let tool = ev["name"]
                                            .as_str()
                                            .or_else(|| ev["toolName"].as_str())
                                            .unwrap_or("tool");
                                        this.agent_messages.push(AgentDisplayMessage {
                                            id: format!("t-{}", this.agent_messages.len()),
                                            role: "tool".into(),
                                            content: format!("正在执行工具：{tool}"),
                                            tool_name: Some(tool.to_owned()),
                                            is_error: None,
                                        });
                                    }
                                    Some("approval_required") => {
                                        this.agent_pending_gate = Some(AgentPendingGate {
                                            run_id: run_id_c.clone(),
                                            gate_id: ev["gateId"].as_str().unwrap_or("").to_owned(),
                                            tool_name: ev["toolName"].as_str().unwrap_or("").to_owned(),
                                            reason: ev["reason"]
                                                .as_str()
                                                .unwrap_or("需要人工确认敏感操作")
                                                .to_owned(),
                                            is_publish: ev["isPublish"].as_bool().unwrap_or(false),
                                        });
                                    }
                                    Some("gate_resolved") => {
                                        this.agent_pending_gate = None;
                                    }
                                    Some("assistant_end") => {
                                        if let Some(c) = ev["content"].as_str() {
                                            if !c.is_empty() {
                                                streamed = c.to_owned();
                                                if let Some(m) = this
                                                    .agent_messages
                                                    .iter_mut()
                                                    .find(|m| m.id == assistant_msg_id)
                                                {
                                                    m.content = streamed.clone();
                                                }
                                            }
                                        }
                                    }
                                    Some("error") => {
                                        final_err = Some(
                                            ev["message"]
                                                .as_str()
                                                .unwrap_or("AI 执行出错")
                                                .to_owned(),
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            cx.notify();
                        });
                    }
                }

                if done || final_err.is_some() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(160)).await;
            }

            let _ = this.update(cx, |this, cx| {
                this.agent_running = false;
                this.agent_active_run_id = None;
                this.agent_pending_gate = None;
                if let Some(err) = final_err {
                    if let Some(m) = this
                        .agent_messages
                        .iter_mut()
                        .find(|m| m.id == assistant_msg_id)
                    {
                        m.content = format!("执行提示：{err}");
                        m.is_error = Some(true);
                    }
                } else if streamed.is_empty() {
                    if let Some(m) = this
                        .agent_messages
                        .iter_mut()
                        .find(|m| m.id == assistant_msg_id)
                    {
                        m.content = "已完成操作".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Chrome: Glossy TopBar + Collapsible Sidebar + Toast Stack ───────────

    fn render_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (user_name, user_role, user_initial) = self
            .user
            .as_ref()
            .map(|u| {
                let name = if u.name.is_empty() {
                    u.username.clone()
                } else {
                    u.name.clone()
                };
                let initial = name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "U".to_owned());
                (name, u.role_badge().to_owned(), initial)
            })
            .unwrap_or_else(|| ("成员".into(), String::new(), "U".into()));
        let kernel_ok = self.kernel.as_ref().is_some_and(|k| k.ready);
        let has_update = matches!(self.update_status.state.as_str(), "available" | "ready")
            || (!self.update_status.available_version.is_empty()
                && self.update_status.available_version != self.update_status.current_version);

        div()
            .h(px(52.))
            .w_full()
            .px(px(18.))
            .bg(theme::bg_topbar())
            .border_b_1()
            .border_color(theme::border_glass())
            .flex()
            .items_center()
            .justify_between()
            // Brand Logo + Name
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(28.))
                            .rounded(px(7.))
                            .overflow_hidden()
                            .child(gpui::img(LOGO_PNG_PATH).w(px(28.)).h(px(28.))),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::ink())
                            .child("FingerBox"),
                    ),
            )
            // Right Actions: 3 clean visual zones (Runtime Status | Tools | Account)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    // Zone 1: Runtime Status (compact quiet pills)
                    .child(
                        div()
                            .id("top-kernel")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.kernel_modal_open = true;
                                cx.notify();
                            }))
                            .child(if kernel_ok {
                                theme::live_pill("内核就绪", theme::success(), theme::success_soft())
                                    .h(px(28.))
                            } else {
                                status_pill("配置内核", theme::warning(), theme::warning_soft(), None)
                                    .h(px(28.))
                            }),
                    )
                    .child(
                        div()
                            .id("top-mem")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_tab(NavTab::Settings, window, cx);
                            }))
                            .child(if self.memory_pool.config.enabled {
                                theme::live_pill(
                                    format!(
                                        "内存池 · 休眠{} · 省{}MB",
                                        self.memory_pool.hibernated_count,
                                        self.memory_pool.metrics.estimated_saved_mb
                                    ),
                                    theme::violet(),
                                    theme::violet_soft(),
                                )
                                .h(px(28.))
                            } else {
                                div()
                                    .h(px(28.))
                                    .px(px(10.))
                                    .rounded_full()
                                    .bg(theme::surface_subtle())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme::ink_secondary())
                                    .hover(|s| s.bg(rgba(0xE2E8F099)).text_color(theme::ink()))
                                    .child(format!("运行 {} 窗", self.opened_windows.len()))
                            }),
                    )
                    .child(v_divider())
                    // Zone 2: Tools (restrained soft-accent AI + borderless ghost actions)
                    .child(
                        div()
                            .id("top-ai")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_ai_drawer(window, cx);
                            }))
                            .child(soft_accent_btn(
                                "top-ai-in",
                                "AI Agent",
                                self.ai_drawer_open,
                            )),
                    )
                    .child(
                        div()
                            .id("top-upd")
                            .h(px(30.))
                            .px(px(10.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(5.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink_secondary())
                            .hover(|s| s.bg(rgba(0xE2E8F088)).text_color(theme::ink()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_modal_open = true;
                                cx.notify();
                            }))
                            .child("更新")
                            .when(has_update, |el| {
                                el.child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(theme::primary()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("top-fb")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_feedback_modal(window, cx);
                            }))
                            .child(ghost_btn("top-fb-in", "反馈")),
                    )
                    .child(v_divider())
                    // Zone 3: Account avatar + name/role + quiet logout
                    .child(
                        div()
                            .h(px(30.))
                            .px(px(6.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(
                                div()
                                    .w(px(24.))
                                    .h(px(24.))
                                    .rounded_full()
                                    .bg(theme::primary_soft())
                                    .border_1()
                                    .border_color(theme::border_primary_soft())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::primary())
                                    .child(user_initial),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme::ink())
                                    .child(user_name),
                            )
                            .when(!user_role.is_empty(), |el| {
                                el.child(
                                    div()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(5.))
                                        .bg(theme::surface_subtle())
                                        .text_size(px(10.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(theme::ink_muted())
                                        .child(user_role),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("top-logout")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.logout(cx);
                            }))
                            .child(ghost_danger_btn("top-logout-in", "退出")),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let collapsed = self.sidebar_collapsed;
        let groups: &[(&str, &[NavTab])] = &[
            (
                "工作台",
                &[NavTab::Dashboard, NavTab::Browsers, NavTab::Synchronizer, NavTab::Rpa],
            ),
            (
                "资源管理",
                &[NavTab::Groups, NavTab::Proxies, NavTab::Extensions, NavTab::Bookmarks],
            ),
            (
                "团队与系统",
                &[NavTab::Employees, NavTab::Recycle, NavTab::Logs, NavTab::Settings],
            ),
        ];

        let mut nav = div()
            .id("sidebar-nav-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(if collapsed { 6. } else { 14. }))
            .p(px(if collapsed { 8. } else { 12. }));

        let mut rendered_groups = 0usize;
        for (title, items) in groups {
            let visible: Vec<NavTab> = items
                .iter()
                .copied()
                .filter(|t| self.user.as_ref().is_none_or(|u| u.can_see_tab(*t)))
                .collect();
            if visible.is_empty() {
                continue;
            }
            if collapsed && rendered_groups > 0 {
                nav = nav.child(
                    div()
                        .mx(px(8.))
                        .my(px(2.))
                        .h(px(1.))
                        .bg(theme::border_glass()),
                );
            }
            rendered_groups += 1;

            let mut sec = div().flex().flex_col().gap(px(3.));
            if !collapsed {
                sec = sec.child(
                    div()
                        .px(px(10.))
                        .pb(px(4.))
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::ink_muted())
                        .child(*title),
                );
            }
            for tab in visible {
                let active = self.active_tab == tab;
                let icon_color = if active {
                    theme::primary()
                } else {
                    theme::ink_muted()
                };
                sec = sec.child(
                    div()
                        .id(SharedString::from(format!("nav-tab-{}", tab.key())))
                        .h(px(36.))
                        .w_full()
                        .px(px(if collapsed { 0. } else { 11. }))
                        .rounded(px(9.))
                        .flex()
                        .items_center()
                        .when(collapsed, |s| s.justify_center())
                        .gap(px(9.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .when(active, |s| {
                            s.bg(rgb(0xFFFFFF))
                                .border_1()
                                .border_color(theme::border_primary_soft())
                                .shadow(theme::shadow_card())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme::primary())
                        })
                        .when(!active, |s| {
                            s.text_color(theme::ink_secondary())
                                .hover(|h| h.bg(rgba(0xFFFFFFCC)).text_color(theme::ink()))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_tab(tab, window, cx);
                        }))
                        .child(
                            svg()
                                .path(tab.icon_path())
                                .size(px(if collapsed { 17. } else { 16. }))
                                .flex_shrink_0()
                                .text_color(icon_color),
                        )
                        .when(!collapsed, |el| el.child(tab.label())),
                );
            }
            nav = nav.child(sec);
        }

        div()
            .w(px(if collapsed { 60. } else { 212. }))
            .flex_shrink_0()
            .h_full()
            .bg(theme::bg_sidebar())
            .border_r_1()
            .border_color(theme::border_glass())
            .flex()
            .flex_col()
            .child(nav)
            .child(
                div()
                    .p(px(if collapsed { 8. } else { 10. }))
                    .border_t_1()
                    .border_color(theme::border_glass())
                    .child(
                        div()
                            .id("sidebar-collapse")
                            .h(px(34.))
                            .w_full()
                            .px(px(if collapsed { 0. } else { 10. }))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::ink_secondary())
                            .hover(|s| s.bg(rgba(0xE2E8F088)).text_color(theme::ink()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_collapsed = !this.sidebar_collapsed;
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path(if collapsed {
                                        "icons/panel-left-open.svg"
                                    } else {
                                        "icons/panel-left-close.svg"
                                    })
                                    .size(px(16.))
                                    .flex_shrink_0()
                                    .text_color(theme::ink_muted()),
                            )
                            .when(!collapsed, |el| el.child("收起侧栏")),
                    ),
            )
    }

    fn render_toasts(&self) -> impl IntoElement {
        let mut stack = div()
            .absolute()
            .top(px(66.))
            .right(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.));
        for t in &self.toasts {
            let (fg, bg) = match t.kind {
                "success" => (theme::success(), theme::success_soft()),
                "error" => (theme::danger(), theme::danger_soft()),
                _ => (theme::primary(), theme::primary_soft()),
            };
            stack = stack.child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(bg)
                    .border_1()
                    .border_color(fg.opacity(0.35))
                    .shadow(theme::shadow_card())
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(fg)
                    .with_animation(
                        ("toast", t.id),
                        Animation::new(Duration::from_millis(200))
                            .with_easing(gpui::ease_out_quint()),
                        |el, d| el.opacity(0.2 + d * 0.8).mt(px((1.0 - d) * -8.0)),
                    )
                    .child(t.msg.clone()),
            );
        }
        stack
    }
}

impl Render for FingerBoxApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.user.is_none() {
            return div()
                .size_full()
                .relative()
                .child(self.render_login_page(window, cx))
                .child(self.render_toasts());
        }

        let main_body = match self.active_tab {
            NavTab::Dashboard => self.render_dashboard_page(window, cx).into_any_element(),
            NavTab::Browsers => self.render_browsers_page(window, cx).into_any_element(),
            NavTab::Synchronizer => self.render_synchronizer_page(window, cx).into_any_element(),
            NavTab::Rpa => self.render_rpa_page(window, cx).into_any_element(),
            NavTab::Groups => self.render_groups_page(window, cx).into_any_element(),
            NavTab::Proxies => self.render_proxies_page(window, cx).into_any_element(),
            NavTab::Extensions => self.render_extensions_page(window, cx).into_any_element(),
            NavTab::Bookmarks => self.render_bookmarks_page(window, cx).into_any_element(),
            NavTab::Employees => self.render_employees_page(window, cx).into_any_element(),
            NavTab::Recycle => self.render_recycle_page(window, cx).into_any_element(),
            NavTab::Logs => self.render_logs_page(window, cx).into_any_element(),
            NavTab::Settings => self.render_settings_page(window, cx).into_any_element(),
        };

        ambient_canvas()
            .relative()
            .flex()
            .flex_col()
            .child(self.render_topbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.render_sidebar(cx))
                    .child(
                        div()
                            .id("main-scroll-pane")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_scroll()
                            .p(px(24.))
                            .child(main_body),
                    )
                    .when(self.ai_drawer_open, |el| {
                        el.child(self.render_ai_agent_panel(cx))
                    }),
            )
            .when_some(self.render_overlays(window, cx), |el, overlays| el.child(overlays))
            .child(self.render_toasts())
    }
}
