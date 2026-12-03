use super::{now_str, Database};
use crate::auth::{self, ALL_PERMISSIONS, LEADER_PERMISSIONS, MEMBER_PERMISSIONS};
use crate::db::postgres_db::{SqlRow, SqlVal};
use crate::models::*;
use anyhow::{anyhow, Result};
use chrono::{Duration, Local};
use std::collections::HashSet;
use uuid::Uuid;

impl Database {
    pub(super) fn init_team_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS roles (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                role_name TEXT NOT NULL,
                permissions_json TEXT NOT NULL DEFAULT '[]',
                is_system BIGINT NOT NULL DEFAULT 0,
                created_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                username TEXT NOT NULL UNIQUE,
                password_hash TEXT NOT NULL,
                name TEXT NOT NULL DEFAULT '',
                email TEXT NOT NULL DEFAULT '',
                tel TEXT NOT NULL DEFAULT '',
                user_type BIGINT NOT NULL DEFAULT 4,
                role_id TEXT NOT NULL DEFAULT '',
                manager_id TEXT NOT NULL DEFAULT '',
                authorized_group_ids_json TEXT NOT NULL DEFAULT '[]',
                status BIGINT NOT NULL DEFAULT 1,
                created_time TEXT NOT NULL,
                last_login_time TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS sessions (
                token TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                team_id TEXT NOT NULL,
                created_time TEXT NOT NULL,
                expires_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profile_shares (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                shared_with_user_id TEXT NOT NULL,
                shared_by_user_id TEXT NOT NULL,
                remark TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                UNIQUE(profile_id, shared_with_user_id)
            );
            "#,
        )?;

        // Additive team_id / owner_id / quota columns on existing tables (idempotent)
        for stmt in [
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS team_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE profiles ADD COLUMN IF NOT EXISTS owner_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE groups ADD COLUMN IF NOT EXISTS team_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE groups ADD COLUMN IF NOT EXISTS owner_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE proxies ADD COLUMN IF NOT EXISTS team_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE proxies ADD COLUMN IF NOT EXISTS owner_id TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS max_browsers BIGINT NOT NULL DEFAULT 0;",
        ] {
            self.conn.exec_batch(stmt)?;
        }

        // Keep the default owner for local development. Production owners register independently.
        let user_count = self
            .conn
            .query_one("SELECT COUNT(*) FROM users", &[])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let (default_team_id, default_owner_id) = if user_count == 0 && !crate::is_production() {
            let team_id = Uuid::new_v4().simple().to_string();
            let admin_role_id = self.seed_default_roles(&team_id)?;
            let owner_id = Uuid::new_v4().simple().to_string();
            let now = now_str();
            let hash = auth::hash_password("admin123");
            self.conn.execute(
                "INSERT INTO users (
                    id, team_id, username, password_hash, name, email, tel,
                    user_type, role_id, manager_id, authorized_group_ids_json,
                    status, created_time, last_login_time
                ) VALUES (?, ?, 'admin', ?, '主管理员', '', '', 1, ?, '', '[]', 1, ?, '')",
                &[
                    owner_id.clone().into(),
                    team_id.clone().into(),
                    hash.into(),
                    admin_role_id.into(),
                    now.into(),
                ],
            )?;
            (team_id, owner_id)
        } else {
            let row = self.conn.query_one(
                "SELECT team_id, id FROM users WHERE user_type = 1 ORDER BY created_time ASC LIMIT 1",
                &[],
            )?;
            match row {
                Some(r) => (r.get_str(0), r.get_str(1)),
                None => (String::new(), String::new()),
            }
        };

        // Backfill legacy single-user records into default owner's team
        if !default_team_id.is_empty() && !default_owner_id.is_empty() {
            for tbl in ["profiles", "groups", "proxies"] {
                let sql = format!(
                    "UPDATE {} SET team_id = ?, owner_id = ? WHERE team_id = ''",
                    tbl
                );
                let _ = self
                    .conn
                    .execute(&sql, &[default_team_id.clone().into(), default_owner_id.clone().into()]);
            }
        }

        // Keep system role "超级管理员" synced with the latest ALL_PERMISSIONS catalog
        if let Ok(all_json) = serde_json::to_string(ALL_PERMISSIONS) {
            let _ = self.conn.execute(
                "UPDATE roles SET permissions_json = ? WHERE is_system = 1 AND role_name = '超级管理员'",
                &[all_json.into()],
            );
        }

        Ok(())
    }

    fn seed_default_roles(&self, team_id: &str) -> Result<String> {
        let now = now_str();
        let super_id = Uuid::new_v4().simple().to_string();
        let leader_id = Uuid::new_v4().simple().to_string();
        let member_id = Uuid::new_v4().simple().to_string();

        let defs = [
            (&super_id, "超级管理员", ALL_PERMISSIONS, 1i64),
            (&leader_id, "运营组长", LEADER_PERMISSIONS, 1i64),
            (&member_id, "普通运营", MEMBER_PERMISSIONS, 1i64),
        ];
        for (rid, rname, perms, is_sys) in defs {
            let pjson = serde_json::to_string(perms)?;
            self.conn.execute(
                "INSERT INTO roles (id, team_id, role_name, permissions_json, is_system, created_time)
                 VALUES (?, ?, ?, ?, ?, ?)",
                &[
                    (*rid).clone().into(),
                    team_id.into(),
                    (*rname).into(),
                    pjson.into(),
                    is_sys.into(),
                    now.clone().into(),
                ],
            )?;
        }
        Ok(super_id)
    }

    fn row_to_user(&self, r: SqlRow) -> UserAccount {
        let user_id = r.get_str(0);
        let user_type = r.get_i64(6);
        let role_id = r.get_str(7);
        let auth_groups: Vec<String> =
            serde_json::from_str(&r.get_str(9)).unwrap_or_default();
        let role_perms: Vec<String> = if user_type == 1 {
            ALL_PERMISSIONS.iter().map(|s| s.to_string()).collect()
        } else {
            let pj = r.get_str(15);
            serde_json::from_str(&pj).unwrap_or_default()
        };
        UserAccount {
            id: user_id,
            team_id: r.get_str(1),
            username: r.get_str(2),
            name: r.get_str(3),
            email: r.get_str(4),
            tel: r.get_str(5),
            user_type,
            role_id,
            role_name: if user_type == 1 {
                "主账号".into()
            } else {
                r.get_str(13)
            },
            manager_id: r.get_str(8),
            manager_name: r.get_str(14),
            authorized_group_ids: auth_groups,
            status: r.get_i64(10),
            profile_count: r.get_i64(16),
            max_browsers: r.get_i64(17),
            permissions: role_perms,
            created_time: r.get_str(11),
            last_login_time: r.get_str(12),
        }
    }

    fn get_user_by_id(&self, id: &str) -> Result<Option<UserAccount>> {
        let row = self.conn.query_one(
            "SELECT u.id, u.team_id, u.username, u.name, u.email, u.tel,
                    u.user_type, u.role_id, u.manager_id, u.authorized_group_ids_json,
                    u.status, u.created_time, u.last_login_time,
                    COALESCE(r.role_name, '') AS role_name,
                    COALESCE(m.username, '') AS manager_name,
                    COALESCE(r.permissions_json, '[]') AS perms_json,
                    (SELECT COUNT(*) FROM profiles p WHERE p.owner_id = u.id AND p.deleted_at = '') AS profile_count,
                    COALESCE(u.max_browsers, 0) AS max_browsers
             FROM users u
             LEFT JOIN roles r ON u.role_id = r.id
             LEFT JOIN users m ON u.manager_id = m.id
             WHERE u.id = ?",
            &[id.into()],
        )?;
        Ok(row.map(|r| self.row_to_user(r)))
    }

    // ==================== AUTH ====================

    pub fn register_owner(
        &self,
        username: &str,
        password: &str,
        name: &str,
    ) -> Result<(String, UserAccount)> {
        let uname = username.trim();
        if uname.len() < 3 || uname.len() > 30 {
            return Err(anyhow!("用户名长度需在 3~30 位之间"));
        }
        if !uname
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(anyhow!("用户名仅支持字母、数字、下划线或短横线"));
        }
        if password.len() < 6 || password.len() > 30 {
            return Err(anyhow!("密码长度需在 6~30 位之间"));
        }
        let exists = self
            .conn
            .query_one("SELECT id FROM users WHERE username = ?", &[uname.into()])?;
        if exists.is_some() {
            return Err(anyhow!("该用户名已被注册"));
        }

        let team_id = Uuid::new_v4().simple().to_string();
        let super_role_id = self.seed_default_roles(&team_id)?;
        let user_id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        let hash = auth::hash_password(password);
        let display_name = if name.trim().is_empty() {
            uname
        } else {
            name.trim()
        };

        self.conn.execute(
            "INSERT INTO users (
                id, team_id, username, password_hash, name, email, tel,
                user_type, role_id, manager_id, authorized_group_ids_json,
                status, created_time, last_login_time
            ) VALUES (?, ?, ?, ?, ?, '', '', 1, ?, '', '[]', 1, ?, ?)",
            &[
                user_id.clone().into(),
                team_id.clone().into(),
                uname.into(),
                hash.into(),
                display_name.into(),
                super_role_id.into(),
                now.clone().into(),
                now.into(),
            ],
        )?;

        let token = self.create_session(&user_id, &team_id)?;
        let user = self
            .get_user_by_id(&user_id)?
            .ok_or_else(|| anyhow!("创建账号失败"))?;
        Ok((token, user))
    }

    pub fn login(&self, username: &str, password: &str) -> Result<(String, UserAccount)> {
        let uname = username.trim();
        let row = self
            .conn
            .query_one(
                "SELECT id, team_id, password_hash, status FROM users WHERE username = ?",
                &[uname.into()],
            )?
            .ok_or_else(|| anyhow!("用户名或密码错误"))?;

        let user_id = row.get_str(0);
        let team_id = row.get_str(1);
        let stored_hash = row.get_str(2);
        let status = row.get_i64(3);

        if !auth::verify_password(password, &stored_hash) {
            return Err(anyhow!("用户名或密码错误"));
        }
        if status == 0 {
            return Err(anyhow!("该账号已被停用，请联系管理员"));
        }

        let now = now_str();
        self.conn.execute(
            "UPDATE users SET last_login_time = ? WHERE id = ?",
            &[now.into(), user_id.clone().into()],
        )?;

        let token = self.create_session(&user_id, &team_id)?;
        let user = self
            .get_user_by_id(&user_id)?
            .ok_or_else(|| anyhow!("加载用户信息失败"))?;
        Ok((token, user))
    }

    fn create_session(&self, user_id: &str, team_id: &str) -> Result<String> {
        let token = auth::generate_token();
        let now = now_str();
        let expires = (Local::now() + Duration::days(30))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        self.conn.execute(
            "INSERT INTO sessions (token, user_id, team_id, created_time, expires_at) VALUES (?, ?, ?, ?, ?)",
            &[
                token.clone().into(),
                user_id.into(),
                team_id.into(),
                now.into(),
                expires.into(),
            ],
        )?;
        Ok(token)
    }

    pub fn authenticate_token(&self, token: &str) -> Result<Option<UserAccount>> {
        if token.trim().is_empty() {
            return Ok(None);
        }
        let now = now_str();
        let row = self.conn.query_one(
            "SELECT user_id, expires_at FROM sessions WHERE token = ?",
            &[token.trim().into()],
        )?;
        let Some(r) = row else {
            return Ok(None);
        };
        let user_id = r.get_str(0);
        let expires_at = r.get_str(1);
        if expires_at < now {
            let _ = self
                .conn
                .execute("DELETE FROM sessions WHERE token = ?", &[token.trim().into()]);
            return Ok(None);
        }
        let user = self.get_user_by_id(&user_id)?;
        match user {
            Some(u) if u.status == 1 => Ok(Some(u)),
            _ => Ok(None),
        }
    }

    pub fn logout(&self, token: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM sessions WHERE token = ?", &[token.trim().into()])?;
        Ok(())
    }

    pub fn change_password(&self, user_id: &str, old_pwd: &str, new_pwd: &str) -> Result<()> {
        if new_pwd.len() < 6 || new_pwd.len() > 30 {
            return Err(anyhow!("新密码长度需在 6~30 位之间"));
        }
        let row = self
            .conn
            .query_one("SELECT password_hash FROM users WHERE id = ?", &[user_id.into()])?
            .ok_or_else(|| anyhow!("用户不存在"))?;
        if !auth::verify_password(old_pwd, &row.get_str(0)) {
            return Err(anyhow!("原密码不正确"));
        }
        let new_hash = auth::hash_password(new_pwd);
        self.conn.execute(
            "UPDATE users SET password_hash = ? WHERE id = ?",
            &[new_hash.into(), user_id.into()],
        )?;
        Ok(())
    }

    // ==================== ROLES ====================

    pub fn list_roles(&self, team_id: &str) -> Result<Vec<Role>> {
        let rows = self.conn.query(
            "SELECT r.id, r.team_id, r.role_name, r.permissions_json, r.is_system, r.created_time,
                    (SELECT COUNT(*) FROM users u WHERE u.role_id = r.id) AS user_count
             FROM roles r
             WHERE r.team_id = ?
             ORDER BY r.is_system DESC, r.created_time ASC",
            &[team_id.into()],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| Role {
                id: r.get_str(0),
                team_id: r.get_str(1),
                role_name: r.get_str(2),
                permissions: serde_json::from_str(&r.get_str(3)).unwrap_or_default(),
                is_system: r.get_bool(4),
                created_time: r.get_str(5),
                user_count: r.get_i64(6),
            })
            .collect())
    }

    pub fn add_role(&self, team_id: &str, role_name: &str, permissions: &[String]) -> Result<Role> {
        let name = role_name.trim();
        if name.is_empty() || name.chars().count() > 20 {
            return Err(anyhow!("角色名称不能为空且不能超过 20 个字符"));
        }
        if permissions.is_empty() {
            return Err(anyhow!("请至少选择一项权限"));
        }
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        let pjson = serde_json::to_string(permissions)?;
        self.conn.execute(
            "INSERT INTO roles (id, team_id, role_name, permissions_json, is_system, created_time)
             VALUES (?, ?, ?, ?, 0, ?)",
            &[
                id.clone().into(),
                team_id.into(),
                name.into(),
                pjson.into(),
                now.clone().into(),
            ],
        )?;
        Ok(Role {
            id,
            team_id: team_id.to_string(),
            role_name: name.to_string(),
            permissions: permissions.to_vec(),
            is_system: false,
            user_count: 0,
            created_time: now,
        })
    }

    pub fn edit_role(
        &self,
        team_id: &str,
        id: &str,
        role_name: &str,
        permissions: &[String],
    ) -> Result<()> {
        let name = role_name.trim();
        if name.is_empty() || name.chars().count() > 20 {
            return Err(anyhow!("角色名称不能为空且不能超过 20 个字符"));
        }
        let pjson = serde_json::to_string(permissions)?;
        self.conn.execute(
            "UPDATE roles SET role_name = ?, permissions_json = ? WHERE id = ? AND team_id = ?",
            &[name.into(), pjson.into(), id.into(), team_id.into()],
        )?;
        Ok(())
    }

    pub fn delete_role(&self, team_id: &str, id: &str) -> Result<()> {
        let row = self
            .conn
            .query_one(
                "SELECT is_system, (SELECT COUNT(*) FROM users WHERE role_id = ?) FROM roles WHERE id = ? AND team_id = ?",
                &[id.into(), id.into(), team_id.into()],
            )?
            .ok_or_else(|| anyhow!("角色不存在"))?;
        if row.get_bool(0) {
            return Err(anyhow!("系统预置角色不可删除"));
        }
        if row.get_i64(1) > 0 {
            return Err(anyhow!("该角色下仍有绑定员工，请先调整员工角色后再删除"));
        }
        self.conn.execute(
            "DELETE FROM roles WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?;
        Ok(())
    }

    // ==================== EMPLOYEES ====================

    pub fn list_users(&self, requester: &UserAccount, keyword: &str) -> Result<Vec<UserAccount>> {
        let mut where_parts = vec!["u.team_id = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![requester.team_id.clone().into()];

        if requester.user_type == 3 {
            // Manager sees self + direct reports
            where_parts.push("(u.id = ? OR u.manager_id = ?)".to_string());
            params.push(requester.id.clone().into());
            params.push(requester.id.clone().into());
        } else if requester.user_type >= 4 {
            where_parts.push("u.id = ?".to_string());
            params.push(requester.id.clone().into());
        }

        if !keyword.trim().is_empty() {
            where_parts.push("(u.username ILIKE ? OR u.name ILIKE ? OR u.tel ILIKE ?)".to_string());
            let kw = format!("%{}%", keyword.trim());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.into());
        }

        let sql = format!(
            "SELECT u.id, u.team_id, u.username, u.name, u.email, u.tel,
                    u.user_type, u.role_id, u.manager_id, u.authorized_group_ids_json,
                    u.status, u.created_time, u.last_login_time,
                    COALESCE(r.role_name, '') AS role_name,
                    COALESCE(m.username, '') AS manager_name,
                    COALESCE(r.permissions_json, '[]') AS perms_json,
                    (SELECT COUNT(*) FROM profiles p WHERE p.owner_id = u.id AND p.deleted_at = '') AS profile_count,
                    COALESCE(u.max_browsers, 0) AS max_browsers
             FROM users u
             LEFT JOIN roles r ON u.role_id = r.id
             LEFT JOIN users m ON u.manager_id = m.id
             WHERE {}
             ORDER BY u.user_type ASC, u.created_time ASC",
            where_parts.join(" AND ")
        );
        let rows = self.conn.query(&sql, &params)?;
        Ok(rows.into_iter().map(|r| self.row_to_user(r)).collect())
    }

    pub fn add_employee(
        &self,
        requester: &UserAccount,
        username: &str,
        password: &str,
        name: &str,
        email: &str,
        tel: &str,
        user_type: i64,
        role_id: &str,
        manager_id: &str,
        authorized_group_ids: &[String],
    ) -> Result<UserAccount> {
        let uname = username.trim();
        if uname.len() < 3 || uname.len() > 30 {
            return Err(anyhow!("用户名长度需在 3~30 位之间"));
        }
        if password.len() < 6 || password.len() > 30 {
            return Err(anyhow!("密码长度需在 6~30 位之间"));
        }
        let exists = self
            .conn
            .query_one("SELECT id FROM users WHERE username = ?", &[uname.into()])?;
        if exists.is_some() {
            return Err(anyhow!("该用户名已存在"));
        }
        let safe_type = user_type.clamp(2, 4);
        let eff_manager = if requester.user_type == 3 {
            requester.id.clone()
        } else {
            manager_id.to_string()
        };
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        let hash = auth::hash_password(password);
        let gjson = serde_json::to_string(authorized_group_ids)?;

        self.conn.execute(
            "INSERT INTO users (
                id, team_id, username, password_hash, name, email, tel,
                user_type, role_id, manager_id, authorized_group_ids_json,
                status, created_time, last_login_time
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, '')",
            &[
                id.clone().into(),
                requester.team_id.clone().into(),
                uname.into(),
                hash.into(),
                name.trim().into(),
                email.trim().into(),
                tel.trim().into(),
                safe_type.into(),
                role_id.into(),
                eff_manager.into(),
                gjson.into(),
                now.into(),
            ],
        )?;
        self.get_user_by_id(&id)?
            .ok_or_else(|| anyhow!("创建员工失败"))
    }

    pub fn edit_employee(
        &self,
        requester: &UserAccount,
        id: &str,
        name: &str,
        email: &str,
        tel: &str,
        user_type: i64,
        role_id: &str,
        manager_id: &str,
        authorized_group_ids: &[String],
    ) -> Result<UserAccount> {
        let target = self
            .get_user_by_id(id)?
            .ok_or_else(|| anyhow!("员工不存在"))?;
        if target.team_id != requester.team_id {
            return Err(anyhow!("无权操作其他团队成员"));
        }
        if target.user_type == 1 {
            return Err(anyhow!("主账号身份不可修改"));
        }
        let safe_type = user_type.clamp(2, 4);
        let gjson = serde_json::to_string(authorized_group_ids)?;
        self.conn.execute(
            "UPDATE users SET name=?, email=?, tel=?, user_type=?, role_id=?, manager_id=?, authorized_group_ids_json=?
             WHERE id=? AND team_id=?",
            &[
                name.trim().into(),
                email.trim().into(),
                tel.trim().into(),
                safe_type.into(),
                role_id.into(),
                manager_id.into(),
                gjson.into(),
                id.into(),
                requester.team_id.clone().into(),
            ],
        )?;
        self.get_user_by_id(id)?
            .ok_or_else(|| anyhow!("更新员工失败"))
    }

    pub fn toggle_user_status(&self, requester: &UserAccount, id: &str, status: i64) -> Result<()> {
        let target = self
            .get_user_by_id(id)?
            .ok_or_else(|| anyhow!("员工不存在"))?;
        if target.team_id != requester.team_id {
            return Err(anyhow!("无权操作其他团队成员"));
        }
        if target.user_type == 1 {
            return Err(anyhow!("主账号不可停用"));
        }
        let s = if status == 0 { 0 } else { 1 };
        self.conn.execute(
            "UPDATE users SET status = ? WHERE id = ? AND team_id = ?",
            &[s.into(), id.into(), requester.team_id.clone().into()],
        )?;
        if s == 0 {
            let _ = self
                .conn
                .execute("DELETE FROM sessions WHERE user_id = ?", &[id.into()]);
        }
        Ok(())
    }

    pub fn reset_user_password(
        &self,
        requester: &UserAccount,
        id: &str,
        new_pwd: &str,
    ) -> Result<()> {
        if new_pwd.len() < 6 || new_pwd.len() > 30 {
            return Err(anyhow!("密码长度需在 6~30 位之间"));
        }
        let target = self
            .get_user_by_id(id)?
            .ok_or_else(|| anyhow!("员工不存在"))?;
        if target.team_id != requester.team_id {
            return Err(anyhow!("无权操作其他团队成员"));
        }
        let hash = auth::hash_password(new_pwd);
        self.conn.execute(
            "UPDATE users SET password_hash = ? WHERE id = ? AND team_id = ?",
            &[hash.into(), id.into(), requester.team_id.clone().into()],
        )?;
        let _ = self
            .conn
            .execute("DELETE FROM sessions WHERE user_id = ?", &[id.into()]);
        Ok(())
    }

    pub fn delete_employee(&self, requester: &UserAccount, id: &str) -> Result<()> {
        let target = self
            .get_user_by_id(id)?
            .ok_or_else(|| anyhow!("员工不存在"))?;
        if target.team_id != requester.team_id {
            return Err(anyhow!("无权操作其他团队成员"));
        }
        if target.user_type == 1 {
            return Err(anyhow!("主账号不可删除"));
        }
        // Mirror BitBrowser's exact safety rule: cannot delete user who still owns profiles
        if target.profile_count > 0 {
            return Err(anyhow!(
                "子账号名下仍有 {} 个归属窗口，请先删除或转移窗口后再删除该员工",
                target.profile_count
            ));
        }
        self.conn
            .execute("DELETE FROM sessions WHERE user_id = ?", &[id.into()])?;
        self.conn.execute(
            "DELETE FROM profile_shares WHERE shared_with_user_id = ?",
            &[id.into()],
        )?;
        self.conn.execute(
            "DELETE FROM users WHERE id = ? AND team_id = ?",
            &[id.into(), requester.team_id.clone().into()],
        )?;
        Ok(())
    }

    // ==================== TEAM SCOPING & PROFILE SHARING/TRANSFER ====================

    pub fn get_visible_owner_ids(&self, user: &UserAccount) -> Option<Vec<String>> {
        if user.user_type <= 2 {
            return None; // Owner & Admin see all team data
        }
        let mut ids = vec![user.id.clone()];
        if user.user_type == 3 {
            if let Ok(rows) = self.conn.query(
                "SELECT id FROM users WHERE team_id = ? AND manager_id = ?",
                &[user.team_id.clone().into(), user.id.clone().into()],
            ) {
                for r in rows {
                    ids.push(r.get_str(0));
                }
            }
        }
        Some(ids)
    }

    pub fn can_access_profile(&self, user: &UserAccount, profile_id: &str) -> Result<bool> {
        let Some(row) = self.conn.query_one(
            "SELECT team_id, owner_id, group_id FROM profiles WHERE id = ?",
            &[profile_id.into()],
        )?
        else {
            return Ok(false);
        };
        if row.get_str(0) != user.team_id {
            return Ok(false);
        }
        if user.user_type <= 2 {
            return Ok(true);
        }
        let owner_id = row.get_str(1);
        let group_id = row.get_str(2);
        if let Some(vis) = self.get_visible_owner_ids(user) {
            if vis.contains(&owner_id) {
                return Ok(true);
            }
        }
        if !group_id.is_empty() && user.authorized_group_ids.contains(&group_id) {
            return Ok(true);
        }
        let shared = self.conn.query_one(
            "SELECT id FROM profile_shares WHERE profile_id = ? AND shared_with_user_id = ?",
            &[profile_id.into(), user.id.clone().into()],
        )?;
        Ok(shared.is_some())
    }

    pub fn list_profiles_scoped(
        &self,
        user: &UserAccount,
        page: i64,
        page_size: i64,
        group_id: &str,
        owner_filter: &str,
        scope_tab: &str, // "all" | "mine" | "shared" | "opened"
        keyword: &str,
        sort_by: &str,
        sort_dir: &str,
        opened_ids: Option<&[String]>,
    ) -> Result<(Vec<BrowserProfile>, i64)> {
        let mut where_parts = vec!["p.team_id = ?".to_string(), "p.deleted_at = ''".to_string()];
        let mut params: Vec<SqlVal> = vec![user.team_id.clone().into()];

        // Visibility restriction for Manager(3) & Member(4)
        if let Some(vis_owners) = self.get_visible_owner_ids(user) {
            let mut vis_clauses = Vec::new();
            let ph = vec!["?"; vis_owners.len()].join(",");
            vis_clauses.push(format!("p.owner_id IN ({})", ph));
            for oid in vis_owners {
                params.push(oid.into());
            }
            if !user.authorized_group_ids.is_empty() {
                let gph = vec!["?"; user.authorized_group_ids.len()].join(",");
                vis_clauses.push(format!("p.group_id IN ({})", gph));
                for gid in &user.authorized_group_ids {
                    params.push(gid.clone().into());
                }
            }
            vis_clauses.push(
                "EXISTS (SELECT 1 FROM profile_shares ps WHERE ps.profile_id = p.id AND ps.shared_with_user_id = ?)"
                    .to_string(),
            );
            params.push(user.id.clone().into());
            where_parts.push(format!("({})", vis_clauses.join(" OR ")));
        }

        if scope_tab == "mine" {
            where_parts.push("p.owner_id = ?".to_string());
            params.push(user.id.clone().into());
        } else if scope_tab == "shared" {
            where_parts.push(
                "EXISTS (SELECT 1 FROM profile_shares ps WHERE ps.profile_id = p.id AND ps.shared_with_user_id = ?)"
                    .to_string(),
            );
            params.push(user.id.clone().into());
        } else if scope_tab == "favorite" {
            where_parts.push("p.is_favorite = 1".to_string());
        }

        if !owner_filter.trim().is_empty() && owner_filter != "all" {
            where_parts.push("p.owner_id = ?".to_string());
            params.push(owner_filter.trim().into());
        }

        if !group_id.trim().is_empty() && group_id != "all" {
            where_parts.push("p.group_id = ?".to_string());
            params.push(group_id.into());
        }
        if !keyword.trim().is_empty() {
            where_parts.push(
                "(p.name ILIKE ? OR p.remark ILIKE ? OR p.host ILIKE ? OR p.last_ip ILIKE ? OR CAST(p.seq AS TEXT) = ?)"
                    .to_string(),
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
            "sortNum" | "sort_num" => "p.sort_num",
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
                    COALESCE(p.extra_json, '{{}}') AS extra_json,
                    COALESCE(p.owner_id, '') AS owner_id,
                    COALESCE(u.username, '') AS owner_name,
                    COALESCE(p.is_favorite, 0) AS is_favorite,
                    COALESCE(p.sort_num, 0) AS sort_num
             FROM profiles p
             LEFT JOIN groups g ON p.group_id = g.id
             LEFT JOIN users u ON p.owner_id = u.id
             WHERE {}
             ORDER BY {} {}
             LIMIT ? OFFSET ?",
            where_sql, order_col, order_dir
        );
        let rows = self.conn.query(&sql, &list_params)?;

        // Load shared profile ids for this user to mark `isShared`
        let shared_rows = self.conn.query(
            "SELECT profile_id FROM profile_shares WHERE shared_with_user_id = ?",
            &[user.id.clone().into()],
        )?;
        let shared_set: HashSet<String> = shared_rows.into_iter().map(|r| r.get_str(0)).collect();

        let list = rows
            .into_iter()
            .map(|r| {
                let owner_id = r.get_str(27);
                let owner_name = r.get_str(28);
                let is_fav = r.get_bool(29);
                let sort_num = r.get_i64(30);
                let mut p = Self::row_to_profile(r);
                p.is_shared = shared_set.contains(&p.id) && owner_id != user.id;
                p.owner_id = owner_id;
                p.owner_name = owner_name;
                p.is_favorite = is_fav;
                p.sort_num = sort_num;
                p
            })
            .collect();
        Ok((list, total))
    }

    pub fn set_profile_owner(&self, profile_id: &str, team_id: &str, owner_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE profiles SET team_id = ?, owner_id = ? WHERE id = ?",
            &[team_id.into(), owner_id.into(), profile_id.into()],
        )?;
        Ok(())
    }

    pub fn set_group_owner(&self, group_id: &str, team_id: &str, owner_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE groups SET team_id = ?, owner_id = ? WHERE id = ?",
            &[team_id.into(), owner_id.into(), group_id.into()],
        )?;
        Ok(())
    }

    pub fn set_proxy_owner(&self, proxy_id: &str, team_id: &str, owner_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE proxies SET team_id = ?, owner_id = ? WHERE id = ?",
            &[team_id.into(), owner_id.into(), proxy_id.into()],
        )?;
        Ok(())
    }

    pub fn list_groups_scoped(
        &self,
        user: &UserAccount,
        page: i64,
        page_size: i64,
        keyword: &str,
    ) -> Result<(Vec<Group>, i64)> {
        let mut where_parts = vec!["g.team_id = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![user.team_id.clone().into()];
        if user.user_type >= 4 {
            // Members see groups they own or are authorized to access
            let mut gclauses = vec!["g.owner_id = ?".to_string()];
            params.push(user.id.clone().into());
            if !user.authorized_group_ids.is_empty() {
                let ph = vec!["?"; user.authorized_group_ids.len()].join(",");
                gclauses.push(format!("g.id IN ({})", ph));
                for gid in &user.authorized_group_ids {
                    params.push(gid.clone().into());
                }
            }
            where_parts.push(format!("({})", gclauses.join(" OR ")));
        }
        if !keyword.trim().is_empty() {
            where_parts.push("(g.group_name ILIKE ? OR g.remark ILIKE ?)".to_string());
            let kw = format!("%{}%", keyword.trim());
            params.push(kw.clone().into());
            params.push(kw.into());
        }
        let where_sql = where_parts.join(" AND ");
        let total = self
            .conn
            .query_one(&format!("SELECT COUNT(*) FROM groups g WHERE {}", where_sql), &params)?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let offset = page.max(0) * page_size.max(1);
        let mut qparams = params;
        qparams.push(page_size.max(1).into());
        qparams.push(offset.into());
        let sql = format!(
            "SELECT g.id, g.group_name, g.sort_num, g.remark, g.created_time, g.updated_time,
                    (SELECT COUNT(*) FROM profiles p WHERE p.group_id = g.id AND p.deleted_at = '') AS profile_count
             FROM groups g
             WHERE {}
             ORDER BY g.sort_num ASC, g.created_time DESC
             LIMIT ? OFFSET ?",
            where_sql
        );
        let rows = self.conn.query(&sql, &qparams)?;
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

    pub fn list_proxies_scoped(
        &self,
        team_id: &str,
        page: i64,
        page_size: i64,
        keyword: &str,
        proxy_type: &str,
    ) -> Result<(Vec<ProxyItem>, i64)> {
        let mut where_parts = vec!["px.team_id = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![team_id.into()];
        if !proxy_type.trim().is_empty() && proxy_type != "all" {
            where_parts.push("px.proxy_type = ?".to_string());
            params.push(proxy_type.trim().into());
        }
        if !keyword.trim().is_empty() {
            where_parts.push(
                "(px.name ILIKE ? OR px.host ILIKE ? OR px.last_ip ILIKE ? OR px.country_name ILIKE ? OR px.remark ILIKE ?)"
                    .to_string(),
            );
            let kw = format!("%{}%", keyword.trim());
            for _ in 0..5 {
                params.push(kw.clone().into());
            }
        }
        let where_sql = where_parts.join(" AND ");
        let total = self
            .conn
            .query_one(&format!("SELECT COUNT(*) FROM proxies px WHERE {}", where_sql), &params)?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let offset = page.max(0) * page_size.max(1);
        let mut qparams = params;
        qparams.push(page_size.max(1).into());
        qparams.push(offset.into());
        let sql = format!(
            "SELECT px.id, px.name, px.proxy_type, px.host, px.port, px.proxy_user_name, px.proxy_password,
                    px.enable_socks5_udp, px.last_ip, px.country_name, px.country_code, px.city,
                    px.time_zone, px.latitude, px.longitude, px.languages, px.latency_ms, px.status,
                    px.remark, px.checked_time, px.created_time,
                    (SELECT COUNT(*) FROM profiles p WHERE p.proxy_id = px.id AND p.deleted_at = '') AS bound_count,
                    COALESCE(px.is_public, 1) AS is_public,
                    COALESCE(px.allow_member_edit, 0) AS allow_member_edit,
                    COALESCE(px.tags, '') AS tags
             FROM proxies px
             WHERE {}
             ORDER BY px.created_time DESC
             LIMIT ? OFFSET ?",
            where_sql
        );
        let rows = self.conn.query(&sql, &qparams)?;
        let list = rows
            .into_iter()
            .map(|r| ProxyItem {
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
            })
            .collect();
        Ok((list, total))
    }

    pub fn list_proxies_for_user(
        &self,
        user: &UserAccount,
        page: i64,
        page_size: i64,
        keyword: &str,
        proxy_type: &str,
    ) -> Result<(Vec<ProxyItem>, i64)> {
        let (all, _) = self.list_proxies_scoped(&user.team_id, 0, 10000, keyword, proxy_type)?;
        let visible: Vec<ProxyItem> = if user.user_type <= 2 {
            all
        } else {
            all.into_iter().filter(|p| p.is_public).collect()
        };
        let total = visible.len() as i64;
        let offset = (page.max(0) * page_size.max(1)) as usize;
        let slice = visible
            .into_iter()
            .skip(offset)
            .take(page_size.max(1) as usize)
            .collect();
        Ok((slice, total))
    }

    pub fn set_proxies_public(
        &self,
        requester: &UserAccount,
        ids: &[String],
        is_public: bool,
        allow_member_edit: bool,
    ) -> Result<usize> {
        let pub_val = if is_public { 1i64 } else { 0i64 };
        let edit_val = if is_public && allow_member_edit { 1i64 } else { 0i64 };
        let mut updated = 0usize;
        for id in ids {
            let n = self.conn.execute(
                "UPDATE proxies SET is_public = ?, allow_member_edit = ? WHERE id = ? AND team_id = ?",
                &[pub_val.into(), edit_val.into(), id.clone().into(), requester.team_id.clone().into()],
            )?;
            if n > 0 {
                updated += 1;
                if !is_public {
                    // 1:1 BitBrowser bulkUnpublishNotice: employee windows using unpublished proxy revert to noproxy
                    let _ = self.conn.execute(
                        "UPDATE profiles SET proxy_id = '', proxy_method = 2, proxy_type = 'noproxy', host = '', port = 0
                         WHERE proxy_id = ? AND team_id = ? AND owner_id != ?",
                        &[id.clone().into(), requester.team_id.clone().into(), requester.id.clone().into()],
                    );
                }
            }
        }
        Ok(updated)
    }

    pub fn check_proxy_duplicate(
        &self,
        team_id: &str,
        proxy_type: &str,
        host: &str,
        port: i64,
        username: &str,
        password: &str,
    ) -> Result<bool> {
        let row = self.conn.query_one(
            "SELECT id FROM proxies WHERE team_id = ? AND LOWER(proxy_type) = LOWER(?) AND host = ? AND port = ? AND proxy_user_name = ? AND proxy_password = ? LIMIT 1",
            &[
                team_id.into(),
                proxy_type.trim().into(),
                host.trim().into(),
                port.into(),
                username.trim().into(),
                password.into(),
            ],
        )?;
        Ok(row.is_some())
    }

    pub fn check_user_browser_quota(&self, user: &UserAccount, add_count: i64) -> Result<()> {
        if user.user_type == 1 || user.max_browsers <= 0 {
            return Ok(());
        }
        let current = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM profiles WHERE owner_id = ? AND deleted_at = ''",
                &[user.id.clone().into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        if current + add_count > user.max_browsers {
            return Err(anyhow!(
                "已超出可创建浏览器窗口额度（已用 {} / 总额度 {}）",
                current,
                user.max_browsers
            ));
        }
        Ok(())
    }

    pub fn set_user_quota(&self, requester: &UserAccount, user_id: &str, max_browsers: i64) -> Result<()> {
        if requester.user_type != 1 {
            return Err(anyhow!("仅主账号可分配员工窗口额度"));
        }
        self.conn.execute(
            "UPDATE users SET max_browsers = ? WHERE id = ? AND team_id = ?",
            &[max_browsers.max(0).into(), user_id.into(), requester.team_id.clone().into()],
        )?;
        Ok(())
    }

    pub fn batch_toggle_users(&self, requester: &UserAccount, ids: &[String], status: i64) -> Result<usize> {
        let mut count = 0usize;
        for id in ids {
            if self.toggle_user_status(requester, id, status).is_ok() {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn get_dashboard_overview(&self, user: &UserAccount, opened_count: i64) -> Result<serde_json::Value> {
        let total_profiles = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM profiles WHERE team_id = ? AND deleted_at = ''",
                &[user.team_id.clone().into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let recycled_count = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM profiles WHERE team_id = ? AND deleted_at != ''",
                &[user.team_id.clone().into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let total_groups = self
            .conn
            .query_one("SELECT COUNT(*) FROM groups WHERE team_id = ?", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let total_proxies = self
            .conn
            .query_one("SELECT COUNT(*) FROM proxies WHERE team_id = ?", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let active_proxies = self
            .conn
            .query_one("SELECT COUNT(*) FROM proxies WHERE team_id = ? AND status = 1", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let total_users = self
            .conn
            .query_one("SELECT COUNT(*) FROM users WHERE team_id = ?", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let enabled_users = self
            .conn
            .query_one("SELECT COUNT(*) FROM users WHERE team_id = ? AND status = 1", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let enabled_extensions = self
            .conn
            .query_one("SELECT COUNT(*) FROM extensions WHERE team_id = ? AND enabled = 1", &[user.team_id.clone().into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let today = format!("{}%", super::today_prefix());
        let today_opens = self
            .conn
            .query_one("SELECT COUNT(*) FROM open_logs WHERE opened_time ILIKE ?", &[today.into()])?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        Ok(serde_json::json!({
            "totalProfiles": total_profiles,
            "openedCount": opened_count,
            "todayOpens": today_opens,
            "recycledCount": recycled_count,
            "totalGroups": total_groups,
            "totalProxies": total_proxies,
            "activeProxies": active_proxies,
            "totalUsers": total_users,
            "enabledUsers": enabled_users,
            "enabledExtensions": enabled_extensions
        }))
    }

    pub fn share_profile(
        &self,
        requester: &UserAccount,
        profile_id: &str,
        target_username: &str,
        remark: &str,
    ) -> Result<ProfileShareItem> {
        let target = self
            .conn
            .query_one(
                "SELECT id, username, name, team_id FROM users WHERE username = ?",
                &[target_username.trim().into()],
            )?
            .ok_or_else(|| anyhow!("目标用户不存在"))?;
        let target_id = target.get_str(0);
        let target_uname = target.get_str(1);
        let target_name = target.get_str(2);
        if target.get_str(3) != requester.team_id {
            return Err(anyhow!("仅支持分享给同团队成员"));
        }
        if target_id == requester.id {
            return Err(anyhow!("不能分享给自己"));
        }
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO profile_shares (id, profile_id, shared_with_user_id, shared_by_user_id, remark, created_time)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(profile_id, shared_with_user_id) DO UPDATE SET remark=excluded.remark",
            &[
                id.clone().into(),
                profile_id.into(),
                target_id.clone().into(),
                requester.id.clone().into(),
                remark.trim().into(),
                now.clone().into(),
            ],
        )?;
        Ok(ProfileShareItem {
            id,
            profile_id: profile_id.to_string(),
            shared_with_user_id: target_id,
            shared_with_username: target_uname,
            shared_with_name: target_name,
            remark: remark.trim().to_string(),
            created_time: now,
        })
    }

    pub fn list_profile_shares(&self, profile_id: &str) -> Result<Vec<ProfileShareItem>> {
        let rows = self.conn.query(
            "SELECT ps.id, ps.profile_id, ps.shared_with_user_id, u.username, u.name, ps.remark, ps.created_time
             FROM profile_shares ps
             JOIN users u ON ps.shared_with_user_id = u.id
             WHERE ps.profile_id = ?
             ORDER BY ps.created_time DESC",
            &[profile_id.into()],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| ProfileShareItem {
                id: r.get_str(0),
                profile_id: r.get_str(1),
                shared_with_user_id: r.get_str(2),
                shared_with_username: r.get_str(3),
                shared_with_name: r.get_str(4),
                remark: r.get_str(5),
                created_time: r.get_str(6),
            })
            .collect())
    }

    pub fn remove_profile_share(&self, share_id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM profile_shares WHERE id = ?", &[share_id.into()])?;
        Ok(())
    }

    pub fn get_primary_owner(&self) -> Result<Option<UserAccount>> {
        let row = self.conn.query_one(
            "SELECT id FROM users WHERE user_type = 1 AND status = 1 ORDER BY created_time ASC LIMIT 1",
            &[],
        )?;
        match row {
            Some(r) => self.get_user_by_id(&r.get_str(0)),
            None => Ok(None),
        }
    }

    pub fn authenticate_api_key(&self, api_key: &str) -> Result<Option<UserAccount>> {
        if crate::is_production() {
            return Ok(None);
        }
        let enabled = self.get_setting("local_api_auth_enabled").unwrap_or_default();
        if enabled != "1" {
            return Ok(None);
        }
        let stored = self.get_setting("local_api_token").unwrap_or_default();
        if stored.is_empty() || api_key.trim() != stored {
            return Ok(None);
        }
        self.get_primary_owner()
    }

    pub fn transfer_profiles(
        &self,
        requester: &UserAccount,
        profile_ids: &[String],
        target_username: &str,
        target_group_id: &str,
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
        for pid in profile_ids {
            if !self.can_access_profile(requester, pid)? {
                continue;
            }
            if !target_group_id.trim().is_empty() {
                self.conn.execute(
                    "UPDATE profiles SET owner_id = ?, group_id = ? WHERE id = ? AND team_id = ?",
                    &[
                        target_id.clone().into(),
                        target_group_id.trim().into(),
                        pid.clone().into(),
                        requester.team_id.clone().into(),
                    ],
                )?;
            } else {
                self.conn.execute(
                    "UPDATE profiles SET owner_id = ? WHERE id = ? AND team_id = ?",
                    &[
                        target_id.clone().into(),
                        pid.clone().into(),
                        requester.team_id.clone().into(),
                    ],
                )?;
            }
            let _ = self.conn.execute(
                "DELETE FROM profile_shares WHERE profile_id = ? AND shared_with_user_id = ?",
                &[pid.clone().into(), target_id.clone().into()],
            );
        }
        Ok(())
    }
}
