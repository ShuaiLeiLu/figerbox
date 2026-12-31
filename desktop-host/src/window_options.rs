use crate::profile_bookmarks::Bookmark;
use serde_json::{json, Value};
use std::{ffi::OsString, io, path::{Path, PathBuf}, process::Command};

pub const MANUAL_TAB_ENV: &str = "FINGERBOX_MANUAL_TABS";

pub fn user_page_url(raw: &str) -> Option<reqwest::Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return None;
    }
    let absolute = raw.split_once("://")
        .is_some_and(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let url = if absolute {
        reqwest::Url::parse(raw)
    } else {
        reqwest::Url::parse(&format!("https://{raw}"))
    }.ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host().is_some()
        && url.username().is_empty() && url.password().is_none()
        && !url.as_str().contains(['"', '\\', '\0'])).then_some(url)
}

pub fn validate_startup_urls(urls: &[reqwest::Url]) -> io::Result<()> {
    for url in urls {
        let allowed = url.as_str() == "about:blank"
            || (matches!(url.scheme(), "http" | "https") && url.host().is_some())
            || (url.scheme() == "file" && url.path().ends_with(".html"));
        if !allowed {
            return Err(io::Error::other("启动网址须为 HTTP、HTTPS、about:blank 或本机工作台页面"));
        }
    }
    Ok(())
}

#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowOptions {
    position: Option<[i32; 2]>,
    size: Option<[i32; 2]>,
    mute_audio: bool,
    disable_gpu: bool,
    block_images: bool,
    restrict_autoplay: bool,
    pub bookmarks: Vec<Bookmark>,
    pub replace_bookmarks: bool,
    pub preferences: Option<BrowserPreferences>,
    pub proxy: Option<crate::native_launch::NativeProxy>,
    #[serde(skip)]
    pub proxy_relay_url: Option<String>,
    pub flags: Vec<crate::native_launch::WindowFlag>,
    #[serde(skip)]
    pub extension_paths: Vec<PathBuf>,
    #[serde(skip)]
    pub manual_tab_env: Option<String>,
    #[serde(skip)]
    pub pin_extensions: Vec<String>,
    #[serde(skip)]
    pub unpin_extensions: Vec<String>,
    #[serde(skip)]
    pub fingerprint_args: Vec<String>,
    #[serde(skip)]
    pub proxy_bypass_list: Option<String>,
    #[serde(skip)]
    pub debug_port: Option<u16>,
    /// Skip loading built-in MV3 helper extensions (`AutoFillExt` / `BookmarkNewTabExt`)
    /// for maximum zero-extension stealth on high-sensitivity targets.
    pub disable_builtin_extensions: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPreferences {
    disable_notifications: bool,
    disable_clipboard: bool,
    disable_translate_popup: bool,
    memory_saver: bool,
    disable_password_prompt: Option<bool>,
    background_mode: Option<bool>,
    block_geolocation: Option<bool>,
    geolocation_setting: Option<i32>,
    do_not_track: Option<bool>,
}

impl WindowOptions {
    pub fn window_size(&self) -> Option<[i32; 2]> {
        self.size
            .map(|[width, height]| [width.max(400), height.max(300)])
    }

    pub fn window_position(&self) -> Option<[i32; 2]> {
        self.position
    }

    pub fn starts_maximized_or_fullscreen(&self) -> bool {
        self.flags.iter().any(|flag| {
            let arg = AsRef::<std::ffi::OsStr>::as_ref(flag);
            arg == "--start-maximized" || arg == "--start-fullscreen"
        })
    }

    pub fn has_preference_updates(&self) -> bool {
        self.has_preference_updates_with_bookmark_bar(None)
    }

    pub fn has_preference_updates_with_bookmark_bar(&self, show_bookmark_bar: Option<bool>) -> bool {
        self.preferences.is_some()
            || self.size.is_some()
            || !self.pin_extensions.is_empty()
            || !self.unpin_extensions.is_empty()
            || show_bookmark_bar.is_some()
    }

    pub fn update_preferences(&self, existing: Option<&[u8]>) -> io::Result<Option<Value>> {
        self.update_preferences_with_bookmark_bar(existing, None)
    }

    pub fn update_preferences_with_bookmark_bar(
        &self,
        existing: Option<&[u8]>,
        show_bookmark_bar: Option<bool>,
    ) -> io::Result<Option<Value>> {
        if !self.has_preference_updates_with_bookmark_bar(show_bookmark_bar) {
            return Ok(None);
        }
        let mut prefs: Value = match existing {
            Some(bytes) => serde_json::from_slice(bytes)
                .map_err(|_| io::Error::other("窗口 Preferences 文件格式异常，请检查原资料后重试"))?,
            None => json!({}),
        };
        let existing_placement = prefs
            .get("browser")
            .and_then(|browser| browser.get("window_placement"))
            .map(|placement| {
                let left = placement
                    .get("left")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .unwrap_or(0);
                let top = placement
                    .get("top")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .unwrap_or(0);
                [left, top]
            });
        // Only replace individual leaves. Preserve other Chromium settings and
        // reject malformed parents rather than replacing an entire subtree.
        let mut changed = false;
        let mut set = |keys: &[&str], value: Value| -> io::Result<()> {
            let mut node = &mut prefs;
            for key in keys {
                let object = node.as_object_mut().ok_or_else(|| io::Error::other("窗口 Preferences 字段类型异常"))?;
                node = object.entry(*key).or_insert_with(|| json!({}));
            }
            if *node != value {
                *node = value;
                changed = true;
            }
            Ok(())
        };
        if let Some(preferences) = &self.preferences {
            set(&["performance_tuning", "high_efficiency_mode", "state"], json!(i32::from(preferences.memory_saver)))?;
            if preferences.disable_translate_popup {
                set(&["translate", "enabled"], json!(false))?;
                set(&["translate_ignored_count_for_language", "en"], json!(2))?;
            }
            for (blocked, name) in [(preferences.disable_notifications, "notifications"), (preferences.disable_clipboard, "clipboard")] {
                if blocked {
                    set(&["profile", "default_content_setting_values", name], json!(2))?;
                }
            }
            if let Some(disabled) = preferences.disable_password_prompt {
                set(&["credentials_enable_service"], json!(!disabled))?;
            }
            if let Some(enabled) = preferences.background_mode {
                set(&["background_mode", "enabled"], json!(enabled))?;
            }
            if let Some(setting) = preferences.geolocation_setting {
                set(&["profile", "default_content_setting_values", "geolocation"], json!(setting))?;
            } else if let Some(blocked) = preferences.block_geolocation {
                let content_setting = if blocked { 2 } else { 3 };
                set(&["profile", "default_content_setting_values", "geolocation"], json!(content_setting))?;
            }
            if let Some(enabled) = preferences.do_not_track {
                set(&["enable_do_not_track"], json!(enabled))?;
            }
        }
        if let Some(show) = show_bookmark_bar {
            set(&["bookmark_bar", "show_on_all_tabs"], json!(show))?;
        }
        if !self.starts_maximized_or_fullscreen() {
            if let Some([width, height]) = self.window_size() {
                if let Some([left, top]) = self.position.or(existing_placement) {
                    set(&["browser", "window_placement", "left"], json!(left))?;
                    set(&["browser", "window_placement", "top"], json!(top))?;
                    set(
                        &["browser", "window_placement", "right"],
                        json!(left.saturating_add(width)),
                    )?;
                    set(
                        &["browser", "window_placement", "bottom"],
                        json!(top.saturating_add(height)),
                    )?;
                    set(&["browser", "window_placement", "maximized"], json!(false))?;
                }
            }
        }
        if !self.pin_extensions.is_empty() || !self.unpin_extensions.is_empty() {
            let extensions = prefs.as_object_mut()
                .ok_or_else(|| io::Error::other("窗口 Preferences 字段类型异常"))?
                .entry("extensions").or_insert_with(|| json!({}));
            let pinned = extensions.as_object_mut()
                .ok_or_else(|| io::Error::other("窗口扩展偏好字段类型异常"))?
                .entry("pinned_extensions").or_insert_with(|| json!([]));
            let list = pinned.as_array_mut().ok_or_else(|| io::Error::other("窗口扩展固定列表格式异常"))?;
            let before = list.len();
            list.retain(|item| item.as_str().is_none_or(|id| !self.unpin_extensions.iter().any(|entry| entry == id)));
            changed |= list.len() != before;
            for id in &self.pin_extensions {
                if !list.iter().any(|item| item.as_str() == Some(id.as_str())) {
                    list.push(json!(id));
                    changed = true;
                }
            }
        }
        Ok(changed.then_some(prefs))
    }
}

impl WindowOptions {
    pub fn command(&self, kernel: &Path, dir: &Path, urls: &[reqwest::Url]) -> Command {
        let mut data_arg = OsString::from("--user-data-dir=");
        data_arg.push(dir);
        let mut command = Command::new(kernel);
        if let Some(connection) = &self.manual_tab_env {
            command.env(MANUAL_TAB_ENV, connection);
        } else {
            command.env_remove(MANUAL_TAB_ENV);
        }
        command.arg(data_arg).args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--password-store=basic",
            "--metrics-recording-only",
            "--no-service-autorun",
        ]);
        if let Some(port) = self.debug_port {
            command.arg(format!("--remote-debugging-port={port}"));
        }
        if let Some([left, top]) = self.position {
            command.arg(format!("--window-position={left},{top}"));
        }
        if let Some([width, height]) = self.window_size() {
            command.arg(format!("--window-size={width},{height}"));
        }
        if self.mute_audio {
            command.arg("--mute-audio");
        }
        if self.disable_gpu {
            command.arg("--disable-gpu");
        }
        let has_proxy = if let Some(url) = &self.proxy_relay_url {
            command.arg(format!("--proxy-server={url}"));
            true
        } else if let Some(proxy) = &self.proxy {
            command.arg(format!("--proxy-server={proxy}"));
            true
        } else {
            false
        };
        if has_proxy {
            let bypass = self
                .proxy_bypass_list
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("localhost;127.0.0.1;[::1];*.localhost");
            command.arg(format!("--proxy-bypass-list={bypass}"));
        }
        command.args(&self.fingerprint_args);
        command.args(&self.flags);
        // Memory & disk cache guardrails for dense multi-window sessions (skipped if user overrode)
        let has_cache_flag = self.flags.iter().any(|f| {
            let s = AsRef::<std::ffi::OsStr>::as_ref(f).to_string_lossy();
            s.starts_with("--disk-cache-size=")
        });
        if !has_cache_flag {
            command.arg("--disk-cache-size=67108864"); // 64 MiB per-profile disk cache cap
        }
        command.arg("--disable-background-networking");
        command.arg("--disable-component-update");
        if !self.extension_paths.is_empty() {
            let mut argument = OsString::from("--load-extension=");
            for (index, path) in self.extension_paths.iter().enumerate() {
                if index > 0 {
                    argument.push(",");
                }
                argument.push(path);
            }
            command.arg(argument);
        }
        if self.block_images {
            command.arg("--blink-settings=imagesEnabled=false");
        }
        if self.restrict_autoplay {
            command.arg("--autoplay-policy=document-user-activation-required");
        }
        if urls.is_empty() {
            command.arg("about:blank");
        } else {
            for url in urls {
                command.arg(url.as_str());
            }
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_preferences_syncs_existing_window_placement_and_unmaximizes() {
        let options: WindowOptions = serde_json::from_value(json!({
            "size": [1440, 900]
        }))
        .unwrap();
        let existing = br#"{
            "browser": {
                "window_placement": {
                    "left": 120,
                    "top": 80,
                    "right": 920,
                    "bottom": 680,
                    "maximized": true,
                    "work_area_right": 1920
                }
            }
        }"#;

        let updated = options
            .update_preferences(Some(existing))
            .unwrap()
            .expect("placement should be updated");
        let placement = &updated["browser"]["window_placement"];
        assert_eq!(placement["left"], 120);
        assert_eq!(placement["top"], 80);
        assert_eq!(placement["right"], 1560);
        assert_eq!(placement["bottom"], 980);
        assert_eq!(placement["maximized"], false);
        assert_eq!(placement["work_area_right"], 1920);
    }

    #[test]
    fn update_preferences_uses_explicit_position_and_clamps_minimum_size() {
        let options: WindowOptions = serde_json::from_value(json!({
            "position": [50, 40],
            "size": [200, 100]
        }))
        .unwrap();

        let updated = options
            .update_preferences(None)
            .unwrap()
            .expect("explicit position + size should populate window_placement");
        let placement = &updated["browser"]["window_placement"];
        assert_eq!(placement["left"], 50);
        assert_eq!(placement["top"], 40);
        assert_eq!(placement["right"], 450);
        assert_eq!(placement["bottom"], 340);
        assert_eq!(placement["maximized"], false);
    }

    #[test]
    fn update_preferences_leaves_fresh_profile_position_unset_when_no_position() {
        let options: WindowOptions = serde_json::from_value(json!({
            "size": [1920, 1080]
        }))
        .unwrap();

        assert!(options.update_preferences(None).unwrap().is_none());
    }

    #[test]
    fn update_preferences_controls_bookmark_bar_visibility() {
        let options = WindowOptions::default();
        let hidden = options
            .update_preferences_with_bookmark_bar(None, Some(false))
            .unwrap()
            .expect("should set show_on_all_tabs=false");
        assert_eq!(hidden["bookmark_bar"]["show_on_all_tabs"], false);

        let raw = serde_json::to_vec(&hidden).unwrap();
        let shown = options
            .update_preferences_with_bookmark_bar(Some(&raw), Some(true))
            .unwrap()
            .expect("should set show_on_all_tabs=true");
        assert_eq!(shown["bookmark_bar"]["show_on_all_tabs"], true);
    }
}
