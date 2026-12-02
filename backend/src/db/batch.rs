use super::{now_str, Database};
use crate::db::sqlite_ffi::SqlVal;
use crate::fingerprint::generate_random_fingerprint;
use crate::models::{BrowserProfile, CookieBackupItem, UserAccount, WindowTag};
use anyhow::{anyhow, Result};
use rand::seq::SliceRandom;
use serde_json::{json, Value};
use uuid::Uuid;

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
        let mut count = 0usize;
        for id in ids {
            if !self.can_access_profile(user, id)? {
                continue;
            }
            let n = self.conn.execute(
                "UPDATE profiles SET is_favorite = ? WHERE id = ? AND deleted_at = ''",
                &[val.into(), id.clone().into()],
            )?;
            if n > 0 {
                count += 1;
            }
        }
        Ok(count)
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
            if !self.can_access_profile(user, id)? {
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
        let mut count = 0usize;
        for id in ids {
            if !self.can_access_profile(user, id)? {
                continue;
            }
            let final_rmk = if append {
                let existing = self
                    .conn
                    .query_one("SELECT remark FROM profiles WHERE id = ?", &[id.clone().into()])?
                    .map(|r| r.get_str(0))
                    .unwrap_or_default();
                if existing.trim().is_empty() {
                    remark.to_string()
                } else {
                    format!("{}\n{}", existing, remark)
                }
            } else {
                remark.to_string()
            };
            let n = self.conn.execute(
                "UPDATE profiles SET remark = ? WHERE id = ? AND deleted_at = ''",
                &[final_rmk.into(), id.clone().into()],
            )?;
            if n > 0 {
                count += 1;
            }
        }
        Ok(count)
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
        proxy_mode: &str, // "direct" | "random_pool" | "random_unbound"
    ) -> Result<Vec<BrowserProfile>> {
        if !(1..=1000).contains(&count) {
            return Err(anyhow!("最多一次可批量创建 1 - 1000 个窗口"));
        }
        let mut pool_proxies = if proxy_mode == "random_pool" || proxy_mode == "random_unbound" {
            let (all_p, _) = self.list_proxies_scoped(&user.team_id, 0, 5000, "", "")?;
            if proxy_mode == "random_unbound" {
                all_p.into_iter().filter(|p| p.bound_count == 0).collect()
            } else {
                all_p
            }
        } else {
            vec![]
        };

        let mut rng = rand::thread_rng();
        pool_proxies.shuffle(&mut rng);
        let pref = if name_prefix.trim().is_empty() {
            "窗口"
        } else {
            name_prefix.trim()
        };

        let mut created = Vec::with_capacity(count as usize);
        for i in 0..count {
            let fp = generate_random_fingerprint(if os_name.trim().is_empty() {
                None
            } else {
                Some(os_name.trim())
            });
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

            let mut saved = self.save_profile(&p)?;
            // Rename to prefix + real seq if prefix supplied (mirrors BitBrowser: 批量创建窗口_1234)
            let seq_name = format!("{}_{}", pref, saved.seq);
            let _ = self.conn.execute(
                "UPDATE profiles SET name = ?, team_id = ?, owner_id = ? WHERE id = ?",
                &[
                    seq_name.clone().into(),
                    user.team_id.clone().into(),
                    user.id.clone().into(),
                    saved.id.clone().into(),
                ],
            );
            saved.name = seq_name;
            saved.owner_id = user.id.clone();
            saved.owner_name = user.username.clone();
            created.push(saved);
        }
        Ok(created)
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

        let mut cloned = Vec::with_capacity(count as usize);
        for i in 0..count {
            let mut copy = src.clone();
            copy.id = String::new();
            copy.seq = 0;
            copy.name = format!("{}_克隆{}", src.name, i + 1);
            if random_fp {
                copy.browser_finger_print =
                    generate_random_fingerprint(Some(&src.browser_finger_print.os_name));
            }
            let mut saved = self.save_profile(&copy)?;
            let _ = self
                .set_profile_owner(&saved.id, &user.team_id, &user.id);
            saved.owner_id = user.id.clone();
            saved.owner_name = user.username.clone();
            cloned.push(saved);
        }
        Ok(cloned)
    }

    // ==================== BATCH PARTIAL CONFIG & UA ====================

    pub fn batch_update_partial_config(
        &self,
        user: &UserAccount,
        ids: &[String],
        patch: &Value,
    ) -> Result<usize> {
        let mut updated = 0usize;
        for id in ids {
            if !self.can_access_profile(user, id)? {
                continue;
            }
            let Some(mut p) = self.get_profile(id)? else {
                continue;
            };
            if let Some(os) = patch.get("osName").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                let fresh = generate_random_fingerprint(Some(os));
                p.browser_finger_print.os_name = fresh.os_name;
                p.browser_finger_print.os = fresh.os;
                p.browser_finger_print.os_version = fresh.os_version;
                p.browser_finger_print.platform_version = fresh.platform_version;
                p.browser_finger_print.architecture = fresh.architecture;
                p.browser_finger_print.user_agent = fresh.user_agent;
            }
            if let Some(ua_mode) = patch.get("uaMode").and_then(|v| v.as_str()) {
                if ua_mode == "random" {
                    let fresh = generate_random_fingerprint(Some(&p.browser_finger_print.os_name));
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
            self.save_profile(&p)?;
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
            if !self.can_access_profile(user, &pid)? {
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

    pub fn batch_delete_groups(&self, team_id: &str, ids: &[String]) -> Result<usize> {
        let mut deleted = 0usize;
        for id in ids {
            let _ = self.conn.execute(
                "UPDATE profiles SET group_id = '' WHERE group_id = ? AND team_id = ?",
                &[id.clone().into(), team_id.into()],
            );
            let n = self.conn.execute(
                "DELETE FROM groups WHERE id = ? AND team_id = ?",
                &[id.clone().into(), team_id.into()],
            )?;
            if n > 0 {
                deleted += 1;
            }
        }
        Ok(deleted)
    }
}
