pub mod postgres_db;
mod batch;
pub(crate) use batch::OrdinaryCloneError;
mod extensions;
mod feedback;
mod logs;
mod local_profile;
pub(crate) use local_profile::{
    LocalProfilePatch, LocalProfileProxyPatch, LocalProfileRecord, LocalProfileWriteError,
};
mod native_windows;
pub(crate) use native_windows::NativeWindowRegistrationConflict;
mod recycle;
mod team;
pub use team::ProfilePage;
mod todos;
mod v2;

use crate::models::*;
use anyhow::Result;
use chrono::Local;
use postgres_db::{SqlRow, PgConnection};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub struct Database {
    conn: PgConnection,
}

pub struct NativeWindowPlan {
    pub seq: i64,
    pub profile_name: String,
    pub group_name: String,
    pub remark: String,
    pub proxy_method: i64,
    pub last_ip: String,
    pub last_country: String,
    pub core_version: String,
    pub url: String,
    pub platform: String,
    pub unsupported_options: String,
    #[allow(dead_code)]
    pub has_incompatible_fingerprint: bool,
    pub fingerprint_json: String,
    pub username: String,
    pub password: String,
    pub fa_secret_key: String,
    pub legacy_cookie: String,
    pub proxy: Option<crate::native_launch::NativeProxy>,
    pub proxy_credentials: Option<crate::native_launch::ProxyCredentials>,
    pub require_proxy_check: bool,
    pub network_guard: crate::native_launch::NetworkGuard,
    pub profile_revision: String,
    pub pool_revision: String,
    pub flags: Vec<crate::native_launch::WindowFlag>,
    pub size: [i32; 2],
    pub mute_audio: bool,
    pub disable_gpu: bool,
    pub block_images: bool,
    pub restrict_autoplay: bool,
    pub disable_notifications: bool,
    pub disable_clipboard: bool,
    pub disable_translate_popup: bool,
    pub memory_saver: bool,
    pub disable_password_prompt: bool,
    pub background_mode: bool,
    pub block_geolocation: Option<bool>,
    pub geolocation_setting: Option<i32>,
    pub do_not_track: Option<bool>,
    pub cleanup: crate::profile_cleanup::BeforeLaunchCleanup,
}

const UPSERT_SETTING: &str = "INSERT INTO settings (config_name, config_value) VALUES ($1, $2)
    ON CONFLICT(config_name) DO UPDATE SET config_value=excluded.config_value";

fn now_str() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn today_prefix() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

impl Database {
    pub fn open(url: &str) -> Result<Self> {
        let conn = PgConnection::open(url)?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub fn check_connection(&self) -> Result<()> {
        self.conn.query_one("SELECT 1", &[])?;
        Ok(())
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS groups (
                id TEXT PRIMARY KEY,
                group_name TEXT NOT NULL,
                sort_num BIGINT NOT NULL DEFAULT 0,
                remark TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                updated_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS proxies (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                proxy_type TEXT NOT NULL DEFAULT 'socks5',
                host TEXT NOT NULL,
                port BIGINT NOT NULL,
                proxy_user_name TEXT NOT NULL DEFAULT '',
                proxy_password TEXT NOT NULL DEFAULT '',
                enable_socks5_udp BIGINT NOT NULL DEFAULT 0,
                last_ip TEXT NOT NULL DEFAULT '',
                country_name TEXT NOT NULL DEFAULT '',
                country_code TEXT NOT NULL DEFAULT '',
                city TEXT NOT NULL DEFAULT '',
                time_zone TEXT NOT NULL DEFAULT '',
                latitude DOUBLE PRECISION,
                longitude DOUBLE PRECISION,
                languages TEXT NOT NULL DEFAULT '',
                latency_ms BIGINT,
                status BIGINT NOT NULL DEFAULT 0,
                remark TEXT NOT NULL DEFAULT '',
                checked_time TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                seq BIGINT NOT NULL UNIQUE,
                group_id TEXT NOT NULL DEFAULT '',
                name TEXT NOT NULL DEFAULT '',
                remark TEXT NOT NULL DEFAULT '',
                platform TEXT NOT NULL DEFAULT '',
                url TEXT NOT NULL DEFAULT '',
                proxy_method BIGINT NOT NULL DEFAULT 2,
                proxy_id TEXT NOT NULL DEFAULT '',
                proxy_type TEXT NOT NULL DEFAULT 'noproxy',
                host TEXT NOT NULL DEFAULT '',
                port BIGINT NOT NULL DEFAULT 0,
                proxy_user_name TEXT NOT NULL DEFAULT '',
                proxy_password TEXT NOT NULL DEFAULT '',
                enable_socks5_udp BIGINT NOT NULL DEFAULT 0,
                last_ip TEXT NOT NULL DEFAULT '',
                last_country TEXT NOT NULL DEFAULT '',
                last_country_code TEXT NOT NULL DEFAULT '',
                stop_while_net_error BIGINT NOT NULL DEFAULT 0,
                stop_while_ip_change BIGINT NOT NULL DEFAULT 0,
                stop_while_country_change BIGINT NOT NULL DEFAULT 0,
                clear_cache_files_before_launch BIGINT NOT NULL DEFAULT 0,
                fingerprint_json TEXT NOT NULL,
                created_time TEXT NOT NULL,
                last_open_time TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS window_bounds (
                profile_id TEXT PRIMARY KEY,
                left_pos BIGINT NOT NULL,
                top_pos BIGINT NOT NULL,
                width BIGINT NOT NULL,
                height BIGINT NOT NULL,
                updated_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                config_name TEXT PRIMARY KEY,
                config_value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS open_logs (
                id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
                profile_id TEXT NOT NULL,
                opened_time TEXT NOT NULL
            );
            "#,
        )?;
        // Safe additive migrations for extra profile fields, recycle bin, favorites, sort, proxy & user quotas
        for stmt in [
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS extra_json TEXT NOT NULL DEFAULT '{}';",
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS deleted_at TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS deleted_by TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS is_favorite BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS sort_num BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE proxies ADD COLUMN IF NOT EXISTS is_public BIGINT NOT NULL DEFAULT 1;",
            "ALTER TABLE proxies ADD COLUMN IF NOT EXISTS allow_member_edit BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE proxies ADD COLUMN IF NOT EXISTS tags TEXT NOT NULL DEFAULT '';",
            "UPDATE profiles SET proxy_method = 2, proxy_id = '', proxy_type = 'noproxy', host = '', port = 0, proxy_user_name = '', proxy_password = '', enable_socks5_udp = 0 WHERE proxy_method = 3 AND TRIM(proxy_id) = '';",
        ] {
            self.conn.exec_batch(stmt)?;
        }
        self.init_team_schema()?;
        self.init_native_window_schema()?;
        self.init_logs_schema()?;
        self.init_extensions_schema()?;
        self.init_batch_schema()?;
        self.init_todos_schema()?;
        self.init_v2_schema()?;
        self.init_feedback_schema()?;
        Ok(())
    }

    // ==================== SETTINGS ====================

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.try_setting(key).ok().flatten()
    }

    fn try_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn
            .query_one(
                "SELECT config_value FROM settings WHERE config_name = ?",
                &[key.into()],
            )?
            .map(|r| r.get_str(0)))
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            UPSERT_SETTING,
            &[key.into(), value.into()],
        )?;
        Ok(())
    }

    pub fn get_scoped_setting(&self, team: Option<&str>, key: &str) -> Option<String> {
        self.try_scoped_setting(team, key).ok().flatten()
    }

    pub fn try_scoped_setting(&self, team: Option<&str>, key: &str) -> Result<Option<String>> {
        match team {
            Some(team_id) => self.try_setting(&format!("team:{team_id}:{key}")),
            None => self.try_setting(key),
        }
    }

    pub fn save_app_settings(&self, team: Option<&str>, entries: BTreeMap<String, String>) -> Result<()> {
        use serde_json::{json, Map, Value};
        let prefix = team.map_or_else(String::new, |id| format!("team:{id}:"));
        self.conn.run(move |client| {
            let mut tx = client.transaction()?;
            let mut patch = Map::new();
            for (key, value) in &entries {
                let (field, val) = match key.as_str() {
                    "cache_dir" => ("cacheDir", json!(value)),
                    "batch_open_interval_ms" => ("batchOpenIntervalMs", json!(value.parse::<u64>().unwrap_or(1000))),
                    "perf_guard_enabled" => ("perfGuardEnabled", json!(value != "0" && value != "false")),
                    "max_mem_percent" => ("maxMemPercent", json!(value.parse::<u32>().unwrap_or(95))),
                    "min_free_disk_gb" => ("minFreeDiskGb", json!(value.parse::<f64>().unwrap_or(1.0))),
                    _ => continue,
                };
                patch.insert(field.into(), val);
            }
            if !patch.is_empty() && !entries.contains_key("extended_settings_json") {
                let key = format!("{prefix}extended_settings_json");
                let updated = tx.execute("INSERT INTO settings (config_name, config_value) VALUES ($1, $2)
                    ON CONFLICT(config_name) DO UPDATE SET config_value=(settings.config_value::jsonb || excluded.config_value::jsonb)::text
                    WHERE jsonb_typeof(settings.config_value::jsonb)='object'", &[&key, &Value::Object(patch).to_string()])?;
                anyhow::ensure!(updated == 1, "已保存的系统设置格式异常");
            }
            for (key, value) in entries {
                let name = format!("{prefix}{key}");
                tx.execute(UPSERT_SETTING, &[&name, &value])?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn update_extended_settings(
        &self,
        team: Option<&str>,
        mut defaults: serde_json::Value,
        legacy: Vec<(&'static str, String)>,
        edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<()> + Send + 'static,
    ) -> Result<serde_json::Value> {
        let prefix = team.map_or_else(String::new, |id| format!("team:{id}:"));
        let key = format!("{prefix}extended_settings_json");
        self.conn.run(move |client| {
            let mut tx = client.transaction()?;
            // Both the settings form and bookmark import edit this row. Lock it
            // before reading, including the first write for a new team.
            tx.execute("INSERT INTO settings (config_name, config_value) VALUES ($1, '{}') ON CONFLICT DO NOTHING", &[&key])?;
            let saved: String = tx.query_one("SELECT config_value FROM settings WHERE config_name=$1 FOR UPDATE", &[&key])?.get(0);
            let values = defaults.as_object_mut().ok_or_else(|| anyhow::anyhow!("无效的默认设置"))?;
            values.extend(serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&saved)?);
            values.remove("localApiToken");
            values.remove("localApiPort");
            values.remove("localApiAuthEnabled");
            edit(values)?;
            tx.execute("UPDATE settings SET config_value=$2 WHERE config_name=$1", &[&key, &defaults.to_string()])?;
            for (name, value) in legacy {
                let name = format!("{prefix}{name}");
                tx.execute(UPSERT_SETTING, &[&name, &value])?;
            }
            tx.commit()?;
            Ok(defaults)
        })
    }

    pub fn get_scoped_app_settings(
        &self,
        team: Option<&str>,
        default_cache_dir: &str,
        default_kernel_path: &str,
    ) -> AppSettings {
        AppSettings {
            cache_dir: self
                .get_scoped_setting(team, "cache_dir")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_cache_dir.to_string()),
            kernel_path: self
                .get_scoped_setting(team, "kernel_path")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_kernel_path.to_string()),
            batch_open_interval_ms: self
                .get_scoped_setting(team, "batch_open_interval_ms")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1000),
            perf_guard_enabled: self
                .get_scoped_setting(team, "perf_guard_enabled")
                .map(|s| s != "false" && s != "0")
                .unwrap_or(true),
            max_mem_percent: self
                .get_scoped_setting(team, "max_mem_percent")
                .and_then(|s| s.parse().ok())
                .unwrap_or(95),
            min_free_disk_gb: self
                .get_scoped_setting(team, "min_free_disk_gb")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1.0),
            server_port: self
                .get_scoped_setting(team, "server_port")
                .and_then(|s| s.parse().ok())
                .unwrap_or(54345),
        }
    }

    // ==================== GROUPS ====================

    const GROUP_COLUMNS: &'static str = "g.id, g.group_name, g.sort_num, g.remark,
        g.created_time, g.updated_time, (SELECT COUNT(*) FROM profiles p
        WHERE p.group_id = g.id AND p.team_id = g.team_id AND p.deleted_at = '') AS profile_count";

    fn row_to_group(r: SqlRow) -> Group {
        Group {
            id: r.get_str(0),
            group_name: r.get_str(1),
            sort_num: r.get_i64(2),
            remark: r.get_str(3),
            created_time: r.get_str(4),
            updated_time: r.get_str(5),
            profile_count: r.get_i64(6),
        }
    }

    pub fn get_group_scoped(&self, user: &UserAccount, id: &str) -> Result<Option<Group>> {
        let mut params = vec![id.into()];
        let scope = Self::group_access_scope(user, &mut params);
        let sql = format!("SELECT {} FROM groups g WHERE g.id = ? AND {scope}", Self::GROUP_COLUMNS);
        Ok(self.conn.query_one(&sql, &params)?.map(Self::row_to_group))
    }

    pub fn add_group(&self, user: &UserAccount, group_name: &str, sort_num: i64, remark: &str) -> Result<Group> {
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO groups (id, group_name, sort_num, remark, created_time, updated_time, team_id, owner_id)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                id.clone().into(),
                group_name.into(),
                sort_num.into(),
                remark.into(),
                now.clone().into(),
                now.clone().into(),
                user.team_id.clone().into(),
                user.id.clone().into(),
            ],
        )?;
        Ok(Group {
            id,
            group_name: group_name.to_string(),
            sort_num,
            remark: remark.to_string(),
            profile_count: 0,
            created_time: now.clone(),
            updated_time: now,
        })
    }

    pub fn edit_group(&self, user: &UserAccount, id: &str, group_name: &str, sort_num: i64, remark: &str) -> Result<Option<Group>> {
        let mut params = vec![group_name.into(), sort_num.into(), remark.into(), now_str().into(), id.into()];
        let scope = Self::group_access_scope(user, &mut params);
        let sql = format!(
            "WITH updated AS (
                UPDATE groups g SET group_name = ?, sort_num = ?, remark = ?, updated_time = ?
                WHERE g.id = ? AND {scope}
                RETURNING g.id, g.team_id, g.group_name, g.sort_num, g.remark, g.created_time, g.updated_time
            ) SELECT {} FROM updated g",
            Self::GROUP_COLUMNS
        );
        Ok(self.conn.query_one(&sql, &params)?.map(Self::row_to_group))
    }

    pub fn delete_group(&self, user: &UserAccount, id: String) -> Result<bool> {
        Ok(self.batch_delete_groups(user, &[id])? == 1)
    }

    // ==================== PROXIES ====================

    fn row_to_proxy(r: SqlRow) -> ProxyItem {
        ProxyItem {
            id: r.get_str(0),
            name: r.get_str(1),
            proxy_type: r.get_str(2),
            host: r.get_str(3),
            port: r.get_i64(4),
            proxy_user_name: r.get_str(5),
            proxy_password: r.get_str(6),
            enable_socks5_udp: r.get_bool(7),
            last_ip: r.get_str(8),
            country_name: r.get_str(9),
            country_code: r.get_str(10),
            city: r.get_str(11),
            time_zone: r.get_str(12),
            latitude: r.get_opt_f64(13),
            longitude: r.get_opt_f64(14),
            languages: r.get_str(15),
            latency_ms: r.get_opt_i64(16),
            status: r.get_i64(17),
            remark: r.get_str(18),
            checked_time: r.get_str(19),
            created_time: r.get_str(20),
            bound_count: r.get_i64(21),
            is_public: r.get_bool(22),
            allow_member_edit: r.get_bool(23),
            tags: r.get_str(24),
        }
    }

    pub fn read_proxy(&self, id: &str, user: &UserAccount) -> Result<Option<ProxyItem>> {
        let params = vec![id.into(), user.team_id.clone().into(), user.user_type.into()];
        let row = self.conn.query_one(
            "SELECT p.id, p.name, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.country_name, p.country_code, p.city, p.time_zone,
                    p.latitude, p.longitude, p.languages, p.latency_ms, p.status, p.remark,
                    p.checked_time, p.created_time,
                    (SELECT COUNT(*) FROM profiles b WHERE b.proxy_method=3 AND b.proxy_id=p.id AND b.team_id=p.team_id AND b.deleted_at='') AS bound_count,
                    p.is_public, p.allow_member_edit, p.tags
             FROM proxies p WHERE p.id = ? AND p.team_id = ? AND (?::bigint <= 2 OR p.is_public = 1)",
            &params,
        )?;
        Ok(row.map(Self::row_to_proxy))
    }

    pub fn add_proxy(&self, user: &UserAccount, item: &ProxyItem) -> Result<ProxyItem> {
        let id = if item.id.is_empty() {
            Uuid::new_v4().simple().to_string()
        } else {
            item.id.clone()
        };
        let now = now_str();
        self.conn.execute(
            "INSERT INTO proxies (id, name, proxy_type, host, port, proxy_user_name, proxy_password,
                                  enable_socks5_udp, last_ip, country_name, country_code, city, time_zone,
                                  latitude, longitude, languages, latency_ms, status, remark, checked_time, created_time, team_id, owner_id)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                id.clone().into(),
                item.name.clone().into(),
                item.proxy_type.clone().into(),
                item.host.clone().into(),
                item.port.into(),
                item.proxy_user_name.clone().into(),
                item.proxy_password.clone().into(),
                item.enable_socks5_udp.into(),
                item.last_ip.clone().into(),
                item.country_name.clone().into(),
                item.country_code.clone().into(),
                item.city.clone().into(),
                item.time_zone.clone().into(),
                item.latitude.into(),
                item.longitude.into(),
                item.languages.clone().into(),
                item.latency_ms.into(),
                item.status.into(),
                item.remark.clone().into(),
                item.checked_time.clone().into(),
                now.into(), user.team_id.clone().into(), user.id.clone().into(),
            ],
        )?;
        self.bound_proxy(user, &id)
    }

    pub fn update_proxy(&self, user: &UserAccount, item: &ProxyItem) -> Result<Option<ProxyItem>> {
        let row = self.conn.query_one(
            "WITH edited AS (
                UPDATE proxies SET name=?, proxy_type=?, host=?, port=?, proxy_user_name=?, proxy_password=?,
                    enable_socks5_udp=?, remark=?
                WHERE id=? AND team_id=? AND (?::bigint <= 2 OR
                    (is_public=1 AND (allow_member_edit=1 OR owner_id=?)))
                RETURNING *
             ), synced AS (
                UPDATE profiles p SET proxy_type=e.proxy_type, host=e.host, port=e.port,
                    proxy_user_name=e.proxy_user_name, proxy_password=e.proxy_password, enable_socks5_udp=e.enable_socks5_udp
                FROM edited e WHERE p.proxy_method=3 AND p.proxy_id=e.id AND p.team_id=e.team_id
             )
             SELECT e.id, e.name, e.proxy_type, e.host, e.port, e.proxy_user_name, e.proxy_password,
                e.enable_socks5_udp, e.last_ip, e.country_name, e.country_code, e.city, e.time_zone,
                e.latitude, e.longitude, e.languages, e.latency_ms, e.status, e.remark, e.checked_time, e.created_time,
                (SELECT COUNT(*) FROM profiles p WHERE p.proxy_method=3 AND p.proxy_id=e.id AND p.team_id=e.team_id AND p.deleted_at=''),
                e.is_public, e.allow_member_edit, e.tags FROM edited e",
            &[item.name.clone().into(), item.proxy_type.clone().into(), item.host.clone().into(), item.port.into(),
              item.proxy_user_name.clone().into(), item.proxy_password.clone().into(), item.enable_socks5_udp.into(),
              item.remark.clone().into(), item.id.clone().into(), user.team_id.clone().into(),
              user.user_type.into(), user.id.clone().into()],
        )?;
        Ok(row.map(Self::row_to_proxy))
    }

    pub fn update_proxy_check_result(&self, user: &UserAccount, id: &str, ok: bool, geo: Option<&IpGeoResult>) -> Result<()> {
        let now = now_str();
        let changed = if let Some(g) = geo {
            self.conn.execute(
                "UPDATE proxies SET last_ip=?, country_name=?, country_code=?, city=?, time_zone=?,
                                    latitude=?, longitude=?, languages=?, latency_ms=?, status=1, checked_time=?
                 WHERE id=? AND team_id=? AND (?::bigint <= 2 OR is_public=1)",
                &[
                    g.ip.clone().into(),
                    g.country_name.clone().into(),
                    g.country_code.clone().into(),
                    g.city.clone().into(),
                    g.time_zone.clone().into(),
                    Some(g.latitude).into(),
                    Some(g.longitude).into(),
                    g.languages.clone().into(),
                    Some(g.latency_ms).into(),
                    now.into(),
                    id.into(), user.team_id.clone().into(), user.user_type.into(),
                ],
            )?
        } else {
            self.conn.execute(
                "UPDATE proxies SET status=?, checked_time=? WHERE id=? AND team_id=? AND (?::bigint <= 2 OR is_public=1)",
                &[(if ok { 1i64 } else { 2i64 }).into(), now.into(), id.into(), user.team_id.clone().into(), user.user_type.into()],
            )?
        };
        anyhow::ensure!(changed == 1, "代理不存在或无权检测");
        Ok(())
    }

    pub fn delete_proxies(&self, user: &UserAccount, ids: &[String]) -> Result<()> {
        let row = self.conn.query_one(
            "WITH requested AS (SELECT DISTINCT jsonb_array_elements_text(?::text::jsonb) AS id),
             allowed AS (
                SELECT px.id FROM proxies px JOIN requested r ON px.id=r.id
                WHERE px.team_id=? AND (?::bigint <= 2 OR px.is_public=1) FOR UPDATE OF px
             ), removed AS (
                DELETE FROM proxies WHERE id IN (SELECT id FROM allowed)
                    AND (SELECT COUNT(*) FROM allowed)=(SELECT COUNT(*) FROM requested)
                RETURNING id, team_id
             ), unbound AS (
                UPDATE profiles p SET proxy_id='', proxy_method=2, proxy_type='noproxy', host='', port=0,
                    proxy_user_name='', proxy_password='', enable_socks5_udp=0
                FROM removed r WHERE p.proxy_method=3 AND p.proxy_id=r.id AND p.team_id=r.team_id
             )
             SELECT (SELECT COUNT(*) FROM removed)=(SELECT COUNT(*) FROM requested)",
            &[serde_json::to_string(ids)?.into(), user.team_id.clone().into(), user.user_type.into()],
        )?;
        anyhow::ensure!(row.is_some_and(|r| r.get_bool(0)), "代理不存在或无权删除");
        Ok(())
    }

    // ==================== PROFILES ====================

    fn row_to_profile(r: SqlRow) -> BrowserProfile {
        let fp_str = r.get_str(22);
        let fp: BrowserFingerPrint = serde_json::from_str(&fp_str).unwrap_or_default();
        let extra_str = r.get_str(26);
        let extra: serde_json::Value =
            serde_json::from_str(&extra_str).unwrap_or_else(|_| serde_json::json!({}));
        BrowserProfile {
            id: r.get_str(0),
            seq: r.get_i64(1),
            group_id: r.get_str(2),
            group_name: r.get_str(25),
            name: r.get_str(3),
            tags: extra.get("tags").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            remark: r.get_str(4),
            platform: r.get_str(5),
            username: extra.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            password: extra.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            fa_secret_key: extra.get("faSecretKey").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            allow_multi_open: extra.get("allowMultiOpen").and_then(|v| v.as_bool()).unwrap_or(true),
            cookie: extra.get("cookie").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            url: r.get_str(6),
            proxy_method: r.get_i64(7),
            proxy_id: r.get_str(8),
            proxy_type: r.get_str(9),
            host: r.get_str(10),
            port: r.get_i64(11),
            proxy_user_name: r.get_str(12),
            proxy_password: r.get_str(13),
            enable_socks5_udp: r.get_bool(14),
            last_ip: r.get_str(15),
            last_country: r.get_str(16),
            last_country_code: r.get_str(17),
            stop_while_net_error: r.get_bool(18),
            stop_while_ip_change: r.get_bool(19),
            stop_while_country_change: r.get_bool(20),
            clear_cache_files_before_launch: r.get_bool(21),
            browser_finger_print: fp,
            status: 0,
            created_time: r.get_str(23),
            last_open_time: r.get_str(24),
            owner_id: String::new(),
            owner_name: String::new(),
            is_shared: false,
            is_favorite: false,
            sort_num: 0,
        }
    }

    pub fn get_profile(&self, id: &str) -> Result<Option<BrowserProfile>> {
        let row = self.conn.query_one(
            "SELECT p.id, p.seq, p.group_id, p.name, p.remark, p.platform, p.url, p.proxy_method,
                    p.proxy_id, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.last_country, p.last_country_code,
                    p.stop_while_net_error, p.stop_while_ip_change, p.stop_while_country_change,
                    p.clear_cache_files_before_launch, p.fingerprint_json, p.created_time, p.last_open_time,
                    COALESCE(g.group_name, '') AS group_name,
                    COALESCE(p.extra_json, '{}') AS extra_json,
                    COALESCE(p.owner_id, '') AS owner_id,
                    COALESCE(u.username, '') AS owner_name,
                    COALESCE(p.is_favorite, 0) AS is_favorite,
                    COALESCE(p.sort_num, 0) AS sort_num
             FROM profiles p
             LEFT JOIN groups g ON p.group_id = g.id AND p.team_id = g.team_id
             LEFT JOIN users u ON p.owner_id = u.id
             WHERE p.id = ?",
            &[id.into()],
        )?;
        Ok(row.map(|r| {
            let owner_id = r.get_str(27);
            let owner_name = r.get_str(28);
            let is_favorite = r.get_bool(29);
            let sort_num = r.get_i64(30);
            let mut p = Self::row_to_profile(r);
            p.owner_id = owner_id;
            p.owner_name = owner_name;
            p.is_favorite = is_favorite;
            p.sort_num = sort_num;
            p
        }))
    }

    /// Return only the connection options used by the desktop browser.
    /// Check visibility and recycle status in the same statement as the read.
    pub fn window_launch_identity(&self, user: &UserAccount, id: &str) -> Result<Option<NativeWindowPlan>> {
        let mut params = vec![id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        params.push(user.user_type.into());
        let sql = format!("WITH selected AS (
                SELECT p.*, p.xmin::text AS profile_revision FROM profiles p WHERE p.id = ? AND p.deleted_at = '' AND {scope}
            )
            SELECT p.seq, COALESCE(NULLIF(p.fingerprint_json::jsonb->>'coreVersion', ''), '148'), p.url,
            concat_ws('、',
                CASE WHEN p.proxy_method = 3 AND TRIM(p.proxy_id) <> '' AND px.id IS NULL THEN '绑定代理不存在或无权使用'
                    WHEN p.proxy_method = 3 AND TRIM(p.proxy_id) = '' THEN NULL
                    WHEN endpoint.kind IN ('http','https','socks5','ssh') THEN NULL
                    WHEN p.proxy_method = 3 OR endpoint.kind NOT IN ('noproxy','') THEN '代理配置' END),
                p.fingerprint_json::jsonb->>'openWidth', p.fingerprint_json::jsonb->>'openHeight',
                COALESCE(p.fingerprint_json::jsonb->>'muteAudio','false') = 'true',
                COALESCE(p.fingerprint_json::jsonb->>'disableGpu','false') = 'true',
                p.clear_cache_files_before_launch,
                COALESCE(p.fingerprint_json::jsonb->>'clearCookiesBeforeLaunch','false') = 'true',
                COALESCE(p.fingerprint_json::jsonb->>'clearHistoriesBeforeLaunch','false') = 'true', p.platform,
                COALESCE(p.fingerprint_json::jsonb->>'abortImage','false') = 'true'
                    AND COALESCE((p.fingerprint_json::jsonb->>'abortImageMaxSize')::bigint, 0) <= 0,
                COALESCE(p.fingerprint_json::jsonb->>'abortMedia','false') = 'true',
                p.fingerprint_json::jsonb->>'disableNotifications' = 'true',
                p.fingerprint_json::jsonb->>'disableClipboard' = 'true',
                p.fingerprint_json::jsonb->>'disableTranslatePopup' = 'true',
                p.fingerprint_json::jsonb->>'memorySaver' = 'true',
                endpoint.kind, endpoint.host, endpoint.port, p.fingerprint_json::jsonb->>'launchArgs',
                p.stop_while_net_error <> 0, p.stop_while_ip_change <> 0, p.stop_while_country_change <> 0,
                p.last_ip, p.last_country_code, p.profile_revision, COALESCE(px.xmin::text, ''),
                endpoint.username, endpoint.password,
                COALESCE(p.fingerprint_json::jsonb->>'credentialsEnableService', 'false') = 'true',
                COALESCE(p.fingerprint_json::jsonb->>'enableBackgroundMode', 'false') = 'true',
                COALESCE(p.fingerprint_json::jsonb->>'position', '1'),
                COALESCE(p.fingerprint_json::jsonb->>'doNotTrack', '0'),
                p.name,
                COALESCE(p.fingerprint_json, '{{}}'),
                COALESCE(p.extra_json, '{{}}'),
                COALESCE(g.group_name, ''),
                COALESCE(p.remark, ''),
                CASE WHEN p.proxy_method = 3 AND TRIM(p.proxy_id) = '' THEN 2 ELSE p.proxy_method END,
                COALESCE(p.last_country, '')
            FROM selected p LEFT JOIN groups g ON p.group_id = g.id AND p.team_id = g.team_id
                LEFT JOIN proxies px ON p.proxy_method = 3 AND TRIM(p.proxy_id) <> '' AND px.id = p.proxy_id
                AND px.team_id = p.team_id AND (?::bigint <= 2 OR px.is_public = 1)
            CROSS JOIN LATERAL (VALUES (
                lower(CASE WHEN p.proxy_method = 3 THEN COALESCE(px.proxy_type, 'noproxy') ELSE p.proxy_type END),
                CASE WHEN p.proxy_method = 3 THEN COALESCE(px.host, '') ELSE p.host END,
                CASE WHEN p.proxy_method = 3 THEN COALESCE(px.port, 0) ELSE p.port END,
                CASE WHEN p.proxy_method = 3 THEN COALESCE(px.proxy_user_name, '') ELSE p.proxy_user_name END,
                CASE WHEN p.proxy_method = 3 THEN COALESCE(px.proxy_password, '') ELSE p.proxy_password END
            )) AS endpoint(kind,host,port,username,password)");
        let Some(r) = self.conn.query_one(&sql, &params)? else { return Ok(None) };
        let mut unsupported_options = r.get_str(3);
        let mut proxy = None;
        let mut proxy_credentials = None;
        if unsupported_options.is_empty() {
            use crate::native_launch::{NativeProxy, ProxyCredentials, Scheme};
            let scheme = match r.get_str(18).as_str() {
                "http" => Some(Scheme::Http),
                "https" => Some(Scheme::Https),
                "socks5" => Some(Scheme::Socks5),
                "ssh" => Some(Scheme::Ssh),
                _ => None,
            };
            if let Some(scheme) = scheme {
                match (r.get_str(19).try_into(), u16::try_from(r.get_i64(20)).ok().and_then(std::num::NonZeroU16::new)) {
                    (Ok(host), Some(port)) => {
                        // OpenSSH obtains keys from the current user's local configuration.
                        let password = if scheme == Scheme::Ssh { String::new() } else { r.get_str(30) };
                        let credentials = ProxyCredentials { username: r.get_str(29), password };
                        if !credentials.username.is_empty() || !credentials.password.is_empty() {
                            match credentials.validate(&scheme) {
                                Ok(()) => proxy_credentials = Some(credentials),
                                Err(error) => unsupported_options = error.into(),
                            }
                        }
                        proxy = Some(NativeProxy { scheme, host, port });
                    }
                    _ => unsupported_options = "代理地址或端口无效".into(),
                }
            }
        }
        let flags = r.get_str(21).split(',').map(str::trim).filter(|arg| {
                !arg.is_empty()
                    && *arg != "--disable-blink-features=AutomationControlled"
                    && *arg != "--disable-infobars"
            })
            .filter_map(|arg| crate::native_launch::WindowFlag::try_from(arg.to_owned()).ok())
            .collect::<Vec<_>>();
        let extra: serde_json::Value = serde_json::from_str(&r.get_str(37)).unwrap_or_default();
        let position_mode = r.get_str(33);
        Ok(Some(NativeWindowPlan {
            require_proxy_check: proxy.is_some() && r.get_bool(22),
            network_guard: crate::native_launch::NetworkGuard {
                previous_ip: (proxy.is_some() && r.get_bool(23)).then(|| r.get_str(25)),
                previous_country: (proxy.is_some() && r.get_bool(24)).then(|| r.get_str(26)),
            },
            profile_revision: r.get_str(27),
            pool_revision: r.get_str(28),
            seq: r.get_i64(0),
            profile_name: r.get_str(35),
            group_name: r.get_str(38),
            remark: r.get_str(39),
            proxy_method: r.get_i64(40),
            last_ip: r.get_str(25),
            last_country: r.get_str(41),
            core_version: r.get_str(1), url: r.get_str(2), unsupported_options, proxy,
            has_incompatible_fingerprint: false,
            fingerprint_json: r.get_str(36),
            username: extra.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            password: extra.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            fa_secret_key: extra.get("faSecretKey").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            legacy_cookie: extra.get("cookie").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            proxy_credentials, flags,
            platform: r.get_str(11),
            block_images: r.get_bool(12), restrict_autoplay: r.get_bool(13),
            disable_notifications: r.get_bool(14), disable_clipboard: r.get_bool(15),
            disable_translate_popup: r.get_bool(16), memory_saver: r.get_bool(17),
            disable_password_prompt: r.get_bool(31),
            background_mode: r.get_bool(32),
            block_geolocation: match position_mode.as_str() {
                "2" => Some(true),
                "0" | "1" => Some(false),
                _ => None,
            },
            geolocation_setting: match position_mode.as_str() {
                "1" => Some(1),
                "2" => Some(2),
                "0" => Some(3),
                _ => None,
            },
            do_not_track: match r.get_str(34).as_str() {
                "1" => Some(true),
                "0" | "2" => Some(false),
                _ => None,
            },
            size: [r.get_str(4).parse::<i32>().unwrap_or(1920).max(400), r.get_str(5).parse::<i32>().unwrap_or(1080).max(300)],
            mute_audio: r.get_bool(6), disable_gpu: r.get_bool(7),
            cleanup: crate::profile_cleanup::BeforeLaunchCleanup {
                cache: r.get_bool(8), cookies: r.get_bool(9), history: r.get_bool(10),
            },
        }))
    }

    pub fn load_team_hardware_signatures(
        &self,
        user: &UserAccount,
        exclude_id: Option<&str>,
    ) -> std::collections::HashMap<String, usize> {
        let mut counts = std::collections::HashMap::new();
        let mut params = vec![user.team_id.clone().into()];
        let mut sql = String::from(
            "SELECT fingerprint_json FROM profiles WHERE team_id = ? AND deleted_at = ''",
        );
        if let Some(ex) = exclude_id.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(" AND id != ?");
            params.push(ex.into());
        }
        if let Ok(rows) = self.conn.query(&sql, &params) {
            for r in rows {
                let raw = r.get_str(0);
                if let Ok(fp) = serde_json::from_str::<BrowserFingerPrint>(&raw) {
                    let sig = crate::fingerprint::hardware_signature(&fp);
                    if !sig.is_empty() {
                        *counts.entry(sig).or_insert(0) += 1;
                    }
                }
            }
        }
        counts
    }

    pub fn update_profile_fingerprint(&self, user: &UserAccount, id: &str, fp: &BrowserFingerPrint) -> Result<bool> {
        let mut params = vec![serde_json::to_string(fp)?.into(), id.into()];
        let scope = Self::profile_edit_scope(user, &mut params);
        let sql = format!("UPDATE profiles p SET fingerprint_json = ? WHERE p.id = ? AND p.deleted_at = '' AND {scope}");
        Ok(self.conn.execute(&sql, &params)? == 1)
    }

    pub fn update_profile_fingerprint_on_launch(&self, user: &UserAccount, id: &str, fp: &BrowserFingerPrint) -> Result<bool> {
        let mut params = vec![serde_json::to_string(fp)?.into(), id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let sql = format!("UPDATE profiles p SET fingerprint_json = ? WHERE p.id = ? AND p.deleted_at = '' AND {scope}");
        Ok(self.conn.execute(&sql, &params)? == 1)
    }

    pub fn save_profile(&self, profile: &BrowserProfile, actor: &UserAccount) -> Result<BrowserProfile> {
        anyhow::ensure!(!profile.id.trim().is_empty(), "更新窗口缺少 ID");
        self.update_profile(profile, actor, false)
    }

    pub fn save_ordinary_profile(&self, profile: &BrowserProfile, actor: &UserAccount) -> Result<BrowserProfile> {
        anyhow::ensure!(!profile.id.trim().is_empty(), "更新窗口缺少 ID");
        self.update_profile(profile, actor, true)
    }

    pub fn create_profile(&self, profile: &BrowserProfile, user: &UserAccount, prefix: Option<&str>) -> Result<BrowserProfile> {
        self.create_profiles(vec![profile.clone()], user, prefix, false)?
            .pop()
            .ok_or_else(|| anyhow::anyhow!("未确认窗口创建"))
    }

    pub(super) fn lock_profile_group(
        tx: &mut postgres::Transaction<'_>,
        actor: &UserAccount,
        group_id: &str,
    ) -> Result<Option<String>> {
        if group_id.is_empty() {
            return Ok(Some(String::new()));
        }
        use postgres::types::ToSql;
        let mut params = vec![group_id.into()];
        let scope = Self::group_access_scope(actor, &mut params);
        let sql = postgres_db::numbered_parameters(&format!(
            "SELECT g.group_name FROM groups g WHERE g.id=? AND {scope} FOR SHARE"
        ));
        let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
        Ok(tx.query_opt(&sql, &bound)?.map(|row| row.get(0)))
    }

    pub(super) fn lock_profile_proxy(
        tx: &mut postgres::Transaction<'_>,
        actor: &UserAccount,
        id: &str,
    ) -> Result<Option<postgres::Row>> {
        Ok(tx.query_opt(
            "SELECT proxy_type, host, port, proxy_user_name, proxy_password, enable_socks5_udp
             FROM proxies
             WHERE id=$1 AND team_id=$2 AND ($3::bigint <= 2 OR is_public=1)
             FOR SHARE",
            &[&id, &actor.team_id, &actor.user_type],
        )?)
    }

    pub(super) fn check_profile_quota_locked(
        tx: &mut postgres::Transaction<'_>,
        actor: &UserAccount,
        add_count: i64,
    ) -> Result<()> {
        if actor.user_type == 1 || actor.max_browsers <= 0 {
            return Ok(());
        }
        let current: i64 = tx
            .query_one("SELECT COUNT(*) FROM profiles WHERE owner_id=$1 AND deleted_at=''", &[&actor.id])?
            .try_get(0)?;
        anyhow::ensure!(
            current.saturating_add(add_count) <= actor.max_browsers,
            "已超出可创建浏览器窗口额度（已用 {} / 总额度 {}）",
            current,
            actor.max_browsers,
        );
        Ok(())
    }

    fn profile_extra(profile: &BrowserProfile) -> String {
        serde_json::json!({
            "tags": profile.tags,
            "username": profile.username,
            "password": profile.password,
            "faSecretKey": profile.fa_secret_key,
            "allowMultiOpen": profile.allow_multi_open,
            "cookie": profile.cookie
        })
        .to_string()
    }

    fn normalize_profile_proxy(
        proxy_method: &mut i64,
        proxy_id: &mut String,
        proxy_type: &mut String,
        host: &mut String,
        port: &mut i64,
        user: &mut String,
        pass: &mut String,
        udp: &mut bool,
    ) {
        let trimmed_id = proxy_id.trim();
        if *proxy_method == 3 {
            if trimmed_id.is_empty() {
                *proxy_method = 2;
                proxy_id.clear();
                *proxy_type = "noproxy".into();
                host.clear();
                *port = 0;
                user.clear();
                pass.clear();
                *udp = false;
            } else if trimmed_id.len() != proxy_id.len() {
                *proxy_id = trimmed_id.to_owned();
            }
        } else {
            proxy_id.clear();
            if proxy_type.trim().is_empty() || proxy_type.trim().eq_ignore_ascii_case("noproxy") {
                *proxy_type = "noproxy".into();
                host.clear();
                *port = 0;
                user.clear();
                pass.clear();
                *udp = false;
            }
        }
    }

    pub(super) fn create_profiles(
        &self,
        mut profiles: Vec<BrowserProfile>,
        actor: &UserAccount,
        prefix: Option<&str>,
        require_unbound_proxies: bool,
    ) -> Result<Vec<BrowserProfile>> {
        anyhow::ensure!(profiles.iter().all(|profile| profile.id.trim().is_empty()), "新建窗口不应指定已有 ID");
        if profiles.is_empty() {
            return Ok(profiles);
        }
        for profile in &mut profiles {
            Self::normalize_profile_proxy(
                &mut profile.proxy_method,
                &mut profile.proxy_id,
                &mut profile.proxy_type,
                &mut profile.host,
                &mut profile.port,
                &mut profile.proxy_user_name,
                &mut profile.proxy_password,
                &mut profile.enable_socks5_udp,
            );
        }
        let actor = actor.clone();
        let prefix = prefix.map(str::to_owned);
        let count = i64::try_from(profiles.len())?;
        self.conn.run(move |client| {
            let mut tx = client.transaction()?;
            let mut groups = BTreeMap::new();
            for group_id in profiles.iter().map(|profile| profile.group_id.as_str()).collect::<BTreeSet<_>>() {
                let name = Self::lock_profile_group(&mut tx, &actor, group_id)?
                    .ok_or_else(|| anyhow::anyhow!("分组不存在或无权使用"))?;
                groups.insert(group_id.to_owned(), name);
            }
            // Serialize allocation and quota checks across backend instances. Proxy
            // writers also acquire a lock on profiles before changing bound rows.
            tx.batch_execute("LOCK TABLE profiles IN SHARE ROW EXCLUSIVE MODE")?;
            Self::check_profile_quota_locked(&mut tx, &actor, count)?;
            let mut proxies = BTreeMap::new();
            for id in profiles.iter()
                .filter(|profile| profile.proxy_method == 3 && !profile.proxy_id.is_empty())
                .map(|profile| profile.proxy_id.as_str())
                .collect::<BTreeSet<_>>()
            {
                let proxy = Self::lock_profile_proxy(&mut tx, &actor, id)?
                    .ok_or_else(|| anyhow::anyhow!("绑定代理不存在或无权使用"))?;
                if require_unbound_proxies {
                    let bound = tx.query_opt(
                        "SELECT 1 FROM profiles WHERE proxy_method=3 AND proxy_id=$1 AND team_id=$2 AND deleted_at='' LIMIT 1",
                        &[&id, &actor.team_id],
                    )?;
                    anyhow::ensure!(bound.is_none(), "选中的未绑定代理已被占用，请刷新后重试");
                }
                proxies.insert(id.to_owned(), proxy);
            }
            let max_seq: i64 = tx.query_one("SELECT COALESCE(MAX(seq), 0) FROM profiles", &[])?.try_get(0)?;
            anyhow::ensure!(max_seq.checked_add(count).is_some(), "窗口序号已用完");
            let insert = tx.prepare(
                "INSERT INTO profiles (
                    id, seq, group_id, name, remark, platform, url, proxy_method, proxy_id,
                    proxy_type, host, port, proxy_user_name, proxy_password, enable_socks5_udp,
                    last_ip, last_country, last_country_code, stop_while_net_error,
                    stop_while_ip_change, stop_while_country_change, clear_cache_files_before_launch,
                    fingerprint_json, created_time, last_open_time, extra_json, team_id, owner_id
                 ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,
                           $19,$20,$21,$22,$23,$24,'',$25,$26,$27)",
            )?;
            let created_time = now_str();
            for (offset, profile) in (1..=count).zip(profiles.iter_mut()) {
                profile.id = Uuid::new_v4().simple().to_string();
                profile.seq = max_seq + offset;
                if let Some(prefix) = &prefix {
                    profile.name = format!("{prefix}_{}", profile.seq);
                } else if profile.name.trim().is_empty() {
                    profile.name = format!("窗口 {}", profile.seq);
                }
                profile.group_name = groups[&profile.group_id].clone();
                if profile.proxy_method == 3 {
                    if let Some(proxy) = proxies.get(&profile.proxy_id) {
                        profile.proxy_type = proxy.try_get(0)?;
                        profile.host = proxy.try_get(1)?;
                        profile.port = proxy.try_get(2)?;
                        profile.proxy_user_name = proxy.try_get(3)?;
                        profile.proxy_password = proxy.try_get(4)?;
                        profile.enable_socks5_udp = proxy.try_get::<_, i64>(5)? != 0;
                    }
                }
                profile.created_time.clone_from(&created_time);
                profile.last_open_time.clear();
                profile.owner_id.clone_from(&actor.id);
                profile.owner_name.clone_from(&actor.username);
                profile.status = 0;
                profile.is_favorite = false;
                profile.is_shared = false;
                profile.sort_num = 0;
                let fp = serde_json::to_string(&profile.browser_finger_print)?;
                let extra = Self::profile_extra(profile);
                tx.execute(&insert, &[
                    &profile.id, &profile.seq, &profile.group_id, &profile.name, &profile.remark,
                    &profile.platform, &profile.url, &profile.proxy_method, &profile.proxy_id,
                    &profile.proxy_type, &profile.host, &profile.port, &profile.proxy_user_name,
                    &profile.proxy_password, &i64::from(profile.enable_socks5_udp), &profile.last_ip,
                    &profile.last_country, &profile.last_country_code, &i64::from(profile.stop_while_net_error),
                    &i64::from(profile.stop_while_ip_change), &i64::from(profile.stop_while_country_change),
                    &i64::from(profile.clear_cache_files_before_launch), &fp, &created_time, &extra,
                    &actor.team_id, &actor.id,
                ])?;
            }
            tx.commit()?;
            Ok(profiles)
        })
    }

    fn update_profile(&self, profile: &BrowserProfile, actor: &UserAccount, ordinary: bool) -> Result<BrowserProfile> {
        let id = profile.id.clone();

        // Resolve proxy details if bound to proxy pool
        let (mut proxy_method, mut proxy_id, mut p_type, mut host, mut port, mut user, mut pass, mut udp) = (
            profile.proxy_method,
            profile.proxy_id.clone(),
            profile.proxy_type.clone(),
            profile.host.clone(),
            profile.port,
            profile.proxy_user_name.clone(),
            profile.proxy_password.clone(),
            profile.enable_socks5_udp,
        );
        Self::normalize_profile_proxy(
            &mut proxy_method,
            &mut proxy_id,
            &mut p_type,
            &mut host,
            &mut port,
            &mut user,
            &mut pass,
            &mut udp,
        );
        if proxy_method == 3 && !proxy_id.is_empty() {
            let px = self.bound_proxy(actor, &proxy_id)?;
            p_type = px.proxy_type;
            host = px.host;
            port = px.port;
            user = px.proxy_user_name;
            pass = px.proxy_password;
            udp = px.enable_socks5_udp;
        }
        let (fp_json, extra_json, fp_value, extra_value, preferences_guard) = if ordinary {
            // Update only controls the ordinary editor can change. Keep historical
            // fields in the same row even if the new shell does not expose them.
            let fp = "COALESCE(NULLIF(NULLIF(p.fingerprint_json,''),'null'),'{}')::jsonb";
            let extra = "COALESCE(NULLIF(NULLIF(p.extra_json,''),'null'),'{}')::jsonb";
            (
                profile.browser_finger_print.ordinary_preferences().to_string(),
                serde_json::json!({"tags": profile.tags}).to_string(),
                format!("({fp} || ?::text::jsonb)::text"),
                format!("({extra} || ?::text::jsonb)::text"),
                format!(" AND jsonb_typeof({fp})='object' AND jsonb_typeof({extra})='object'"),
            )
        } else {
            (
                serde_json::to_string(&profile.browser_finger_print)?,
                Self::profile_extra(profile),
                "?".into(),
                "?".into(),
                String::new(),
            )
        };
        let mut params = vec![
            profile.group_id.clone().into(),
            profile.name.clone().into(),
            profile.remark.clone().into(),
            profile.platform.clone().into(),
            profile.url.clone().into(),
            proxy_method.into(),
            proxy_id.into(),
            p_type.into(),
            host.into(),
            port.into(),
            user.into(),
            pass.into(),
            udp.into(),
            profile.stop_while_net_error.into(),
            profile.stop_while_ip_change.into(),
            profile.stop_while_country_change.into(),
            profile.clear_cache_files_before_launch.into(),
            fp_json.into(),
            extra_json.into(),
            id.clone().into(),
        ];
        let scope = Self::profile_edit_scope(actor, &mut params);
        let sql = format!("UPDATE profiles p SET
                group_id=?, name=?, remark=?, platform=?, url=?, proxy_method=?, proxy_id=?,
                proxy_type=?, host=?, port=?, proxy_user_name=?, proxy_password=?, enable_socks5_udp=?,
                stop_while_net_error=?, stop_while_ip_change=?, stop_while_country_change=?,
                clear_cache_files_before_launch=?, fingerprint_json={fp_value}, extra_json={extra_value}
             WHERE p.id=? AND p.deleted_at='' AND {scope}{preferences_guard}");
        let actor = actor.clone();
        let group_id = profile.group_id.clone();
        self.conn.run(move |client| {
            use postgres::types::ToSql;

            let mut tx = client.transaction()?;
            let mut sql = sql;
            // Shared windows may already belong to a group the editor cannot assign.
            if Self::lock_profile_group(&mut tx, &actor, &group_id)?.is_none() {
                sql.push_str(" AND p.group_id=?");
                params.push(group_id.into());
            }
            let sql = postgres_db::numbered_parameters(&sql);
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            let changed = tx.execute(&sql, &bound)?;
            anyhow::ensure!(changed == 1, "窗口已删除，或无权编辑窗口或分组");
            tx.commit()?;
            Ok(())
        })?;
        self.get_profile(&id)?.ok_or_else(|| anyhow::anyhow!("窗口已删除"))
    }

    pub fn update_profile_group(&self, actor: &UserAccount, ids: &[String], group_id: &str) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let actor = actor.clone();
        let mut params = vec![group_id.into(), serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(&actor, &mut params);
        let sql = postgres_db::numbered_parameters(&format!(
            "UPDATE profiles p SET group_id=?
             WHERE p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb))
               AND p.deleted_at='' AND {scope}"
        ));
        let expected = ids.iter().collect::<std::collections::HashSet<_>>().len() as u64;
        let group_id = group_id.to_owned();
        self.conn.run(move |client| {
            use postgres::types::ToSql;

            let mut tx = client.transaction()?;
            anyhow::ensure!(Self::lock_profile_group(&mut tx, &actor, &group_id)?.is_some(), "分组不存在或无权使用");
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            let changed = tx.execute(&sql, &bound)?;
            anyhow::ensure!(changed == expected, "所选窗口已删除或无权编辑");
            tx.commit()?;
            Ok(())
        })
    }

    pub fn update_profile_remark(&self, actor: &UserAccount, ids: &[String], remark: &str) -> Result<()> {
        let expected = ids.iter().collect::<std::collections::HashSet<_>>().len();
        let updated = self.update_profile_remarks(actor, ids, remark, false, true)?;
        anyhow::ensure!(updated == expected, "所选窗口已删除或无权编辑");
        Ok(())
    }

    pub fn update_profile_proxy(
        &self,
        actor: &UserAccount,
        ids: &[String],
        proxy_method: i64,
        proxy_id: &str,
        proxy_type: &str,
        host: &str,
        port: i64,
        user: &str,
        pass: &str,
        udp: bool,
    ) -> Result<()> {
        let (mut pm, mut pid, mut pt, mut h, mut po, mut u, mut pa, mut ud) = (
            proxy_method,
            proxy_id.to_string(),
            proxy_type.to_string(),
            host.to_string(),
            port,
            user.to_string(),
            pass.to_string(),
            udp,
        );
        Self::normalize_profile_proxy(
            &mut pm, &mut pid, &mut pt, &mut h, &mut po, &mut u, &mut pa, &mut ud,
        );
        if pm == 3 && !pid.is_empty() {
            let px = self.bound_proxy(actor, &pid)?;
            pt = px.proxy_type;
            h = px.host;
            po = px.port;
            u = px.proxy_user_name;
            pa = px.proxy_password;
            ud = px.enable_socks5_udp;
        }
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(actor, &mut params);
        let sql = format!("WITH requested AS (SELECT DISTINCT jsonb_array_elements_text(?::text::jsonb) AS id),
            allowed AS (SELECT p.id FROM profiles p JOIN requested r ON r.id=p.id
                        WHERE p.deleted_at='' AND {scope} FOR UPDATE OF p)
            UPDATE profiles SET proxy_method=?, proxy_id=?, proxy_type=?, host=?, port=?,
                proxy_user_name=?, proxy_password=?, enable_socks5_udp=?
            WHERE id IN (SELECT id FROM allowed)
              AND (SELECT COUNT(*) FROM allowed) = (SELECT COUNT(*) FROM requested)");
        let values: [postgres_db::SqlVal; 8] = [pm.into(), pid.into(), pt.into(), h.into(),
            po.into(), u.into(), pa.into(), ud.into()];
        params.extend(values);
        let changed = self.conn.execute(&sql, &params)?;
        anyhow::ensure!(ids.is_empty() || changed > 0, "所选窗口已删除或无权编辑");
        Ok(())
    }

    pub fn bound_proxy(&self, user: &UserAccount, id: &str) -> Result<ProxyItem> {
        self.read_proxy(id, user)?.ok_or_else(|| anyhow::anyhow!("绑定代理不存在或无权使用"))
    }

    pub fn update_profile_last_ip(&self, user: &UserAccount, id: &str, ip: &str, country: &str,
        country_code: &str, expected: Option<&NativeWindowPlan>) -> Result<Option<(String, String, String)>> {
        let mut params = vec![ip.into(), country.into(), country_code.into(), id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let mut sql = format!("UPDATE profiles p SET last_ip=COALESCE(NULLIF(?, ''),p.last_ip),
            last_country=COALESCE(NULLIF(?, ''),p.last_country),
            last_country_code=COALESCE(NULLIF(?, ''),p.last_country_code)
            WHERE p.id=? AND p.deleted_at='' AND {scope}");
        if let Some(plan) = expected {
            // The checked endpoint may be bound through a separately edited pool row.
            sql.push_str(" AND p.xmin::text=? AND COALESCE((SELECT px.xmin::text FROM proxies px
                WHERE p.proxy_method=3 AND px.id=p.proxy_id AND px.team_id=p.team_id FOR SHARE), '')=?");
            params.push(plan.profile_revision.clone().into());
            params.push(plan.pool_revision.clone().into());
        }
        sql.push_str(" RETURNING p.last_ip, p.last_country, p.last_country_code");
        Ok(self.conn.query_one(&sql, &params)?.map(|r| (r.get_str(0), r.get_str(1), r.get_str(2))))
    }

    pub fn record_profile_open(&self, id: &str) -> Result<()> {
        let now = now_str();
        self.conn.execute(
            "WITH opened AS (UPDATE profiles SET last_open_time = ? WHERE id = ? RETURNING id, last_open_time)
             INSERT INTO open_logs (profile_id, opened_time) SELECT id, last_open_time FROM opened",
            &[now.into(), id.into()],
        )?;
        Ok(())
    }

    pub fn visible_profile_ids(&self, user: &UserAccount, ids: &[String], include_recycled: bool) -> Result<Vec<String>> {
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let active = if include_recycled { "" } else { "AND p.deleted_at=''" };
        let sql = format!("SELECT p.id FROM profiles p JOIN (
            SELECT id, MIN(ord) AS first_pos FROM jsonb_array_elements_text(?::text::jsonb)
            WITH ORDINALITY AS selection(id, ord) GROUP BY id
        ) requested ON requested.id=p.id WHERE {scope} {active} ORDER BY requested.first_pos");
        Ok(self.conn.query(&sql, &params)?.into_iter().map(|row| row.get_str(0)).collect())
    }

    pub fn editable_profile_ids(&self, user: &UserAccount, ids: &[String], include_recycled: bool) -> Result<Vec<String>> {
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(user, &mut params);
        let active = if include_recycled { "" } else { "AND p.deleted_at=''" };
        let sql = format!("SELECT p.id FROM profiles p JOIN (
            SELECT id, MIN(ord) AS first_pos FROM jsonb_array_elements_text(?::text::jsonb)
            WITH ORDINALITY AS selection(id, ord) GROUP BY id
        ) requested ON requested.id=p.id WHERE {scope} {active} ORDER BY requested.first_pos");
        Ok(self.conn.query(&sql, &params)?.into_iter().map(|row| row.get_str(0)).collect())
    }

    pub fn delete_profiles(&self, user: &UserAccount, ids: &[String]) -> Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut params = vec![serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(user, &mut params);
        let filter = format!("p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb)) AND {scope} AND p.deleted_at=''");
        self.delete_matching_profiles(&filter, &params)
    }

    fn delete_matching_profiles(&self, filter: &str, params: &[postgres_db::SqlVal]) -> Result<Vec<String>> {
        let sql = format!(
            "WITH removed AS (
                 DELETE FROM profiles p WHERE {filter} RETURNING p.id
             ), cleared_bounds AS (
                 DELETE FROM window_bounds WHERE profile_id IN (SELECT id FROM removed)
             ), cleared_shares AS (
                 DELETE FROM profile_shares WHERE profile_id IN (SELECT id FROM removed)
             )
             SELECT id FROM removed"
        );
        Ok(self.conn.query(&sql, params)?.into_iter().map(|r| r.get_str(0)).collect())
    }

    // ==================== WINDOW BOUNDS ====================

    pub fn save_window_bounds(&self, b: &WindowBoundsRecord) -> Result<()> {
        let now = now_str();
        self.conn.execute(
            "INSERT INTO window_bounds (profile_id, left_pos, top_pos, width, height, updated_time)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(profile_id) DO UPDATE SET
                left_pos=excluded.left_pos, top_pos=excluded.top_pos,
                width=excluded.width, height=excluded.height, updated_time=excluded.updated_time",
            &[
                b.profile_id.clone().into(),
                b.left.into(),
                b.top.into(),
                b.width.into(),
                b.height.into(),
                now.into(),
            ],
        )?;
        Ok(())
    }

    pub fn get_window_bounds(&self, profile_id: &str) -> Result<Option<WindowBoundsRecord>> {
        let row = self.conn.query_one(
            "SELECT profile_id, left_pos, top_pos, width, height FROM window_bounds WHERE profile_id = ?",
            &[profile_id.into()],
        )?;
        Ok(row.map(|r| WindowBoundsRecord {
            profile_id: r.get_str(0),
            left: r.get_i64(1) as i32,
            top: r.get_i64(2) as i32,
            width: r.get_i64(3) as i32,
            height: r.get_i64(4) as i32,
        }))
    }

    // ==================== STATS ====================

    pub fn get_stats(&self, opened_count: i64) -> Result<DashboardStats> {
        let total_profiles = self
            .conn
            .query_one("SELECT COUNT(*) FROM profiles WHERE deleted_at = ''", &[])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let total_opens = self.conn.query_one("SELECT COUNT(*) FROM open_logs", &[])?.map(|r| r.get_i64(0)).unwrap_or(0);
        let today = format!("{}%", today_prefix());
        let today_opens = self
            .conn
            .query_one("SELECT COUNT(*) FROM open_logs WHERE opened_time ILIKE ?", &[today.into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let total_groups = self.conn.query_one("SELECT COUNT(*) FROM groups", &[])?.map(|r| r.get_i64(0)).unwrap_or(0);
        let total_proxies = self.conn.query_one("SELECT COUNT(*) FROM proxies", &[])?.map(|r| r.get_i64(0)).unwrap_or(0);

        Ok(DashboardStats {
            total_profiles,
            total_opens,
            today_opens,
            opened_count,
            total_groups,
            total_proxies,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Database;

    #[test]
    fn empty_pool_proxy_normalizes_to_direct() {
        let mut method = 3;
        let mut proxy_id = "   ".to_string();
        let mut proxy_type = "http".to_string();
        let mut host = "1.2.3.4".to_string();
        let mut port = 8080;
        let mut user = "u".to_string();
        let mut pass = "p".to_string();
        let mut udp = true;

        Database::normalize_profile_proxy(
            &mut method,
            &mut proxy_id,
            &mut proxy_type,
            &mut host,
            &mut port,
            &mut user,
            &mut pass,
            &mut udp,
        );

        assert_eq!(method, 2);
        assert_eq!(proxy_id, "");
        assert_eq!(proxy_type, "noproxy");
        assert_eq!(host, "");
        assert_eq!(port, 0);
        assert_eq!(user, "");
        assert_eq!(pass, "");
        assert!(!udp);
    }

    #[test]
    fn custom_noproxy_clears_stale_proxy_fields() {
        let mut method = 2;
        let mut proxy_id = "stale-id".to_string();
        let mut proxy_type = "NoProxy".to_string();
        let mut host = "1.2.3.4".to_string();
        let mut port = 8080;
        let mut user = "u".to_string();
        let mut pass = "p".to_string();
        let mut udp = true;

        Database::normalize_profile_proxy(
            &mut method,
            &mut proxy_id,
            &mut proxy_type,
            &mut host,
            &mut port,
            &mut user,
            &mut pass,
            &mut udp,
        );

        assert_eq!(method, 2);
        assert_eq!(proxy_id, "");
        assert_eq!(proxy_type, "noproxy");
        assert_eq!(host, "");
        assert_eq!(port, 0);
        assert_eq!(user, "");
        assert_eq!(pass, "");
        assert!(!udp);
    }

    #[test]
    fn bound_pool_proxy_keeps_trimmed_id() {
        let mut method = 3;
        let mut proxy_id = " px-123 ".to_string();
        let mut proxy_type = "noproxy".to_string();
        let mut host = String::new();
        let mut port = 0;
        let mut user = String::new();
        let mut pass = String::new();
        let mut udp = false;

        Database::normalize_profile_proxy(
            &mut method,
            &mut proxy_id,
            &mut proxy_type,
            &mut host,
            &mut port,
            &mut user,
            &mut pass,
            &mut udp,
        );

        assert_eq!(method, 3);
        assert_eq!(proxy_id, "px-123");
    }

    #[test]
    fn custom_proxy_clears_stale_pool_id_only() {
        let mut method = 2;
        let mut proxy_id = "stale-id".to_string();
        let mut proxy_type = "socks5".to_string();
        let mut host = "10.0.0.1".to_string();
        let mut port = 1080;
        let mut user = "alice".to_string();
        let mut pass = "secret".to_string();
        let mut udp = true;

        Database::normalize_profile_proxy(
            &mut method,
            &mut proxy_id,
            &mut proxy_type,
            &mut host,
            &mut port,
            &mut user,
            &mut pass,
            &mut udp,
        );

        assert_eq!(method, 2);
        assert_eq!(proxy_id, "");
        assert_eq!(proxy_type, "socks5");
        assert_eq!(host, "10.0.0.1");
        assert_eq!(port, 1080);
        assert_eq!(user, "alice");
        assert_eq!(pass, "secret");
        assert!(udp);
    }
}
