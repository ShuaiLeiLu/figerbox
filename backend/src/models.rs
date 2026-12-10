use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T: Serialize> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msg: Option<String>,
}

impl<T: Serialize> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            msg: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            success: false,
            data: None,
            msg: Some(msg.into()),
        }
    }
}

impl ApiResponse<Value> {
    pub fn ok_empty() -> Self {
        Self {
            success: true,
            data: Some(Value::Null),
            msg: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub group_name: String,
    pub sort_num: i64,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub profile_count: i64,
    pub created_time: String,
    pub updated_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// http | https | socks5 | ssh
    #[serde(default = "default_proxy_type")]
    pub proxy_type: String,
    pub host: String,
    pub port: i64,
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
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub languages: String,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    /// 0=unchecked, 1=ok, 2=failed
    #[serde(default)]
    pub status: i64,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub bound_count: i64,
    #[serde(default)]
    pub checked_time: String,
    #[serde(default)]
    pub created_time: String,
    #[serde(default = "default_true_bool")]
    pub is_public: bool,
    #[serde(default)]
    pub allow_member_edit: bool,
    #[serde(default)]
    pub tags: String,
}

fn default_proxy_type() -> String {
    "socks5".to_string()
}

pub use crate::proxy::geo::IpGeoResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserFingerPrint {
    #[serde(default = "default_core_product")]
    pub core_product: String,
    #[serde(default = "default_core_version")]
    pub core_version: String,
    /// PC | Android | IOS
    #[serde(default = "default_ostype")]
    pub ostype: String,
    /// Win32 | MacIntel | Linux x86_64
    #[serde(default = "default_os")]
    pub os: String,
    /// Windows | macOS | Linux
    #[serde(default = "default_os_name")]
    pub os_name: String,
    #[serde(default = "default_os_version")]
    pub os_version: String,
    #[serde(default = "default_platform_version")]
    pub platform_version: String,
    #[serde(default = "default_brand")]
    pub brand: String,
    #[serde(default = "default_brand_version")]
    pub brand_version: String,
    #[serde(default = "default_architecture")]
    pub architecture: String,
    #[serde(default = "default_bitness")]
    pub bitness: i64,
    #[serde(default)]
    pub user_agent: String,
    /// Deterministic C++ fingerprint seed passed to --fingerprint=<seed>
    #[serde(default = "default_seed")]
    pub seed: u32,
    #[serde(default = "default_true")]
    pub is_ip_create_time_zone: bool,
    #[serde(default)]
    pub time_zone: String,
    /// "0"=replace/proxy, "2"=disabled, "3"=disable_non_proxied_udp
    #[serde(default = "default_webrtc")]
    pub web_rtc: String,
    #[serde(default)]
    pub ignore_https_errors: bool,
    /// "0"=ask, "1"=allow, "2"=block
    #[serde(default = "default_position")]
    pub position: String,
    #[serde(default = "default_true")]
    pub is_ip_create_position: bool,
    #[serde(default)]
    pub lat: String,
    #[serde(default)]
    pub lng: String,
    #[serde(default = "default_precision")]
    pub precision_data: String,
    #[serde(default = "default_true")]
    pub is_ip_create_language: bool,
    #[serde(default = "default_languages")]
    pub languages: String,
    #[serde(default)]
    pub is_ip_create_display_language: bool,
    #[serde(default = "default_display_lang")]
    pub display_languages: String,
    #[serde(default = "default_open_width")]
    pub open_width: i64,
    #[serde(default = "default_open_height")]
    pub open_height: i64,
    /// "0"=follow system, "1"=custom
    #[serde(default = "default_zero_str")]
    pub resolution_type: String,
    #[serde(default = "default_resolution")]
    pub resolution: String,
    #[serde(default = "default_dpr")]
    pub device_pixel_ratio: f64,
    /// "0"=noise/spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub font_type: String,
    /// "0"=noise/spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub canvas: String,
    /// "0"=noise/spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub web_gl: String,
    /// "0"=noise/spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub audio_context: String,
    #[serde(default = "default_true")]
    pub client_rect_noise_enabled: bool,
    #[serde(default = "default_hw_concurrency")]
    pub hardware_concurrency: String,
    #[serde(default = "default_device_memory")]
    pub device_memory: String,
    #[serde(default = "default_zero_str")]
    pub do_not_track: String,
    #[serde(default = "default_color_depth")]
    pub color_depth: String,
    #[serde(default)]
    pub disable_gpu: bool,
    #[serde(default)]
    pub mute_audio: bool,
    #[serde(default)]
    pub disable_notifications: bool,
    #[serde(default)]
    pub abort_image: bool,
    #[serde(default)]
    pub abort_image_max_size: i64,
    #[serde(default)]
    pub abort_media: bool,
    #[serde(default)]
    pub disable_translate_popup: bool,
    #[serde(default)]
    pub credentials_enable_service: bool,
    #[serde(default)]
    pub disable_clipboard: bool,
    #[serde(default)]
    pub memory_saver: bool,
    #[serde(default)]
    pub enable_background_mode: bool,
    #[serde(default)]
    pub clear_cookies_before_launch: bool,
    #[serde(default)]
    pub clear_histories_before_launch: bool,
    #[serde(default)]
    pub random_fingerprint_on_launch: bool,
    // Step 8: Advanced Fingerprint 1:1 BitBrowser fields
    #[serde(default = "default_zero_str")]
    pub webgl_meta_mode: String, // "0"=random/default, "1"=custom
    #[serde(default)]
    pub webgl_vendor: String,
    #[serde(default)]
    pub webgl_renderer: String,
    #[serde(default = "default_zero_str")]
    pub media_device: String, // "0"=spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub speech_voices: String, // "0"=spoof, "1"=real
    #[serde(default = "default_zero_str")]
    pub device_info_mode: String, // "0"=spoof, "1"=real
    #[serde(default)]
    pub computer_name: String,
    #[serde(default)]
    pub mac_address: String,
    #[serde(default = "default_true")]
    pub port_scan_protect: bool,
    #[serde(default)]
    pub port_scan_whitelist: String,
    #[serde(default)]
    pub ssl_disable_features: String,
    #[serde(default)]
    pub custom_fonts: String,
    #[serde(default)]
    pub custom_plugins: String,
    #[serde(default)]
    pub launch_args: String,
}

fn default_core_product() -> String { "chrome".into() }
fn default_core_version() -> String { "148".into() }
fn default_ostype() -> String { "PC".into() }
fn default_os() -> String { "Win32".into() }
fn default_os_name() -> String { "Windows".into() }
fn default_os_version() -> String { "11".into() }
fn default_platform_version() -> String { "15.0.0".into() }
fn default_brand() -> String { "Chrome".into() }
fn default_brand_version() -> String { "148.0.7778.215".into() }
fn default_architecture() -> String { "x86".into() }
fn default_bitness() -> i64 { 64 }
fn default_seed() -> u32 { rand::random::<u32>() % 899_999_999 + 100_000_000 }
fn default_true() -> bool { true }
fn default_webrtc() -> String { "3".into() }
fn default_position() -> String { "1".into() }
fn default_precision() -> String { "100".into() }
fn default_languages() -> String { "en-US,en".into() }
fn default_display_lang() -> String { "zh-CN".into() }
fn default_open_width() -> i64 { 1920 }
fn default_open_height() -> i64 { 1080 }
fn default_zero_str() -> String { "0".into() }
fn default_resolution() -> String { "1920x1080".into() }
fn default_dpr() -> f64 { 1.0 }
fn default_hw_concurrency() -> String { "8".into() }
fn default_device_memory() -> String { "8".into() }
fn default_color_depth() -> String { "24".into() }

impl Default for BrowserFingerPrint {
    fn default() -> Self {
        Self {
            core_product: default_core_product(),
            core_version: default_core_version(),
            ostype: default_ostype(),
            os: default_os(),
            os_name: default_os_name(),
            os_version: default_os_version(),
            platform_version: default_platform_version(),
            brand: default_brand(),
            brand_version: default_brand_version(),
            architecture: default_architecture(),
            bitness: default_bitness(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36".into(),
            seed: default_seed(),
            is_ip_create_time_zone: true,
            time_zone: String::new(),
            web_rtc: default_webrtc(),
            ignore_https_errors: false,
            position: default_position(),
            is_ip_create_position: true,
            lat: String::new(),
            lng: String::new(),
            precision_data: default_precision(),
            is_ip_create_language: true,
            languages: default_languages(),
            is_ip_create_display_language: false,
            display_languages: default_display_lang(),
            open_width: default_open_width(),
            open_height: default_open_height(),
            resolution_type: default_zero_str(),
            resolution: default_resolution(),
            device_pixel_ratio: default_dpr(),
            font_type: default_zero_str(),
            canvas: default_zero_str(),
            web_gl: default_zero_str(),
            audio_context: default_zero_str(),
            client_rect_noise_enabled: true,
            hardware_concurrency: default_hw_concurrency(),
            device_memory: default_device_memory(),
            do_not_track: default_zero_str(),
            color_depth: default_color_depth(),
            disable_gpu: false,
            mute_audio: false,
            disable_notifications: false,
            abort_image: false,
            abort_image_max_size: 10,
            abort_media: false,
            disable_translate_popup: false,
            credentials_enable_service: false,
            disable_clipboard: false,
            memory_saver: false,
            enable_background_mode: false,
            clear_cookies_before_launch: false,
            clear_histories_before_launch: false,
            random_fingerprint_on_launch: false,
            webgl_meta_mode: default_zero_str(),
            webgl_vendor: String::new(),
            webgl_renderer: String::new(),
            media_device: default_zero_str(),
            speech_voices: default_zero_str(),
            device_info_mode: default_zero_str(),
            computer_name: String::new(),
            mac_address: String::new(),
            port_scan_protect: true,
            port_scan_whitelist: String::new(),
            ssl_disable_features: String::new(),
            custom_fonts: String::new(),
            custom_plugins: String::new(),
            launch_args: String::new(),
        }
    }
}

impl BrowserFingerPrint {
    pub(crate) fn ordinary_window() -> Self {
        Self {
            canvas: "1".into(),
            web_gl: "1".into(),
            audio_context: "1".into(),
            font_type: "1".into(),
            media_device: "1".into(),
            speech_voices: "1".into(),
            client_rect_noise_enabled: false,
            ..Self::default()
        }
    }

    pub(crate) fn ordinary_preferences(&self) -> Value {
        let mut values = serde_json::json!({
            "openWidth": self.open_width,
            "openHeight": self.open_height,
            "muteAudio": self.mute_audio,
            "disableGpu": self.disable_gpu,
            "disableNotifications": self.disable_notifications,
            "abortImage": self.abort_image,
            "abortImageMaxSize": self.abort_image_max_size,
            "abortMedia": self.abort_media,
            "disableTranslatePopup": self.disable_translate_popup,
            "credentialsEnableService": self.credentials_enable_service,
            "disableClipboard": self.disable_clipboard,
            "memorySaver": self.memory_saver,
            "enableBackgroundMode": self.enable_background_mode,
            "clearCookiesBeforeLaunch": self.clear_cookies_before_launch,
            "clearHistoriesBeforeLaunch": self.clear_histories_before_launch,
            "position": self.position,
            "doNotTrack": self.do_not_track,
        });
        let core = self.core_version.trim();
        if core.len() <= 3 && !core.is_empty() && core.bytes().all(|byte| byte.is_ascii_digit()) {
            values["coreVersion"] = core.into();
        }
        if self.launch_args.split(',').map(str::trim).filter(|arg| !arg.is_empty())
            .all(|arg| crate::native_launch::WindowFlag::try_from(arg.to_owned()).is_ok())
        {
            values["launchArgs"] = self.launch_args.clone().into();
        }
        values
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub tags: String,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub fa_secret_key: String,
    #[serde(default = "default_true_bool")]
    pub allow_multi_open: bool,
    #[serde(default)]
    pub cookie: String,
    #[serde(default)]
    pub url: String,
    /// 2=custom/direct, 3=proxy pool
    #[serde(default = "default_proxy_method")]
    pub proxy_method: i64,
    #[serde(default)]
    pub proxy_id: String,
    /// noproxy | http | https | socks5 | ssh
    #[serde(default = "default_noproxy")]
    pub proxy_type: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: i64,
    #[serde(default)]
    pub proxy_user_name: String,
    #[serde(default)]
    pub proxy_password: String,
    #[serde(default)]
    pub enable_socks5_udp: bool,
    #[serde(default)]
    pub last_ip: String,
    #[serde(default)]
    pub last_country: String,
    #[serde(default)]
    pub last_country_code: String,
    #[serde(default)]
    pub stop_while_net_error: bool,
    #[serde(default)]
    pub stop_while_ip_change: bool,
    #[serde(default)]
    pub stop_while_country_change: bool,
    #[serde(default)]
    pub clear_cache_files_before_launch: bool,
    #[serde(default)]
    pub browser_finger_print: BrowserFingerPrint,
    #[serde(default)]
    pub status: i64, // runtime: 0=closed, 1=opened, 2=opening
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub last_open_time: String,
    #[serde(default)]
    pub owner_id: String,
    #[serde(default)]
    pub owner_name: String,
    #[serde(default)]
    pub is_shared: bool,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub sort_num: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTag {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub color: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieBackupItem {
    pub id: String,
    pub profile_id: String,
    pub cookies_json: String,
    pub created_by: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTodo {
    pub id: String,
    pub team_id: String,
    pub browser_id: String,
    pub browser_name: String,
    pub browser_seq: i64,
    pub title: String,
    pub description: String,
    pub priority: String,
    pub status: String,
    pub created_by: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub team_id: String,
    pub role_name: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub user_count: i64,
    #[serde(default)]
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub team_id: String,
    pub username: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub tel: String,
    /// 1=主账号(Owner), 2=管理员(Admin), 3=经理(Manager), 4=成员(Member)
    #[serde(default = "default_member_type")]
    pub user_type: i64,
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
    /// 1=enabled, 0=disabled
    #[serde(default = "default_status_active")]
    pub status: i64,
    #[serde(default)]
    pub profile_count: i64,
    #[serde(default)]
    pub max_browsers: i64,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub last_login_time: String,
}

fn default_member_type() -> i64 { 4 }
fn default_status_active() -> i64 { 1 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileShareItem {
    pub id: String,
    pub profile_id: String,
    pub shared_with_user_id: String,
    pub shared_with_username: String,
    pub shared_with_name: String,
    pub remark: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecycledProfile {
    pub id: String,
    pub seq: i64,
    pub group_id: String,
    pub group_name: String,
    pub name: String,
    pub remark: String,
    pub owner_id: String,
    pub owner_name: String,
    pub deleted_by: String,
    pub deleted_by_name: String,
    pub deleted_time: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationLogItem {
    pub id: i64,
    pub team_id: String,
    pub user_id: String,
    pub username: String,
    /// "action" | "login"
    pub log_kind: String,
    /// "browsers" | "groups" | "proxies" | "extensions" | "users" | "roles" | "setting" | "app"
    pub category: String,
    pub action: String,
    pub target_id: String,
    pub content: String,
    pub ip_addr: String,
    pub created_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionItem {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub icon_data: String,
    /// "local" | "store"
    pub source_type: String,
    pub store_url: String,
    pub chrome_ext_id: String,
    pub local_path: String,
    pub has_package: bool,
    pub enabled: bool,
    /// "all" | "selected"
    pub scope: String,
    /// 0=browser default, 1=always pin, 2=never pin
    pub pin_mode: i64,
    pub target_browser_ids: Vec<String>,
    pub target_group_ids: Vec<String>,
    pub uploader_id: String,
    pub uploader_name: String,
    pub created_time: String,
    pub updated_time: String,
}

fn default_proxy_method() -> i64 { 2 }
fn default_noproxy() -> String { "noproxy".into() }
fn default_true_bool() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBoundsRecord {
    pub profile_id: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub total_profiles: i64,
    pub total_opens: i64,
    pub today_opens: i64,
    pub opened_count: i64,
    pub total_groups: i64,
    pub total_proxies: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SseMessage {
    pub event: String,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelStatus {
    pub ready: bool,
    pub version: String,
    pub executable_path: String,
    pub downloading: bool,
    pub download_percent: f64,
    pub download_message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub cache_dir: String,
    pub kernel_path: String,
    pub batch_open_interval_ms: u64,
    pub perf_guard_enabled: bool,
    pub max_mem_percent: u32,
    pub min_free_disk_gb: f64,
    pub server_port: u16,
}

// ==================== FEEDBACK & GITHUB ISSUE SYNC ====================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackEnvInfo {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub os_release: String,
    #[serde(default)]
    pub kernel_version: String,
    #[serde(default)]
    pub active_tab: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackAttachment {
    pub id: String,
    pub feedback_id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub access_token: String,
    pub created_time: String,
}

#[derive(Debug, Clone)]
pub struct FeedbackAttachmentStored {
    pub meta: FeedbackAttachment,
    pub user_id: String,
    pub storage_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackRecord {
    pub id: String,
    pub team_id: String,
    pub user_id: String,
    pub username: String,
    pub role_name: String,
    /// "bug" | "feature"
    pub kind: String,
    /// "browser" | "fingerprint" | "proxy" | "synchronizer" | "rpa" | "extensions" | "team" | "other"
    pub module: String,
    /// "normal" | "major" | "blocker"
    pub severity: String,
    pub title: String,
    pub description: String,
    /// Stored internally only; never included in GitHub Issue bodies.
    pub contact: String,
    pub env: FeedbackEnvInfo,
    #[serde(default)]
    pub attachments: Vec<FeedbackAttachment>,
    /// "pending" | "synced" | "failed" | "disabled"
    pub sync_status: String,
    pub github_repo: String,
    pub github_issue_number: i64,
    pub github_issue_url: String,
    /// "" | "open" | "closed"
    pub github_issue_state: String,
    pub sync_error: String,
    pub retry_count: i64,
    pub last_sync_time: String,
    pub created_time: String,
    pub updated_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackGithubConfig {
    #[serde(default = "default_true_bool")]
    pub enabled: bool,
    #[serde(default = "default_github_repo")]
    pub repo: String,
    #[serde(default = "default_github_api_base")]
    pub api_base: String,
    #[serde(default)]
    pub proxy_url: String,
    #[serde(default)]
    pub public_base_url: String,
    #[serde(default = "default_true_bool")]
    pub expose_issue_url: bool,
}

fn default_github_repo() -> String {
    "ShuaiLeiLu/figerbox".to_string()
}

fn default_github_api_base() -> String {
    "https://api.github.com".to_string()
}

fn default_public_base_url() -> String {
    "https://47.102.96.126/fingerbox".to_string()
}

impl Default for FeedbackGithubConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            repo: default_github_repo(),
            api_base: default_github_api_base(),
            proxy_url: String::new(),
            public_base_url: default_public_base_url(),
            expose_issue_url: true,
        }
    }
}
