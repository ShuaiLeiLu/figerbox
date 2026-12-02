use super::{now_str, Database};
use crate::auth::{self, totp};
use crate::models::UserAccount;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use uuid::Uuid;

impl Database {
    pub(super) fn init_v2_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS rpa_tasks (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                name TEXT NOT NULL,
                task_type TEXT NOT NULL DEFAULT 'rpa',
                frequency TEXT NOT NULL DEFAULT 'immediately',
                interval_minutes INTEGER NOT NULL DEFAULT 60,
                start_time TEXT NOT NULL DEFAULT '',
                end_time TEXT NOT NULL DEFAULT '',
                browser_ids_json TEXT NOT NULL DEFAULT '[]',
                concurrency INTEGER NOT NULL DEFAULT 2,
                timeout_seconds INTEGER NOT NULL DEFAULT 300,
                running_strategy TEXT NOT NULL DEFAULT 'skip_opened',
                steps_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'pending',
                remark TEXT NOT NULL DEFAULT '',
                created_by TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                last_run_time TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS rpa_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                task_id TEXT NOT NULL,
                team_id TEXT NOT NULL,
                browser_id TEXT NOT NULL DEFAULT '',
                browser_seq INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'success',
                content TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profile_sync_blobs (
                profile_id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                data_b64 TEXT NOT NULL DEFAULT '',
                size_bytes INTEGER NOT NULL DEFAULT 0,
                updated_by TEXT NOT NULL DEFAULT '',
                updated_time TEXT NOT NULL
            );
            "#,
        )?;
        for stmt in [
            "ALTER TABLE users ADD COLUMN two_factor_secret TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE users ADD COLUMN two_factor_enabled INTEGER NOT NULL DEFAULT 0;",
            "ALTER TABLE users ADD COLUMN require_delete_pwd INTEGER NOT NULL DEFAULT 0;",
            "ALTER TABLE users ADD COLUMN require_transfer_pwd INTEGER NOT NULL DEFAULT 0;",
        ] {
            let _ = self.conn.exec_batch(stmt);
        }
        Ok(())
    }

    // ==================== USER SECURITY (2FA + SECONDARY PASSWORD) ====================

    pub fn get_user_security(&self, user_id: &str) -> Result<Value> {
        let Some(row) = self.conn.query_one(
            "SELECT name, email, tel, COALESCE(two_factor_enabled, 0),
                    COALESCE(require_delete_pwd, 0), COALESCE(require_transfer_pwd, 0)
             FROM users WHERE id = ?",
            &[user_id.into()],
        )?
        else {
            return Err(anyhow!("用户不存在"));
        };
        Ok(json!({
            "name": row.get_str(0),
            "email": row.get_str(1),
            "tel": row.get_str(2),
            "twoFactorEnabled": row.get_bool(3),
            "requireDeletePwd": row.get_bool(4),
            "requireTransferPwd": row.get_bool(5),
        }))
    }

    pub fn update_user_security(
        &self,
        user_id: &str,
        name: Option<&str>,
        email: Option<&str>,
        require_delete_pwd: Option<bool>,
        require_transfer_pwd: Option<bool>,
    ) -> Result<()> {
        if let Some(n) = name {
            let _ = self
                .conn
                .execute("UPDATE users SET name = ? WHERE id = ?", &[n.trim().into(), user_id.into()]);
        }
        if let Some(e) = email {
            let _ = self
                .conn
                .execute("UPDATE users SET email = ? WHERE id = ?", &[e.trim().into(), user_id.into()]);
        }
        if let Some(v) = require_delete_pwd {
            let _ = self.conn.execute(
                "UPDATE users SET require_delete_pwd = ? WHERE id = ?",
                &[(if v { 1i64 } else { 0i64 }).into(), user_id.into()],
            );
        }
        if let Some(v) = require_transfer_pwd {
            let _ = self.conn.execute(
                "UPDATE users SET require_transfer_pwd = ? WHERE id = ?",
                &[(if v { 1i64 } else { 0i64 }).into(), user_id.into()],
            );
        }
        Ok(())
    }

    pub fn verify_user_password(&self, user_id: &str, password: &str) -> Result<bool> {
        let Some(row) = self
            .conn
            .query_one("SELECT password_hash FROM users WHERE id = ?", &[user_id.into()])?
        else {
            return Ok(false);
        };
        Ok(auth::verify_password(password, &row.get_str(0)))
    }

    pub fn enable_user_2fa(&self, user_id: &str, secret: &str, code: &str) -> Result<()> {
        if !totp::verify_totp_now(secret, code) {
            return Err(anyhow!("动态验证码错误或已过期，请核对验证器时间后重试"));
        }
        self.conn.execute(
            "UPDATE users SET two_factor_secret = ?, two_factor_enabled = 1 WHERE id = ?",
            &[secret.trim().into(), user_id.into()],
        )?;
        Ok(())
    }

    pub fn disable_user_2fa(&self, user_id: &str, password: &str) -> Result<()> {
        if !self.verify_user_password(user_id, password)? {
            return Err(anyhow!("登录密码验证失败"));
        }
        self.conn.execute(
            "UPDATE users SET two_factor_secret = '', two_factor_enabled = 0 WHERE id = ?",
            &[user_id.into()],
        )?;
        Ok(())
    }

    pub fn check_login_2fa(&self, user_id: &str, code: Option<&str>) -> Result<bool> {
        let Some(row) = self.conn.query_one(
            "SELECT COALESCE(two_factor_enabled, 0), COALESCE(two_factor_secret, '') FROM users WHERE id = ?",
            &[user_id.into()],
        )?
        else {
            return Ok(true);
        };
        if !row.get_bool(0) {
            return Ok(true);
        }
        let secret = row.get_str(1);
        let Some(c) = code.filter(|s| !s.trim().is_empty()) else {
            return Ok(false); // Needs 2FA code
        };
        if !totp::verify_totp_now(&secret, c) {
            return Err(anyhow!("双重验证码错误"));
        }
        Ok(true)
    }

    // ==================== RPA TASKS & LOGS ====================

    pub fn list_rpa_tasks(&self, team_id: &str) -> Result<Vec<Value>> {
        let rows = self.conn.query(
            "SELECT id, team_id, name, task_type, frequency, interval_minutes, start_time, end_time,
                    browser_ids_json, concurrency, timeout_seconds, running_strategy, steps_json,
                    status, remark, created_by, created_time, last_run_time
             FROM rpa_tasks WHERE team_id = ? ORDER BY created_time DESC",
            &[team_id.into()],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let bids: Vec<String> = serde_json::from_str(&r.get_str(8)).unwrap_or_default();
                let steps: Value = serde_json::from_str(&r.get_str(12)).unwrap_or_else(|_| json!([]));
                json!({
                    "id": r.get_str(0),
                    "teamId": r.get_str(1),
                    "name": r.get_str(2),
                    "taskType": r.get_str(3),
                    "frequency": r.get_str(4),
                    "intervalMinutes": r.get_i64(5),
                    "startTime": r.get_str(6),
                    "endTime": r.get_str(7),
                    "browserIds": bids,
                    "concurrency": r.get_i64(9),
                    "timeoutSeconds": r.get_i64(10),
                    "runningStrategy": r.get_str(11),
                    "steps": steps,
                    "status": r.get_str(13),
                    "remark": r.get_str(14),
                    "createdBy": r.get_str(15),
                    "createdTime": r.get_str(16),
                    "lastRunTime": r.get_str(17),
                })
            })
            .collect())
    }

    pub fn save_rpa_task(&self, user: &UserAccount, payload: &Value) -> Result<Value> {
        let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() {
            return Err(anyhow!("请填写任务名称"));
        }
        let id = payload
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
        let task_type = payload.get("taskType").and_then(|v| v.as_str()).unwrap_or("rpa");
        let frequency = payload.get("frequency").and_then(|v| v.as_str()).unwrap_or("immediately");
        let interval_minutes = payload.get("intervalMinutes").and_then(|v| v.as_i64()).unwrap_or(60);
        let start_time = payload.get("startTime").and_then(|v| v.as_str()).unwrap_or("");
        let end_time = payload.get("endTime").and_then(|v| v.as_str()).unwrap_or("");
        let bids_json = serde_json::to_string(payload.get("browserIds").unwrap_or(&json!([])))?;
        let concurrency = payload.get("concurrency").and_then(|v| v.as_i64()).unwrap_or(2).max(1);
        let timeout_seconds = payload.get("timeoutSeconds").and_then(|v| v.as_i64()).unwrap_or(300).max(0);
        let running_strategy = payload.get("runningStrategy").and_then(|v| v.as_str()).unwrap_or("skip_opened");
        let steps_json = serde_json::to_string(payload.get("steps").unwrap_or(&json!([])))?;
        let status = payload.get("status").and_then(|v| v.as_str()).unwrap_or("pending");
        let remark = payload.get("remark").and_then(|v| v.as_str()).unwrap_or("");
        let now = now_str();

        self.conn.execute(
            "INSERT INTO rpa_tasks (
                id, team_id, name, task_type, frequency, interval_minutes, start_time, end_time,
                browser_ids_json, concurrency, timeout_seconds, running_strategy, steps_json,
                status, remark, created_by, created_time, last_run_time
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, '')
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name, task_type=excluded.task_type, frequency=excluded.frequency,
                interval_minutes=excluded.interval_minutes, start_time=excluded.start_time,
                end_time=excluded.end_time, browser_ids_json=excluded.browser_ids_json,
                concurrency=excluded.concurrency, timeout_seconds=excluded.timeout_seconds,
                running_strategy=excluded.running_strategy, steps_json=excluded.steps_json,
                status=excluded.status, remark=excluded.remark",
            &[
                id.clone().into(),
                user.team_id.clone().into(),
                name.into(),
                task_type.into(),
                frequency.into(),
                interval_minutes.into(),
                start_time.into(),
                end_time.into(),
                bids_json.into(),
                concurrency.into(),
                timeout_seconds.into(),
                running_strategy.into(),
                steps_json.into(),
                status.into(),
                remark.into(),
                user.username.clone().into(),
                now.into(),
            ],
        )?;
        let list = self.list_rpa_tasks(&user.team_id)?;
        list.into_iter()
            .find(|x| x.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
            .ok_or_else(|| anyhow!("保存 RPA 任务失败"))
    }

    pub fn update_rpa_status(&self, team_id: &str, id: &str, status: &str, touch_run: bool) -> Result<()> {
        if touch_run {
            let now = now_str();
            self.conn.execute(
                "UPDATE rpa_tasks SET status = ?, last_run_time = ? WHERE id = ? AND team_id = ?",
                &[status.into(), now.into(), id.into(), team_id.into()],
            )?;
        } else {
            self.conn.execute(
                "UPDATE rpa_tasks SET status = ? WHERE id = ? AND team_id = ?",
                &[status.into(), id.into(), team_id.into()],
            )?;
        }
        Ok(())
    }

    pub fn delete_rpa_tasks(&self, team_id: &str, ids: &[String]) -> Result<usize> {
        let mut count = 0usize;
        for id in ids {
            let _ = self
                .conn
                .execute("DELETE FROM rpa_logs WHERE task_id = ? AND team_id = ?", &[id.clone().into(), team_id.into()]);
            let n = self
                .conn
                .execute("DELETE FROM rpa_tasks WHERE id = ? AND team_id = ?", &[id.clone().into(), team_id.into()])?;
            if n > 0 {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn add_rpa_log(
        &self,
        team_id: &str,
        task_id: &str,
        browser_id: &str,
        browser_seq: i64,
        status: &str,
        content: &str,
    ) -> Result<()> {
        let now = now_str();
        self.conn.execute(
            "INSERT INTO rpa_logs (task_id, team_id, browser_id, browser_seq, status, content, created_time)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            &[
                task_id.into(),
                team_id.into(),
                browser_id.into(),
                browser_seq.into(),
                status.into(),
                content.into(),
                now.into(),
            ],
        )?;
        Ok(())
    }

    pub fn list_rpa_logs(&self, team_id: &str, task_id: &str) -> Result<Vec<Value>> {
        let rows = self.conn.query(
            "SELECT id, task_id, browser_id, browser_seq, status, content, created_time
             FROM rpa_logs WHERE team_id = ? AND task_id = ?
             ORDER BY id DESC LIMIT 200",
            &[team_id.into(), task_id.into()],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get_i64(0),
                    "taskId": r.get_str(1),
                    "browserId": r.get_str(2),
                    "browserSeq": r.get_i64(3),
                    "status": r.get_str(4),
                    "content": r.get_str(5),
                    "createdTime": r.get_str(6),
                })
            })
            .collect())
    }

    // ==================== CROSS-DEVICE PROFILE CLOUD SYNC ====================

    pub fn push_profile_sync_blob(
        &self,
        user: &UserAccount,
        profile_id: &str,
        data_b64: &str,
    ) -> Result<Value> {
        if !self.can_access_profile(user, profile_id)? {
            return Err(anyhow!("无权同步该窗口数据"));
        }
        let now = now_str();
        let size = data_b64.len() as i64;
        self.conn.execute(
            "INSERT INTO profile_sync_blobs (profile_id, team_id, data_b64, size_bytes, updated_by, updated_time)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(profile_id) DO UPDATE SET
                data_b64=excluded.data_b64, size_bytes=excluded.size_bytes,
                updated_by=excluded.updated_by, updated_time=excluded.updated_time",
            &[
                profile_id.into(),
                user.team_id.clone().into(),
                data_b64.into(),
                size.into(),
                user.username.clone().into(),
                now.clone().into(),
            ],
        )?;
        Ok(json!({ "profileId": profile_id, "sizeBytes": size, "updatedTime": now }))
    }

    pub fn pull_profile_sync_blob(&self, user: &UserAccount, profile_id: &str) -> Result<Option<Value>> {
        if !self.can_access_profile(user, profile_id)? {
            return Err(anyhow!("无权拉取该窗口同步数据"));
        }
        let row = self.conn.query_one(
            "SELECT data_b64, size_bytes, updated_by, updated_time
             FROM profile_sync_blobs WHERE profile_id = ? AND team_id = ?",
            &[profile_id.into(), user.team_id.clone().into()],
        )?;
        Ok(row.map(|r| {
            json!({
                "profileId": profile_id,
                "dataBase64": r.get_str(0),
                "sizeBytes": r.get_i64(1),
                "updatedBy": r.get_str(2),
                "updatedTime": r.get_str(3),
            })
        }))
    }

    pub fn clear_profile_sync_blob(&self, team_id: &str, profile_id: Option<&str>) -> Result<i64> {
        match profile_id {
            Some(pid) if !pid.is_empty() => Ok(self.conn.execute(
                "DELETE FROM profile_sync_blobs WHERE profile_id = ? AND team_id = ?",
                &[pid.into(), team_id.into()],
            )?),
            _ => Ok(self.conn.execute(
                "DELETE FROM profile_sync_blobs WHERE team_id = ?",
                &[team_id.into()],
            )?),
        }
    }
}
