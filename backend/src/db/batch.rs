use super::{now_str, postgres_db::numbered_parameters, Database};
use crate::fingerprint::{generate_coherent_fingerprint, NoiseMode};
use crate::models::{BrowserFingerPrint, BrowserProfile, CookieBackupItem, UserAccount, WindowTag};
use anyhow::{anyhow, Result};
use postgres::{types::ToSql, Row, Transaction};
use rand::seq::SliceRandom;
use serde_json::{json, Value};
use std::fmt;
use url::Url;
use uuid::Uuid;

#[derive(Debug)]
pub(crate) enum OrdinaryCloneError {
    Inaccessible,
    GroupChanged,
    Quota,
    Proxy,
}

impl fmt::Display for OrdinaryCloneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Inaccessible => "原窗口不存在或无权克隆",
            Self::GroupChanged => "原窗口分组已变更，请刷新后重试",
            Self::Quota => "已超出可创建浏览器窗口额度",
            Self::Proxy => "原窗口的代理无法用于普通克隆，请先配置可用的代理",
        })
    }
}

impl std::error::Error for OrdinaryCloneError {}

fn clone_web_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw == "about:blank" {
        return Some(raw.to_owned());
    }
    if raw.is_empty()
        || raw.len() > 4096
        || raw.contains(['"', '\\'])
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let absolute = raw
        .split_once("://")
        .filter(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let authority = absolute
        .map_or(raw, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let mut url = if absolute.is_some() {
        Url::parse(raw)
    } else {
        Url::parse(&format!("https://{raw}"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // Historical startup URLs can carry sign-in material in query/fragment values.
    url.set_query(None);
    url.set_fragment(None);
    let safe = url.to_string().replace(',', "%2C");
    (safe.len() <= 4096).then_some(safe)
}

fn clone_startup_urls(raw: &str) -> Vec<String> {
    if raw
        .trim_start()
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"))
    {
        return Vec::new();
    }
    let mut urls = Vec::new();
    let mut bytes = 0;
    for url in raw.split([',', '\r', '\n']).filter_map(clone_web_address) {
        if urls.len() == 32 || bytes + url.len() + 1 > 16 * 1024 {
            break;
        }
        if !urls.contains(&url) {
            bytes += url.len() + 1;
            urls.push(url);
        }
    }
    urls
}

fn clone_platform(raw: &str) -> String {
    let has_scheme = raw.contains("://")
        || raw.split_once(':').is_some_and(|(scheme, _)| {
            ["about", "chrome", "data", "file", "javascript", "blob"]
                .iter()
                .any(|candidate| scheme.trim().eq_ignore_ascii_case(candidate))
        });
    if has_scheme || !crate::fingerprint::native_startup_urls(raw, "").is_empty() {
        clone_web_address(raw).unwrap_or_default()
    } else {
        raw.to_owned()
    }
}

fn clone_window_options(raw: &str) -> BrowserFingerPrint {
    // Copy only ordinary window preferences into the native defaults.
    let mut options = BrowserFingerPrint::ordinary_window();
    if let Ok(old) = serde_json::from_str::<BrowserFingerPrint>(raw) {
        options.open_width = old.open_width;
        options.open_height = old.open_height;
        options.disable_gpu = old.disable_gpu;
        options.mute_audio = old.mute_audio;
        options.disable_notifications = old.disable_notifications;
        options.abort_image = old.abort_image && old.abort_image_max_size <= 0;
        options.abort_media = old.abort_media;
        options.disable_translate_popup = old.disable_translate_popup;
        options.credentials_enable_service = old.credentials_enable_service;
        options.disable_clipboard = old.disable_clipboard;
        options.memory_saver = old.memory_saver;
        options.enable_background_mode = old.enable_background_mode;
        options.clear_cookies_before_launch = old.clear_cookies_before_launch;
        options.clear_histories_before_launch = old.clear_histories_before_launch;
        if matches!(old.position.as_str(), "0" | "1" | "2") {
            options.position = old.position;
        }
        if matches!(old.do_not_track.as_str(), "0" | "1" | "2") {
            options.do_not_track = old.do_not_track;
        }
    }
    options
}

struct CloneProxy {
    method: i64,
    id: String,
    kind: String,
    host: String,
    port: i64,
}

#[derive(serde::Deserialize, Default)]
struct CloneProfileMetadata {
    #[serde(default)]
    tags: String,
}

impl CloneProxy {
    fn from_source(tx: &mut Transaction<'_>, actor: &UserAccount, source: &Row) -> Result<Self> {
        let method: i64 = source.try_get("proxy_method")?;
        let mut id: String = source.try_get("proxy_id")?;
        let (kind, host, port): (String, String, i64) = if method == 3 && !id.trim().is_empty() {
            // Copy an allowed pool reference and its public endpoint only. The
            // normal launch path resolves and authorizes the live binding again.
            let pool = tx
                .query_opt(
                    "SELECT lower(proxy_type), host, port FROM proxies
                     WHERE id=$1 AND team_id=$2 AND ($3::bigint <= 2 OR is_public=1)",
                    &[&id, &actor.team_id, &actor.user_type],
                )?
                .ok_or(OrdinaryCloneError::Proxy)?;
            (pool.try_get(0)?, pool.try_get(1)?, pool.try_get(2)?)
        } else if method == 3 {
            return Ok(Self {
                method: 2,
                id: String::new(),
                kind: "noproxy".into(),
                host: String::new(),
                port: 0,
            });
        } else if method == 2 {
            id.clear();
            let kind: String = source.try_get("proxy_type")?;
            if matches!(kind.as_str(), "" | "noproxy") {
                return Ok(Self {
                    method,
                    id,
                    kind: "noproxy".into(),
                    host: String::new(),
                    port: 0,
                });
            }
            if source.try_get::<_, bool>("fixed_proxy_auth")? {
                return Err(OrdinaryCloneError::Proxy.into());
            }
            (kind, source.try_get("host")?, source.try_get("port")?)
        } else {
            return Err(OrdinaryCloneError::Proxy.into());
        };
        if !matches!(kind.as_str(), "http" | "https" | "socks5" | "ssh")
            || crate::native_launch::Host::try_from(host.clone()).is_err()
            || !(1..=65535).contains(&port)
        {
            return Err(OrdinaryCloneError::Proxy.into());
        }
        Ok(Self {
            method,
            id,
            kind,
            host,
            port,
        })
    }
}

impl Database {
    pub(super) fn init_batch_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS window_tags (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                name TEXT NOT NULL,
                color TEXT NOT NULL DEFAULT '#2563eb',
                created_time TEXT NOT NULL,
                UNIQUE(team_id, name)
            );

            CREATE TABLE IF NOT EXISTS cookie_backups (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                cookies_json TEXT NOT NULL DEFAULT '',
                created_by TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    // ==================== TAGS ====================

    pub fn list_tags(&self, team_id: &str) -> Result<Vec<WindowTag>> {
        let rows = self.conn.query(
            "SELECT id, team_id, name, color, created_time FROM window_tags WHERE team_id = ? ORDER BY created_time ASC",
            &[team_id.into()],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| WindowTag {
                id: r.get_str(0),
                team_id: r.get_str(1),
                name: r.get_str(2),
                color: r.get_str(3),
                created_time: r.get_str(4),
            })
            .collect())
    }

    pub fn add_tag(&self, team_id: &str, name: &str, color: &str) -> Result<WindowTag> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err(anyhow!("请输入标签名称"));
        }
        let col = if color.trim().is_empty() { "#2563eb" } else { color.trim() };
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO window_tags (id, team_id, name, color, created_time) VALUES (?, ?, ?, ?, ?)",
            &[id.clone().into(), team_id.into(), clean.into(), col.into(), now.clone().into()],
        )?;
        Ok(WindowTag {
            id,
            team_id: team_id.to_string(),
            name: clean.to_string(),
            color: col.to_string(),
            created_time: now,
        })
    }

    pub fn delete_tag(&self, team_id: &str, id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM window_tags WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?;
        Ok(())
    }

    // ==================== FAVORITE / SORT / REMARK ====================

    pub fn set_profiles_favorite(&self, user: &UserAccount, ids: &[String], fav: bool) -> Result<usize> {
        let val = if fav { 1i64 } else { 0i64 };
        let mut params = vec![val.into(), serde_json::to_string(ids)?.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let sql = format!("UPDATE profiles p SET is_favorite=?
            WHERE p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb))
              AND p.deleted_at='' AND {scope}");
        Ok(self.conn.execute(&sql, &params)? as usize)
    }

    pub fn batch_update_sort(
        &self,
        user: &UserAccount,
        ids: &[String],
        start_num: i64,
        reverse: bool,
    ) -> Result<usize> {
        let mut count = 0usize;
        let len = ids.len() as i64;
        for (idx, id) in ids.iter().enumerate() {
            if !self.can_edit_profile(user, id)? {
                continue;
            }
            let val = if reverse {
                (start_num + len - 1 - idx as i64).max(0)
            } else {
                start_num + idx as i64
            };
            let n = self.conn.execute(
                "UPDATE profiles SET sort_num = ? WHERE id = ? AND deleted_at = ''",
                &[val.into(), id.clone().into()],
            )?;
            if n > 0 {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn batch_update_remark_mode(
        &self,
        user: &UserAccount,
        ids: &[String],
        remark: &str,
        append: bool,
    ) -> Result<usize> {
        self.update_profile_remarks(user, ids, remark, append, false)
    }

    pub(super) fn update_profile_remarks(
        &self,
        actor: &UserAccount,
        ids: &[String],
        remark: &str,
        append: bool,
        require_all: bool,
    ) -> Result<usize> {
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(actor, &mut params);
        let complete_selection = if require_all {
            "AND (SELECT COUNT(*) FROM allowed) = (SELECT COUNT(*) FROM requested)"
        } else {
            ""
        };
        let value = if append {
            "CASE WHEN p.remark ~ '^[[:space:]]*$' THEN '' ELSE p.remark || chr(10) END || ?::text"
        } else {
            "?"
        };
        let sql = format!("WITH requested AS (
                SELECT DISTINCT jsonb_array_elements_text(?::text::jsonb) AS id
            ), allowed AS (
                SELECT p.id FROM profiles p JOIN requested r ON r.id=p.id
                WHERE p.deleted_at='' AND {scope} ORDER BY p.id FOR UPDATE OF p
            )
            UPDATE profiles p SET remark={value}
            WHERE p.id IN (SELECT id FROM allowed) {complete_selection}");
        params.push(remark.into());
        Ok(self.conn.execute(&sql, &params)? as usize)
    }

    // ==================== BATCH CREATE & CLONE ====================

    #[allow(clippy::too_many_arguments)]
    pub fn batch_create_profiles(
        &self,
        user: &UserAccount,
        count: i64,
        name_prefix: &str,
        group_id: &str,
        os_name: &str,
        platform: &str,
        url: &str,
        remark: &str,
        tags: &str,
        proxy_mode: &str, // "direct" | "specific" | "random_pool" | "random_unbound"
        proxy_id: &str,
        ordinary_window: bool,
    ) -> Result<Vec<BrowserProfile>> {
        if !(1..=1000).contains(&count) {
            return Err(anyhow!("最多一次可批量创建 1 - 1000 个窗口"));
        }
        let use_pool = matches!(proxy_mode, "random_pool" | "random_unbound");
        let use_specific = proxy_mode == "specific";
        if ordinary_window && !use_pool && !use_specific && proxy_mode != "direct" {
            return Err(anyhow!("代理分配方式无效"));
        }
        let mut pool_proxies = if use_specific {
            let pid = proxy_id.trim();
            if pid.is_empty() {
                return Err(anyhow!("请选择要绑定的代理 IP"));
            }
            let Some(px) = self.read_proxy(pid, user)? else {
                return Err(anyhow!("指定的代理不存在或无权使用"));
            };
            vec![px]
        } else if use_pool {
            let (all_p, _) = self.list_proxies_for_user(user, 0, 5000, "", "")?;
            if proxy_mode == "random_unbound" {
                all_p.into_iter().filter(|p| p.bound_count == 0).collect()
            } else {
                all_p
            }
        } else {
            vec![]
        };
        if ordinary_window && use_pool && pool_proxies.is_empty() {
            return Err(anyhow!("没有可绑定的代理，请检查代理池后重试"));
        }

        let mut rng = rand::thread_rng();
        pool_proxies.shuffle(&mut rng);
        let pref = if name_prefix.trim().is_empty() {
            "窗口"
        } else {
            name_prefix.trim()
        };

        let os_name = os_name.trim();
        let os_name = (!os_name.is_empty()).then_some(os_name);
        let mut used_sigs = if ordinary_window {
            std::collections::HashMap::new()
        } else {
            self.load_team_hardware_signatures(user, None)
        };
        let mut profiles = Vec::with_capacity(count as usize);
        for i in 0..count {
            let fp = if ordinary_window {
                BrowserFingerPrint::ordinary_window()
            } else {
                generate_coherent_fingerprint(os_name, NoiseMode::Isolation, Some(&mut used_sigs))
            };
            let mut p = BrowserProfile {
                id: String::new(),
                seq: 0,
                group_id: group_id.trim().to_string(),
                group_name: String::new(),
                name: format!("{}_{}", pref, i + 1),
                tags: tags.trim().to_string(),
                remark: remark.to_string(),
                platform: platform.trim().to_string(),
                username: String::new(),
                password: String::new(),
                fa_secret_key: String::new(),
                allow_multi_open: true,
                cookie: String::new(),
                url: url.trim().to_string(),
                proxy_method: 2,
                proxy_id: String::new(),
                proxy_type: "noproxy".into(),
                host: String::new(),
                port: 0,
                proxy_user_name: String::new(),
                proxy_password: String::new(),
                enable_socks5_udp: false,
                last_ip: String::new(),
                last_country: String::new(),
                last_country_code: String::new(),
                stop_while_net_error: false,
                stop_while_ip_change: false,
                stop_while_country_change: false,
                clear_cache_files_before_launch: false,
                browser_finger_print: fp,
                status: 0,
                created_time: String::new(),
                last_open_time: String::new(),
                owner_id: user.id.clone(),
                owner_name: user.username.clone(),
                is_shared: false,
                is_favorite: false,
                sort_num: 0,
            };

            if !pool_proxies.is_empty() {
                let px = &pool_proxies[(i as usize) % pool_proxies.len()];
                p.proxy_method = 3;
                p.proxy_id = px.id.clone();
                p.proxy_type = px.proxy_type.clone();
                p.host = px.host.clone();
                p.port = px.port;
                p.proxy_user_name = px.proxy_user_name.clone();
                p.proxy_password = px.proxy_password.clone();
                p.enable_socks5_udp = px.enable_socks5_udp;
            }

            profiles.push(p);
        }
        if ordinary_window {
            self.create_profiles(profiles, user, Some(pref), proxy_mode == "random_unbound")
        } else {
            profiles.iter().map(|p| self.create_profile(p, user, Some(pref))).collect()
        }
    }

    pub fn clone_profile(
        &self,
        user: &UserAccount,
        source_id: &str,
        count: i64,
        random_fp: bool,
    ) -> Result<Vec<BrowserProfile>> {
        if !(1..=100).contains(&count) {
            return Err(anyhow!("单次克隆数量范围为 1 - 100"));
        }
        if !self.can_access_profile(user, source_id)? {
            return Err(anyhow!("无权克隆该窗口"));
        }
        let src = self
            .get_profile(source_id)?
            .ok_or_else(|| anyhow!("原窗口不存在"))?;

        let mut used_sigs = if random_fp {
            self.load_team_hardware_signatures(user, None)
        } else {
            std::collections::HashMap::new()
        };
        let mut cloned = Vec::with_capacity(count as usize);
        for i in 0..count {
            let mut copy = src.clone();
            copy.id = String::new();
            copy.seq = 0;
            copy.name = format!("{}_克隆{}", src.name, i + 1);
            if random_fp {
                copy.browser_finger_print = generate_coherent_fingerprint(
                    Some(&src.browser_finger_print.os_name),
                    NoiseMode::Isolation,
                    Some(&mut used_sigs),
                );
            }
            let saved = self.create_profile(&copy, user, None)?;
            cloned.push(saved);
        }
        Ok(cloned)
    }

    pub(crate) fn clone_ordinary_profiles(
        &self,
        actor: &UserAccount,
        source_id: &str,
        count: i64,
    ) -> Result<Vec<Value>> {
        anyhow::ensure!((1..=100).contains(&count), "单次克隆数量范围为 1 - 100");
        let actor = actor.clone();
        let mut params = vec![source_id.into()];
        let scope = Self::profile_access_scope(&actor, &mut params);
        let predicate = format!("FROM profiles p WHERE p.id=? AND p.deleted_at='' AND {scope}");
        let group_query = numbered_parameters(&format!("SELECT p.group_id {predicate}"));
        let source_query = numbered_parameters(&format!(
            "SELECT p.group_id,p.name,p.remark,p.platform,p.url,p.extra_json,p.fingerprint_json,
                    p.proxy_method,p.proxy_id,lower(p.proxy_type) AS proxy_type,p.host,p.port,
                    (p.proxy_user_name<>'' OR p.proxy_password<>'') AS fixed_proxy_auth,
                    p.stop_while_net_error,p.stop_while_ip_change,p.stop_while_country_change,
                    p.clear_cache_files_before_launch {predicate}"
        ));
        self.conn.run(move |client| {
            let mut tx = client
                .build_transaction()
                .isolation_level(postgres::IsolationLevel::ReadCommitted)
                .start()?;
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            let source_group: String = tx
                .query_opt(&group_query, &bound)?
                .ok_or(OrdinaryCloneError::Inaccessible)?
                .try_get(0)?;
            let group = Self::lock_profile_group(&mut tx, &actor, &source_group)?;
            // Keep group deletion order and serialize allocation with profile creation.
            tx.batch_execute("LOCK TABLE profiles IN SHARE ROW EXCLUSIVE MODE")?;
            let source = tx
                .query_opt(&source_query, &bound)?
                .ok_or(OrdinaryCloneError::Inaccessible)?;
            if source.try_get::<_, &str>("group_id")? != source_group {
                return Err(OrdinaryCloneError::GroupChanged.into());
            }
            let (group_id, group_name) = match group {
                Some(name) => (source_group, name),
                None => (String::new(), String::new()),
            };
            if actor.user_type != 1 && actor.max_browsers > 0 {
                let owned: i64 = tx
                    .query_one(
                        "SELECT COUNT(*) FROM profiles WHERE owner_id=$1 AND deleted_at=''",
                        &[&actor.id],
                    )?
                    .try_get(0)?;
                if owned.saturating_add(count) > actor.max_browsers {
                    return Err(OrdinaryCloneError::Quota.into());
                }
            }
            let max_seq: i64 = tx
                .query_one("SELECT COALESCE(MAX(seq), 0) FROM profiles", &[])?
                .try_get(0)?;
            anyhow::ensure!(max_seq.checked_add(count).is_some(), "窗口序号已用完");
            let proxy = CloneProxy::from_source(&mut tx, &actor, &source)?;
            let display_name: &str = source.try_get("name")?;
            let remark: &str = source.try_get("remark")?;
            let platform = clone_platform(source.try_get("platform")?);
            let urls = clone_startup_urls(source.try_get("url")?);
            let url = urls.join("\n");
            let tags = serde_json::from_str::<CloneProfileMetadata>(source.try_get("extra_json")?)
                .unwrap_or_default()
                .tags;
            let extra = json!({"tags": tags, "allowMultiOpen": true}).to_string();
            let fingerprint =
                serde_json::to_string(&clone_window_options(source.try_get("fingerprint_json")?))?;
            let net_error: i64 = source.try_get("stop_while_net_error")?;
            let ip_change: i64 = source.try_get("stop_while_ip_change")?;
            let country_change: i64 = source.try_get("stop_while_country_change")?;
            let clear_cache: i64 = source.try_get("clear_cache_files_before_launch")?;
            let created_time = now_str();
            let insert = tx.prepare(
                "INSERT INTO profiles (id,seq,group_id,name,remark,platform,url,
                    proxy_method,proxy_id,proxy_type,host,port,stop_while_net_error,
                    stop_while_ip_change,stop_while_country_change,clear_cache_files_before_launch,
                    fingerprint_json,extra_json,created_time,team_id,owner_id)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
            )?;
            let mut cloned = Vec::with_capacity(count as usize);
            for offset in 1..=count {
                let id = Uuid::new_v4().simple().to_string();
                let seq = max_seq + offset;
                let name = format!("{display_name}_克隆{offset}");
                tx.execute(
                    &insert,
                    &[
                        &id, &seq, &group_id, &name, &remark, &platform, &url,
                        &proxy.method, &proxy.id, &proxy.kind, &proxy.host, &proxy.port,
                        &net_error, &ip_change, &country_change, &clear_cache, &fingerprint,
                        &extra, &created_time, &actor.team_id, &actor.id,
                    ],
                )?;
                cloned.push(json!({
                    "id": id,
                    "seq": seq,
                    "name": name,
                    "remark": remark,
                    "tags": tags,
                    "platform": platform,
                    "groupId": group_id,
                    "groupName": group_name,
                    "url": url,
                    "startUrls": urls,
                    "createdTime": created_time,
                    "lastOpenTime": "",
                }));
            }
            tx.commit()?;
            Ok(cloned)
        })
    }

    // ==================== BATCH PARTIAL CONFIG & UA ====================

    pub fn batch_update_partial_config(
        &self,
        user: &UserAccount,
        ids: &[String],
        patch: &Value,
    ) -> Result<usize> {
        let mut used_sigs = self.load_team_hardware_signatures(user, None);
        let mut updated = 0usize;
        for id in ids {
            if !self.can_edit_profile(user, id)? {
                continue;
            }
            let Some(mut p) = self.get_profile(id)? else {
                continue;
            };
            if let Some(os) = patch.get("osName").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                let fresh = generate_coherent_fingerprint(Some(os), NoiseMode::Isolation, Some(&mut used_sigs));
                p.browser_finger_print.os_name = fresh.os_name;
                p.browser_finger_print.os = fresh.os;
                p.browser_finger_print.os_version = fresh.os_version;
                p.browser_finger_print.platform_version = fresh.platform_version;
                p.browser_finger_print.architecture = fresh.architecture;
                p.browser_finger_print.user_agent = fresh.user_agent;
                p.browser_finger_print.webgl_vendor = fresh.webgl_vendor;
                p.browser_finger_print.webgl_renderer = fresh.webgl_renderer;
                p.browser_finger_print.hardware_concurrency = fresh.hardware_concurrency;
                p.browser_finger_print.device_memory = fresh.device_memory;
                p.browser_finger_print.device_pixel_ratio = fresh.device_pixel_ratio;
            }
            if let Some(ua_mode) = patch.get("uaMode").and_then(|v| v.as_str()) {
                if ua_mode == "random" {
                    let fresh = generate_coherent_fingerprint(
                        Some(&p.browser_finger_print.os_name),
                        NoiseMode::Isolation,
                        None,
                    );
                    p.browser_finger_print.user_agent = fresh.user_agent;
                } else if ua_mode == "equal" {
                    if let Some(ua) = patch.get("customUa").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                        p.browser_finger_print.user_agent = ua.trim().to_string();
                    }
                }
            }
            if let Some(res) = patch.get("resolution").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                p.browser_finger_print.resolution = res.to_string();
                p.browser_finger_print.resolution_type = "1".into();
            }
            if let Some(wrtc) = patch.get("webRTC").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                p.browser_finger_print.web_rtc = wrtc.to_string();
            }
            if let Some(v) = patch.get("stopWhileNetError").and_then(|x| x.as_bool()) {
                p.stop_while_net_error = v;
            }
            if let Some(v) = patch.get("stopWhileIpChange").and_then(|x| x.as_bool()) {
                p.stop_while_ip_change = v;
            }
            if let Some(v) = patch.get("muteAudio").and_then(|x| x.as_bool()) {
                p.browser_finger_print.mute_audio = v;
            }
            if let Some(v) = patch.get("disableNotifications").and_then(|x| x.as_bool()) {
                p.browser_finger_print.disable_notifications = v;
            }
            if let Some(tags) = patch.get("tags").and_then(|x| x.as_str()) {
                p.tags = tags.to_string();
            }
            self.save_profile(&p, user)?;
            updated += 1;
        }
        Ok(updated)
    }

    // ==================== COOKIE BACKUP / RESTORE / BATCH IMPORT ====================

    pub fn backup_profile_cookie(
        &self,
        user: &UserAccount,
        profile_id: &str,
        cookies_json: &str,
    ) -> Result<CookieBackupItem> {
        if !self.can_access_profile(user, profile_id)? {
            return Err(anyhow!("无权备份该窗口 Cookie"));
        }
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO cookie_backups (id, profile_id, cookies_json, created_by, created_time)
             VALUES (?, ?, ?, ?, ?)",
            &[
                id.clone().into(),
                profile_id.into(),
                cookies_json.into(),
                user.username.clone().into(),
                now.clone().into(),
            ],
        )?;
        Ok(CookieBackupItem {
            id,
            profile_id: profile_id.to_string(),
            cookies_json: cookies_json.to_string(),
            created_by: user.username.clone(),
            created_time: now,
        })
    }

    pub fn get_latest_cookie_backup(&self, profile_id: &str) -> Result<Option<CookieBackupItem>> {
        let row = self.conn.query_one(
            "SELECT id, profile_id, cookies_json, created_by, created_time
             FROM cookie_backups WHERE profile_id = ?
             ORDER BY created_time DESC LIMIT 1",
            &[profile_id.into()],
        )?;
        Ok(row.map(|r| CookieBackupItem {
            id: r.get_str(0),
            profile_id: r.get_str(1),
            cookies_json: r.get_str(2),
            created_by: r.get_str(3),
            created_time: r.get_str(4),
        }))
    }

    pub fn batch_import_cookies_by_seq(
        &self,
        user: &UserAccount,
        items: &[(i64, String)],
    ) -> Result<usize> {
        let mut updated = 0usize;
        for (seq, cookie_str) in items {
            let Some(row) = self.conn.query_one(
                "SELECT id, COALESCE(extra_json, '{}') FROM profiles WHERE seq = ? AND team_id = ? AND deleted_at = ''",
                &[(*seq).into(), user.team_id.clone().into()],
            )?
            else {
                continue;
            };
            let pid = row.get_str(0);
            if !self.can_edit_profile(user, &pid)? {
                continue;
            }
            let mut extra: Value =
                serde_json::from_str(&row.get_str(1)).unwrap_or_else(|_| json!({}));
            if let Some(obj) = extra.as_object_mut() {
                obj.insert("cookie".into(), Value::String(cookie_str.clone()));
            }
            self.conn.execute(
                "UPDATE profiles SET extra_json = ? WHERE id = ?",
                &[serde_json::to_string(&extra)?.into(), pid.into()],
            )?;
            updated += 1;
        }
        Ok(updated)
    }

    // ==================== EXPORT / IMPORT ====================

    pub fn list_profiles_for_export(
        &self,
        user: &UserAccount,
        mode: &str, // "selected" | "seq" | "group"
        ids: &[String],
        group_id: &str,
        min_seq: i64,
        max_seq: i64,
    ) -> Result<Vec<BrowserProfile>> {
        let (all, _) = self.list_profiles_scoped(
            user, 0, 10000, "", "", "all", "", "seq", "asc", None,
        )?;
        let filtered = all
            .into_iter()
            .filter(|p| match mode {
                "selected" => ids.contains(&p.id),
                "seq" => p.seq >= min_seq && p.seq <= max_seq,
                "group" => {
                    if group_id == "none" {
                        p.group_id.is_empty()
                    } else {
                        p.group_id == group_id
                    }
                }
                _ => true,
            })
            .collect();
        Ok(filtered)
    }

    // ==================== GROUP TRANSFER & BATCH DELETE ====================

    pub fn transfer_group_owner(
        &self,
        requester: &UserAccount,
        group_id: &str,
        target_username: &str,
    ) -> Result<()> {
        let target = self
            .conn
            .query_one(
                "SELECT id, team_id FROM users WHERE username = ?",
                &[target_username.trim().into()],
            )?
            .ok_or_else(|| anyhow!("目标用户不存在"))?;
        let target_id = target.get_str(0);
        if target.get_str(1) != requester.team_id {
            return Err(anyhow!("仅支持转移给同团队成员"));
        }
        self.conn.execute(
            "UPDATE groups SET owner_id = ? WHERE id = ? AND team_id = ?",
            &[
                target_id.clone().into(),
                group_id.into(),
                requester.team_id.clone().into(),
            ],
        )?;
        self.conn.execute(
            "UPDATE profiles SET owner_id = ? WHERE group_id = ? AND team_id = ?",
            &[
                target_id.into(),
                group_id.into(),
                requester.team_id.clone().into(),
            ],
        )?;
        Ok(())
    }

    pub fn batch_delete_groups(&self, user: &UserAccount, ids: &[String]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::group_access_scope(user, &mut params);
        let sql = numbered_parameters(&format!(
            "SELECT g.id FROM groups g
             WHERE g.id IN (SELECT jsonb_array_elements_text(?::text::jsonb)) AND {scope}
             ORDER BY g.id FOR UPDATE OF g"
        ));
        let team_id = user.team_id.clone();
        self.conn.run(move |client| {
            let mut tx = client.build_transaction()
                .isolation_level(postgres::IsolationLevel::ReadCommitted)
                .start()?;
            let params: Vec<&(dyn postgres::types::ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            let locked: Vec<String> = tx.query(&sql, &params)?.iter().map(|row| row.get(0)).collect();
            if locked.is_empty() {
                tx.commit()?;
                return Ok(0);
            }
            // After waiting for an assignment, a new statement sees the profiles it committed.
            let locked = serde_json::to_string(&locked)?;
            tx.execute(
                "UPDATE profiles SET group_id = ''
                 WHERE group_id IN (SELECT jsonb_array_elements_text($1::text::jsonb)) AND team_id = $2",
                &[&locked, &team_id],
            )?;
            let deleted = tx.execute(
                "DELETE FROM groups
                 WHERE id IN (SELECT jsonb_array_elements_text($1::text::jsonb)) AND team_id = $2",
                &[&locked, &team_id],
            )?;
            tx.commit()?;
            Ok(deleted as usize)
        })
    }
}
