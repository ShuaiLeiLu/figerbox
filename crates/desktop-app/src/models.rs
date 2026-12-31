use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavTab {
    Dashboard,
    Browsers,
    Synchronizer,
    Rpa,
    Groups,
    Proxies,
    Extensions,
    Bookmarks,
    Employees,
    Recycle,
    Logs,
    Settings,
}

impl NavTab {
    pub fn key(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Browsers => "browsers",
            Self::Synchronizer => "synchronizer",
            Self::Rpa => "rpa",
            Self::Groups => "groups",
            Self::Proxies => "proxies",
            Self::Extensions => "extensions",
            Self::Bookmarks => "bookmarks",
            Self::Employees => "employees",
            Self::Recycle => "recycle",
            Self::Logs => "logs",
            Self::Settings => "settings",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "首页概览",
            Self::Browsers => "浏览器窗口",
            Self::Synchronizer => "窗口同步器",
            Self::Rpa => "RPA 自动化",
            Self::Groups => "分组管理",
            Self::Proxies => "代理 IP 池",
            Self::Extensions => "扩展中心",
            Self::Bookmarks => "收藏夹",
            Self::Employees => "员工与权限",
            Self::Recycle => "窗口回收站",
            Self::Logs => "操作日志",
            Self::Settings => "系统设置",
        }
    }

    pub fn icon_path(self) -> &'static str {
        match self {
            Self::Dashboard => "icons/layout-grid.svg",
            Self::Browsers => "icons/app-window.svg",
            Self::Synchronizer => "icons/layers.svg",
            Self::Rpa => "icons/bot.svg",
            Self::Groups => "icons/folder.svg",
            Self::Proxies => "icons/globe.svg",
            Self::Extensions => "icons/puzzle.svg",
            Self::Bookmarks => "icons/bookmark.svg",
            Self::Employees => "icons/users.svg",
            Self::Recycle => "icons/trash.svg",
            Self::Logs => "icons/scroll-text.svg",
            Self::Settings => "icons/settings.svg",
        }
    }

    pub fn required_perm(self) -> Option<&'static str> {
        match self {
            Self::Dashboard | Self::Bookmarks => None,
            Self::Browsers => Some("browser:list"),
            Self::Synchronizer | Self::Rpa => Some("browser:open"),
            Self::Groups => Some("group:list"),
            Self::Proxies => Some("proxy:list"),
            Self::Extensions => Some("extensions:index"),
            Self::Employees => Some("user:manage"),
            Self::Recycle => Some("recycle:list"),
            Self::Logs => Some("logs:list"),
            Self::Settings => Some("setting:manage"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: Option<T>,
    pub msg: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedResult<T> {
    #[serde(default)]
    pub page: usize,
    #[serde(default)]
    pub page_size: usize,
    #[serde(default)]
    pub total_num: usize,
    #[serde(default)]
    pub list: Vec<T>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub team_id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub tel: String,
    #[serde(default)]
    pub user_type: i32,
    #[serde(default)]
    pub role_id: String,
    #[serde(default)]
    pub role_name: String,
    #[serde(default)]
    pub manager_id: String,
    #[serde(default)]
    pub manager_name: String,
    #[serde(default)]
    pub authorized_group_ids: Vec<String>,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub profile_count: usize,
    #[serde(default)]
    pub max_browsers: Option<i64>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub last_login_time: String,
}

impl UserAccount {
    pub fn can_see_tab(&self, tab: NavTab) -> bool {
        if self.user_type == 1 {
            return true;
        }
        if tab == NavTab::Employees {
            return self.user_type <= 3 || self.permissions.iter().any(|p| p == "user:manage");
        }
        match tab.required_perm() {
            None => true,
            Some(perm) => self.permissions.iter().any(|p| p == perm),
        }
    }

    pub fn role_badge(&self) -> &'static str {
        match self.user_type {
            1 => "主账号",
            2 => "管理员",
            3 => "经理",
            _ => "成员",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub sort_num: i64,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub profile_count: usize,
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub updated_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub proxy_type: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub proxy_user_name: String,
    #[serde(default)]
    pub proxy_password: String,
    #[serde(default)]
    pub enable_socks5_udp: bool,
    #[serde(default)]
    pub last_ip: String,
    #[serde(default)]
    pub country_name: String,
    #[serde(default)]
    pub country_code: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub time_zone: String,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub bound_count: usize,
    #[serde(default)]
    pub checked_time: String,
    #[serde(default)]
    pub is_public: Option<bool>,
    #[serde(default)]
    pub tags: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserFingerPrint {
    #[serde(default)]
    pub core_product: String,
    #[serde(default)]
    pub core_version: String,
    #[serde(default)]
    pub os_name: String,
    #[serde(default)]
    pub os_version: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub seed: i64,
    #[serde(default)]
    pub is_ip_create_time_zone: bool,
    #[serde(default)]
    pub time_zone: String,
    #[serde(default)]
    pub web_rtc: String,
    #[serde(default)]
    pub languages: String,
    #[serde(default)]
    pub resolution: String,
    #[serde(default)]
    pub open_width: i32,
    #[serde(default)]
    pub open_height: i32,
    #[serde(default)]
    pub canvas: String,
    #[serde(default)]
    pub web_gl: String,
    #[serde(default)]
    pub audio_context: String,
    #[serde(default)]
    pub hardware_concurrency: String,
    #[serde(default)]
    pub device_memory: String,
    #[serde(default)]
    pub launch_args: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tags: Option<String>,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub fa_secret_key: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub proxy_method: i32,
    #[serde(default)]
    pub proxy_id: String,
    #[serde(default)]
    pub proxy_type: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub proxy_user_name: String,
    #[serde(default)]
    pub proxy_password: String,
    #[serde(default)]
    pub last_ip: String,
    #[serde(default)]
    pub last_country: String,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub last_open_time: String,
    #[serde(default)]
    pub owner_name: Option<String>,
    #[serde(default)]
    pub is_favorite: Option<bool>,
    #[serde(default)]
    pub browser_finger_print: BrowserFingerPrint,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardOverview {
    #[serde(default)]
    pub total_profiles: usize,
    #[serde(default)]
    pub opened_count: usize,
    #[serde(default)]
    pub today_opens: usize,
    #[serde(default)]
    pub recycled_count: usize,
    #[serde(default)]
    pub total_groups: usize,
    #[serde(default)]
    pub total_proxies: usize,
    #[serde(default)]
    pub active_proxies: usize,
    #[serde(default)]
    pub total_users: usize,
    #[serde(default)]
    pub enabled_users: usize,
    #[serde(default)]
    pub enabled_extensions: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelVersionItem {
    #[serde(default)]
    pub major: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub size_mb: f64,
    #[serde(default)]
    pub downloadable: bool,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub executable_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub downloading: bool,
    #[serde(default)]
    pub download_percent: u32,
    #[serde(default)]
    pub download_message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelStatus {
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub executable_path: String,
    #[serde(default)]
    pub downloading: bool,
    #[serde(default)]
    pub download_percent: u32,
    #[serde(default)]
    pub download_message: String,
    #[serde(default)]
    pub kernels: Vec<KernelVersionItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaStep {
    #[serde(rename = "type", default)]
    pub step_type: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub ms: Option<u64>,
    #[serde(default)]
    pub pixels: Option<i32>,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub wait_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaTask {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub task_type: String,
    #[serde(default)]
    pub browser_ids: Vec<String>,
    #[serde(default)]
    pub steps: Vec<RpaStep>,
    #[serde(default)]
    pub frequency: String,
    #[serde(default)]
    pub cron_expr: String,
    #[serde(default)]
    pub concurrency: i32,
    #[serde(default)]
    pub timeout_sec: i32,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub last_run_time: String,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaLogItem {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub browser_id: String,
    #[serde(default)]
    pub browser_seq: i64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub chrome_ext_id: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub pin_mode: i32,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub show_on_bookmark_bar: Option<bool>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub role_name: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub user_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecycledProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub owner_name: String,
    #[serde(default)]
    pub deleted_by_name: String,
    #[serde(default)]
    pub deleted_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationLogItem {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub log_kind: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub ip_addr: String,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedWindowInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub http: String,
    #[serde(default)]
    pub ws: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub master_id: String,
    #[serde(default)]
    pub follower_ids: Vec<String>,
    #[serde(default)]
    pub click_delay_min: u64,
    #[serde(default)]
    pub click_delay_max: u64,
    #[serde(default)]
    pub typing_delay_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateStatus {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub current_version: String,
    #[serde(default)]
    pub available_version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub release_notes: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub download_percent: u32,
    #[serde(default)]
    pub running_browsers: usize,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub configured: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub module: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub sync_status: String,
    #[serde(default)]
    pub github_issue_number: i64,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAccount {
    pub username: String,
    pub name: String,
    pub role_name: String,
    pub token: String,
    pub server_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDisplayMessage {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub is_error: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProviderConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub has_api_key: bool,
    #[serde(default)]
    pub api_key_hint: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPublicConfig {
    #[serde(default)]
    pub active_provider: String,
    #[serde(default)]
    pub providers: Vec<AgentProviderConfig>,
    #[serde(default)]
    pub input_mode: String,
    #[serde(default)]
    pub require_approval: bool,
    #[serde(default)]
    pub draft_only: bool,
    #[serde(default)]
    pub max_tool_rounds: usize,
}

impl AgentPublicConfig {
    pub fn active(&self) -> Option<&AgentProviderConfig> {
        self.providers
            .iter()
            .find(|p| p.id == self.active_provider)
            .or_else(|| self.providers.first())
    }

    pub fn is_ready(&self) -> bool {
        let Some(p) = self.active() else {
            return false;
        };
        if p.base_url.trim().is_empty() || p.model.trim().is_empty() {
            return false;
        }
        let is_local = p.base_url.contains("127.0.0.1") || p.base_url.contains("localhost");
        is_local || p.has_api_key
    }
}

#[derive(Debug, Clone, Default)]
pub struct AgentPendingGate {
    pub run_id: String,
    pub gate_id: String,
    pub tool_name: String,
    pub reason: String,
    pub is_publish: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentThreadSummary {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub message_count: usize,
    #[serde(default)]
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPoolConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub max_concurrent: u32,
    #[serde(default)]
    pub idle_hibernate_minutes: u32,
    #[serde(default)]
    pub pinned_window_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HibernatedWindowItem {
    #[serde(default)]
    pub window_id: String,
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub hibernated_at: u64,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub saved_tabs: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPoolMetrics {
    #[serde(default)]
    pub total_hibernations: u64,
    #[serde(default)]
    pub auto_swaps: u64,
    #[serde(default)]
    pub idle_reclaims: u64,
    #[serde(default)]
    pub estimated_saved_mb: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPoolStatus {
    #[serde(default)]
    pub config: MemoryPoolConfig,
    #[serde(default)]
    pub running_count: usize,
    #[serde(default)]
    pub hibernated_count: usize,
    #[serde(default)]
    pub hibernated: Vec<HibernatedWindowItem>,
    #[serde(default)]
    pub metrics: MemoryPoolMetrics,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtendedSettings {
    #[serde(default)]
    pub open_at_login: bool,
    #[serde(default)]
    pub software_launch: String,
    #[serde(default)]
    pub close_action: String,
    #[serde(default)]
    pub cache_dir: String,
    #[serde(default)]
    pub auto_delete_cache_days: i64,
    #[serde(default)]
    pub batch_open_interval_ms: i64,
    #[serde(default)]
    pub perf_guard_enabled: bool,
    #[serde(default)]
    pub max_mem_percent: i64,
    #[serde(default)]
    pub min_free_disk_gb: i64,
    #[serde(default)]
    pub local_api_port: i64,
    #[serde(default)]
    pub local_api_auth_enabled: bool,
    #[serde(default)]
    pub local_api_token: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
