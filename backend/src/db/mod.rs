pub mod sqlite_ffi;
mod batch;
mod extensions;
mod logs;
mod recycle;
mod team;
mod todos;
mod v2;

use crate::models::*;
use anyhow::Result;
use chrono::Local;
use sqlite_ffi::{SqlRow, SqlVal, SqliteConn};
use std::collections::HashMap;
use std::path::Path;
use uuid::Uuid;

pub struct Database {
    conn: SqliteConn,
}

fn now_str() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn today_prefix() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = SqliteConn::open(&db_path.to_string_lossy())?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS groups (
                id TEXT PRIMARY KEY,
                group_name TEXT NOT NULL,
                sort_num INTEGER NOT NULL DEFAULT 0,
                remark TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                updated_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS proxies (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                proxy_type TEXT NOT NULL DEFAULT 'socks5',
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                proxy_user_name TEXT NOT NULL DEFAULT '',
                proxy_password TEXT NOT NULL DEFAULT '',
                enable_socks5_udp INTEGER NOT NULL DEFAULT 0,
                last_ip TEXT NOT NULL DEFAULT '',
                country_name TEXT NOT NULL DEFAULT '',
                country_code TEXT NOT NULL DEFAULT '',
                city TEXT NOT NULL DEFAULT '',
                time_zone TEXT NOT NULL DEFAULT '',
                latitude REAL,
                longitude REAL,
                languages TEXT NOT NULL DEFAULT '',
                latency_ms INTEGER,
                status INTEGER NOT NULL DEFAULT 0,
                remark TEXT NOT NULL DEFAULT '',
                checked_time TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                seq INTEGER NOT NULL UNIQUE,
                group_id TEXT NOT NULL DEFAULT '',
                name TEXT NOT NULL DEFAULT '',
                remark TEXT NOT NULL DEFAULT '',
                platform TEXT NOT NULL DEFAULT '',
                url TEXT NOT NULL DEFAULT '',
                proxy_method INTEGER NOT NULL DEFAULT 2,
                proxy_id TEXT NOT NULL DEFAULT '',
                proxy_type TEXT NOT NULL DEFAULT 'noproxy',
                host TEXT NOT NULL DEFAULT '',
                port INTEGER NOT NULL DEFAULT 0,
                proxy_user_name TEXT NOT NULL DEFAULT '',
                proxy_password TEXT NOT NULL DEFAULT '',
                enable_socks5_udp INTEGER NOT NULL DEFAULT 0,
                last_ip TEXT NOT NULL DEFAULT '',
                last_country TEXT NOT NULL DEFAULT '',
                last_country_code TEXT NOT NULL DEFAULT '',
                stop_while_net_error INTEGER NOT NULL DEFAULT 0,
                stop_while_ip_change INTEGER NOT NULL DEFAULT 0,
                stop_while_country_change INTEGER NOT NULL DEFAULT 0,
                clear_cache_files_before_launch INTEGER NOT NULL DEFAULT 0,
                fingerprint_json TEXT NOT NULL,
                created_time TEXT NOT NULL,
                last_open_time TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS window_bounds (
                profile_id TEXT PRIMARY KEY,
                left_pos INTEGER NOT NULL,
                top_pos INTEGER NOT NULL,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                updated_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                config_name TEXT PRIMARY KEY,
                config_value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS open_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                profile_id TEXT NOT NULL,
                opened_time TEXT NOT NULL
            );
            "#,
        )?;
        // Safe additive migrations for extra profile fields, recycle bin, favorites, sort, proxy & user quotas
        for stmt in [
            "ALTER TABLE profiles ADD COLUMN extra_json TEXT NOT NULL DEFAULT '{}';",
            "ALTER TABLE profiles ADD COLUMN deleted_at TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE profiles ADD COLUMN deleted_by TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE profiles ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0;",
            "ALTER TABLE profiles ADD COLUMN sort_num INTEGER NOT NULL DEFAULT 0;",
            "ALTER TABLE proxies ADD COLUMN is_public INTEGER NOT NULL DEFAULT 1;",
            "ALTER TABLE proxies ADD COLUMN allow_member_edit INTEGER NOT NULL DEFAULT 0;",
            "ALTER TABLE proxies ADD COLUMN tags TEXT NOT NULL DEFAULT '';",
        ] {
            let _ = self.conn.exec_batch(stmt);
        }
        self.init_team_schema()?;
        self.init_logs_schema()?;
        self.init_extensions_schema()?;
        self.init_batch_schema()?;
        self.init_todos_schema()?;
        self.init_v2_schema()?;
        Ok(())
    }

    // ==================== SETTINGS ====================

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_one(
                "SELECT config_value FROM settings WHERE config_name = ?",
                &[key.into()],
            )
            .ok()
            .flatten()
            .map(|r| r.get_str(0))
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (config_name, config_value) VALUES (?, ?)
             ON CONFLICT(config_name) DO UPDATE SET config_value = excluded.config_value",
            &[key.into(), value.into()],
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn get_all_settings(&self) -> Result<HashMap<String, String>> {
        let rows = self.conn.query("SELECT config_name, config_value FROM settings", &[])?;
        let mut map = HashMap::new();
        for r in rows {
            map.insert(r.get_str(0), r.get_str(1));
        }
        Ok(map)
    }

    pub fn get_scoped_setting(&self, team: Option<&str>, key: &str) -> Option<String> {
        match team {
            Some(team_id) => self.get_setting(&format!("team:{team_id}:{key}")),
            None => self.get_setting(key),
        }
    }

    pub fn set_scoped_setting(&self, team: Option<&str>, key: &str, value: &str) -> Result<()> {
        match team {
            Some(team_id) => self.set_setting(&format!("team:{team_id}:{key}"), value),
            None => self.set_setting(key, value),
        }
    }

    pub fn get_app_settings(&self, default_cache_dir: &str, default_kernel_path: &str) -> AppSettings {
        self.get_scoped_app_settings(None, default_cache_dir, default_kernel_path)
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

    pub fn list_groups(&self, page: i64, page_size: i64, keyword: &str) -> Result<(Vec<Group>, i64)> {
        let kw = format!("%{}%", keyword.trim());
        let total = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM groups WHERE group_name LIKE ? OR remark LIKE ?",
                &[kw.clone().into(), kw.clone().into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let offset = (page.max(0)) * page_size.max(1);
        let rows = self.conn.query(
            "SELECT g.id, g.group_name, g.sort_num, g.remark, g.created_time, g.updated_time,
                    (SELECT COUNT(*) FROM profiles p WHERE p.group_id = g.id) AS profile_count
             FROM groups g
             WHERE g.group_name LIKE ? OR g.remark LIKE ?
             ORDER BY g.sort_num ASC, g.created_time DESC
             LIMIT ? OFFSET ?",
            &[kw.clone().into(), kw.into(), page_size.max(1).into(), offset.into()],
        )?;

        let list = rows
            .into_iter()
            .map(|r| Group {
                id: r.get_str(0),
                group_name: r.get_str(1),
                sort_num: r.get_i64(2),
                remark: r.get_str(3),
                created_time: r.get_str(4),
                updated_time: r.get_str(5),
                profile_count: r.get_i64(6),
            })
            .collect();
        Ok((list, total))
    }

    pub fn get_group(&self, id: &str) -> Result<Option<Group>> {
        let row = self.conn.query_one(
            "SELECT g.id, g.group_name, g.sort_num, g.remark, g.created_time, g.updated_time,
                    (SELECT COUNT(*) FROM profiles p WHERE p.group_id = g.id) AS profile_count
             FROM groups g WHERE g.id = ?",
            &[id.into()],
        )?;
        Ok(row.map(|r| Group {
            id: r.get_str(0),
            group_name: r.get_str(1),
            sort_num: r.get_i64(2),
            remark: r.get_str(3),
            created_time: r.get_str(4),
            updated_time: r.get_str(5),
            profile_count: r.get_i64(6),
        }))
    }

    pub fn add_group(&self, group_name: &str, sort_num: i64, remark: &str) -> Result<Group> {
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO groups (id, group_name, sort_num, remark, created_time, updated_time)
             VALUES (?, ?, ?, ?, ?, ?)",
            &[
                id.clone().into(),
                group_name.into(),
                sort_num.into(),
                remark.into(),
                now.clone().into(),
                now.clone().into(),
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

    pub fn edit_group(&self, id: &str, group_name: &str, sort_num: i64, remark: &str) -> Result<Option<Group>> {
        let now = now_str();
        self.conn.execute(
            "UPDATE groups SET group_name = ?, sort_num = ?, remark = ?, updated_time = ? WHERE id = ?",
            &[
                group_name.into(),
                sort_num.into(),
                remark.into(),
                now.into(),
                id.into(),
            ],
        )?;
        self.get_group(id)
    }

    pub fn delete_group(&self, id: &str) -> Result<()> {
        self.conn.execute("UPDATE profiles SET group_id = '' WHERE group_id = ?", &[id.into()])?;
        self.conn.execute("DELETE FROM groups WHERE id = ?", &[id.into()])?;
        Ok(())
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
            is_public: true,
            allow_member_edit: false,
            tags: String::new(),
        }
    }

    pub fn list_proxies(&self, page: i64, page_size: i64, keyword: &str, proxy_type: &str) -> Result<(Vec<ProxyItem>, i64)> {
        let mut where_parts = vec!["1=1".to_string()];
        let mut params: Vec<SqlVal> = Vec::new();
        if !keyword.trim().is_empty() {
            where_parts.push("(p.host LIKE ? OR p.name LIKE ? OR p.remark LIKE ? OR p.last_ip LIKE ? OR p.country_name LIKE ?)".to_string());
            let kw = format!("%{}%", keyword.trim());
            for _ in 0..5 {
                params.push(kw.clone().into());
            }
        }
        if !proxy_type.trim().is_empty() && proxy_type != "all" {
            where_parts.push("p.proxy_type = ?".to_string());
            params.push(proxy_type.into());
        }
        let where_sql = where_parts.join(" AND ");
        let count_sql = format!("SELECT COUNT(*) FROM proxies p WHERE {}", where_sql);
        let total = self
            .conn
            .query_one(&count_sql, &params)?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let offset = page.max(0) * page_size.max(1);
        let mut list_params = params;
        list_params.push(page_size.max(1).into());
        list_params.push(offset.into());

        let sql = format!(
            "SELECT p.id, p.name, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.country_name, p.country_code, p.city, p.time_zone,
                    p.latitude, p.longitude, p.languages, p.latency_ms, p.status, p.remark,
                    p.checked_time, p.created_time,
                    (SELECT COUNT(*) FROM profiles b WHERE b.proxy_id = p.id) AS bound_count
             FROM proxies p
             WHERE {}
             ORDER BY p.created_time DESC
             LIMIT ? OFFSET ?",
            where_sql
        );
        let rows = self.conn.query(&sql, &list_params)?;
        Ok((rows.into_iter().map(Self::row_to_proxy).collect(), total))
    }

    pub fn get_proxy(&self, id: &str) -> Result<Option<ProxyItem>> {
        let row = self.conn.query_one(
            "SELECT p.id, p.name, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.country_name, p.country_code, p.city, p.time_zone,
                    p.latitude, p.longitude, p.languages, p.latency_ms, p.status, p.remark,
                    p.checked_time, p.created_time,
                    (SELECT COUNT(*) FROM profiles b WHERE b.proxy_id = p.id) AS bound_count
             FROM proxies p WHERE p.id = ?",
            &[id.into()],
        )?;
        Ok(row.map(Self::row_to_proxy))
    }

    pub fn add_proxy(&self, item: &ProxyItem) -> Result<ProxyItem> {
        let id = if item.id.is_empty() {
            Uuid::new_v4().simple().to_string()
        } else {
            item.id.clone()
        };
        let now = now_str();
        self.conn.execute(
            "INSERT INTO proxies (id, name, proxy_type, host, port, proxy_user_name, proxy_password,
                                  enable_socks5_udp, last_ip, country_name, country_code, city, time_zone,
                                  latitude, longitude, languages, latency_ms, status, remark, checked_time, created_time)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
                now.into(),
            ],
        )?;
        Ok(self.get_proxy(&id)?.unwrap())
    }

    pub fn update_proxy(&self, item: &ProxyItem) -> Result<Option<ProxyItem>> {
        self.conn.execute(
            "UPDATE proxies SET name=?, proxy_type=?, host=?, port=?, proxy_user_name=?, proxy_password=?,
                                enable_socks5_udp=?, remark=?
             WHERE id=?",
            &[
                item.name.clone().into(),
                item.proxy_type.clone().into(),
                item.host.clone().into(),
                item.port.into(),
                item.proxy_user_name.clone().into(),
                item.proxy_password.clone().into(),
                item.enable_socks5_udp.into(),
                item.remark.clone().into(),
                item.id.clone().into(),
            ],
        )?;
        // Also sync bound profiles' host/port/type/auth
        self.conn.execute(
            "UPDATE profiles SET proxy_type=?, host=?, port=?, proxy_user_name=?, proxy_password=?, enable_socks5_udp=?
             WHERE proxy_id=?",
            &[
                item.proxy_type.clone().into(),
                item.host.clone().into(),
                item.port.into(),
                item.proxy_user_name.clone().into(),
                item.proxy_password.clone().into(),
                item.enable_socks5_udp.into(),
                item.id.clone().into(),
            ],
        )?;
        self.get_proxy(&item.id)
    }

    pub fn update_proxy_check_result(&self, id: &str, ok: bool, geo: Option<&IpGeoResult>) -> Result<()> {
        let now = now_str();
        if let Some(g) = geo {
            self.conn.execute(
                "UPDATE proxies SET last_ip=?, country_name=?, country_code=?, city=?, time_zone=?,
                                    latitude=?, longitude=?, languages=?, latency_ms=?, status=1, checked_time=?
                 WHERE id=?",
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
                    id.into(),
                ],
            )?;
        } else {
            self.conn.execute(
                "UPDATE proxies SET status=?, checked_time=? WHERE id=?",
                &[(if ok { 1i64 } else { 2i64 }).into(), now.into(), id.into()],
            )?;
        }
        Ok(())
    }

    pub fn delete_proxies(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            self.conn.execute(
                "UPDATE profiles SET proxy_id='', proxy_method=2, proxy_type='noproxy', host='', port=0, proxy_user_name='', proxy_password='' WHERE proxy_id=?",
                &[id.clone().into()],
            )?;
            self.conn.execute("DELETE FROM proxies WHERE id = ?", &[id.clone().into()])?;
        }
        Ok(())
    }

    // ==================== PROFILES ====================

    fn next_seq(&self) -> Result<i64> {
        let max_seq = self
            .conn
            .query_one("SELECT COALESCE(MAX(seq), 0) FROM profiles", &[])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        Ok(max_seq + 1)
    }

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

    pub fn list_profiles(
        &self,
        page: i64,
        page_size: i64,
        group_id: &str,
        keyword: &str,
        sort_by: &str,
        sort_dir: &str,
        opened_ids: Option<&[String]>,
    ) -> Result<(Vec<BrowserProfile>, i64)> {
        let mut where_parts = vec!["1=1".to_string()];
        let mut params: Vec<SqlVal> = Vec::new();

        if !group_id.trim().is_empty() && group_id != "all" {
            where_parts.push("p.group_id = ?".to_string());
            params.push(group_id.into());
        }
        if !keyword.trim().is_empty() {
            where_parts.push(
                "(p.name LIKE ? OR p.remark LIKE ? OR p.host LIKE ? OR p.last_ip LIKE ? OR CAST(p.seq AS TEXT) = ?)".to_string(),
            );
            let kw = format!("%{}%", keyword.trim());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.into());
            params.push(keyword.trim().into());
        }
        if let Some(ids) = opened_ids {
            if ids.is_empty() {
                return Ok((vec![], 0));
            }
            let placeholders = vec!["?"; ids.len()].join(",");
            where_parts.push(format!("p.id IN ({})", placeholders));
            for id in ids {
                params.push(id.clone().into());
            }
        }

        let where_sql = where_parts.join(" AND ");
        let count_sql = format!("SELECT COUNT(*) FROM profiles p WHERE {}", where_sql);
        let total = self
            .conn
            .query_one(&count_sql, &params)?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let order_col = match sort_by {
            "createdTime" | "created_time" => "p.created_time",
            "lastOpenTime" | "last_open_time" => "p.last_open_time",
            _ => "p.seq",
        };
        let order_dir = if sort_dir.eq_ignore_ascii_case("asc") {
            "ASC"
        } else {
            "DESC"
        };

        let offset = page.max(0) * page_size.max(1);
        let mut list_params = params;
        list_params.push(page_size.max(1).into());
        list_params.push(offset.into());

        let sql = format!(
            "SELECT p.id, p.seq, p.group_id, p.name, p.remark, p.platform, p.url, p.proxy_method,
                    p.proxy_id, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.last_country, p.last_country_code,
                    p.stop_while_net_error, p.stop_while_ip_change, p.stop_while_country_change,
                    p.clear_cache_files_before_launch, p.fingerprint_json, p.created_time, p.last_open_time,
                    COALESCE(g.group_name, '') AS group_name,
                    COALESCE(p.extra_json, '{{}}') AS extra_json
             FROM profiles p
             LEFT JOIN groups g ON p.group_id = g.id
             WHERE {}
             ORDER BY {} {}
             LIMIT ? OFFSET ?",
            where_sql, order_col, order_dir
        );
        let rows = self.conn.query(&sql, &list_params)?;
        Ok((rows.into_iter().map(Self::row_to_profile).collect(), total))
    }

    pub fn get_profile(&self, id: &str) -> Result<Option<BrowserProfile>> {
        let row = self.conn.query_one(
            "SELECT p.id, p.seq, p.group_id, p.name, p.remark, p.platform, p.url, p.proxy_method,
                    p.proxy_id, p.proxy_type, p.host, p.port, p.proxy_user_name, p.proxy_password,
                    p.enable_socks5_udp, p.last_ip, p.last_country, p.last_country_code,
                    p.stop_while_net_error, p.stop_while_ip_change, p.stop_while_country_change,
                    p.clear_cache_files_before_launch, p.fingerprint_json, p.created_time, p.last_open_time,
                    COALESCE(g.group_name, '') AS group_name,
                    COALESCE(p.extra_json, '{}') AS extra_json
             FROM profiles p
             LEFT JOIN groups g ON p.group_id = g.id
             WHERE p.id = ?",
            &[id.into()],
        )?;
        Ok(row.map(Self::row_to_profile))
    }

    pub fn save_profile(&self, profile: &BrowserProfile) -> Result<BrowserProfile> {
        let is_new = profile.id.is_empty() || self.get_profile(&profile.id)?.is_none();
        let id = if profile.id.is_empty() {
            Uuid::new_v4().simple().to_string()
        } else {
            profile.id.clone()
        };

        // Resolve proxy details if bound to proxy pool
        let (mut p_type, mut host, mut port, mut user, mut pass, mut udp) = (
            profile.proxy_type.clone(),
            profile.host.clone(),
            profile.port,
            profile.proxy_user_name.clone(),
            profile.proxy_password.clone(),
            profile.enable_socks5_udp,
        );
        if profile.proxy_method == 3 && !profile.proxy_id.is_empty() {
            if let Some(px) = self.get_proxy(&profile.proxy_id)? {
                p_type = px.proxy_type;
                host = px.host;
                port = px.port;
                user = px.proxy_user_name;
                pass = px.proxy_password;
                udp = px.enable_socks5_udp;
            }
        }
        let fp_json = serde_json::to_string(&profile.browser_finger_print)?;
        let extra_json = serde_json::json!({
            "tags": profile.tags,
            "username": profile.username,
            "password": profile.password,
            "faSecretKey": profile.fa_secret_key,
            "allowMultiOpen": profile.allow_multi_open,
            "cookie": profile.cookie
        })
        .to_string();

        if is_new {
            let seq = self.next_seq()?;
            let now = now_str();
            let name = if profile.name.trim().is_empty() {
                format!("窗口 {}", seq)
            } else {
                profile.name.clone()
            };
            self.conn.execute(
                "INSERT INTO profiles (
                    id, seq, group_id, name, remark, platform, url, proxy_method, proxy_id,
                    proxy_type, host, port, proxy_user_name, proxy_password, enable_socks5_udp,
                    last_ip, last_country, last_country_code, stop_while_net_error,
                    stop_while_ip_change, stop_while_country_change, clear_cache_files_before_launch,
                    fingerprint_json, created_time, last_open_time, extra_json
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                &[
                    id.clone().into(),
                    seq.into(),
                    profile.group_id.clone().into(),
                    name.into(),
                    profile.remark.clone().into(),
                    profile.platform.clone().into(),
                    profile.url.clone().into(),
                    profile.proxy_method.into(),
                    profile.proxy_id.clone().into(),
                    p_type.into(),
                    host.into(),
                    port.into(),
                    user.into(),
                    pass.into(),
                    udp.into(),
                    profile.last_ip.clone().into(),
                    profile.last_country.clone().into(),
                    profile.last_country_code.clone().into(),
                    profile.stop_while_net_error.into(),
                    profile.stop_while_ip_change.into(),
                    profile.stop_while_country_change.into(),
                    profile.clear_cache_files_before_launch.into(),
                    fp_json.into(),
                    now.into(),
                    String::new().into(),
                    extra_json.into(),
                ],
            )?;
        } else {
            self.conn.execute(
                "UPDATE profiles SET
                    group_id=?, name=?, remark=?, platform=?, url=?, proxy_method=?, proxy_id=?,
                    proxy_type=?, host=?, port=?, proxy_user_name=?, proxy_password=?, enable_socks5_udp=?,
                    stop_while_net_error=?, stop_while_ip_change=?, stop_while_country_change=?,
                    clear_cache_files_before_launch=?, fingerprint_json=?, extra_json=?
                 WHERE id=?",
                &[
                    profile.group_id.clone().into(),
                    profile.name.clone().into(),
                    profile.remark.clone().into(),
                    profile.platform.clone().into(),
                    profile.url.clone().into(),
                    profile.proxy_method.into(),
                    profile.proxy_id.clone().into(),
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
                ],
            )?;
        }
        Ok(self.get_profile(&id)?.unwrap())
    }

    pub fn update_profile_group(&self, ids: &[String], group_id: &str) -> Result<()> {
        for id in ids {
            self.conn.execute(
                "UPDATE profiles SET group_id = ? WHERE id = ?",
                &[group_id.into(), id.clone().into()],
            )?;
        }
        Ok(())
    }

    pub fn update_profile_remark(&self, ids: &[String], remark: &str) -> Result<()> {
        for id in ids {
            self.conn.execute(
                "UPDATE profiles SET remark = ? WHERE id = ?",
                &[remark.into(), id.clone().into()],
            )?;
        }
        Ok(())
    }

    pub fn update_profile_proxy(
        &self,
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
        let (mut pt, mut h, mut po, mut u, mut pa, mut ud) = (
            proxy_type.to_string(),
            host.to_string(),
            port,
            user.to_string(),
            pass.to_string(),
            udp,
        );
        if proxy_method == 3 && !proxy_id.is_empty() {
            if let Some(px) = self.get_proxy(proxy_id)? {
                pt = px.proxy_type;
                h = px.host;
                po = px.port;
                u = px.proxy_user_name;
                pa = px.proxy_password;
                ud = px.enable_socks5_udp;
            }
        }
        for id in ids {
            self.conn.execute(
                "UPDATE profiles SET proxy_method=?, proxy_id=?, proxy_type=?, host=?, port=?,
                                     proxy_user_name=?, proxy_password=?, enable_socks5_udp=?
                 WHERE id=?",
                &[
                    proxy_method.into(),
                    proxy_id.into(),
                    pt.clone().into(),
                    h.clone().into(),
                    po.into(),
                    u.clone().into(),
                    pa.clone().into(),
                    ud.into(),
                    id.clone().into(),
                ],
            )?;
        }
        Ok(())
    }

    pub fn update_profile_last_ip(&self, id: &str, ip: &str, country: &str, country_code: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE profiles SET last_ip = ?, last_country = ?, last_country_code = ? WHERE id = ?",
            &[ip.into(), country.into(), country_code.into(), id.into()],
        )?;
        Ok(())
    }

    pub fn record_profile_open(&self, id: &str) -> Result<()> {
        let now = now_str();
        self.conn.execute(
            "UPDATE profiles SET last_open_time = ? WHERE id = ?",
            &[now.clone().into(), id.into()],
        )?;
        self.conn.execute(
            "INSERT INTO open_logs (profile_id, opened_time) VALUES (?, ?)",
            &[id.into(), now.into()],
        )?;
        Ok(())
    }

    pub fn delete_profiles(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            self.conn.execute("DELETE FROM window_bounds WHERE profile_id = ?", &[id.clone().into()])?;
            self.conn.execute("DELETE FROM profiles WHERE id = ?", &[id.clone().into()])?;
        }
        Ok(())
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
            .query_one("SELECT COUNT(*) FROM open_logs WHERE opened_time LIKE ?", &[today.into()])?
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
