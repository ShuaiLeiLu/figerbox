use super::{now_str, Database};
use crate::auth::{self, totp};
use crate::db::postgres_db::{SqlRow, SqlVal};
use crate::models::UserAccount;
use anyhow::{anyhow, Result};
use postgres::IsolationLevel;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use uuid::Uuid;

const RPA_TASK_COLUMNS: &str = "id, team_id, name, task_type, frequency, interval_minutes, start_time, end_time,
    browser_ids_json, concurrency, timeout_seconds, running_strategy, steps_json,
    status, remark, created_by, created_time, last_run_time, cron_expr";

fn rpa_task_from_row(row: SqlRow) -> Value {
    let browser_ids: Vec<String> = serde_json::from_str(&row.get_str(8)).unwrap_or_default();
    let steps: Value = serde_json::from_str(&row.get_str(12)).unwrap_or_else(|_| json!([]));
    let timeout_seconds = row.get_i64(10);
    json!({
        "id": row.get_str(0),
        "teamId": row.get_str(1),
        "name": row.get_str(2),
        "taskType": row.get_str(3),
        "frequency": row.get_str(4),
        "intervalMinutes": row.get_i64(5),
        "startTime": row.get_str(6),
        "endTime": row.get_str(7),
        "browserIds": browser_ids,
        "concurrency": row.get_i64(9),
        "timeoutSec": timeout_seconds,
        "timeoutSeconds": timeout_seconds,
        "runningStrategy": row.get_str(11),
        "steps": steps,
        "status": row.get_str(13),
        "remark": row.get_str(14),
        "createdBy": row.get_str(15),
        "createdTime": row.get_str(16),
        "lastRunTime": row.get_str(17),
        "cronExpr": row.get_str(18),
    })
}

struct ManualRpaTask {
    task: Value,
    profile_ids: Vec<String>,
    browser_ids_json: String,
    steps_json: String,
    claim_state: String,
}

fn manual_rpa_revision(task_id: &str, claim_state: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"manual-rpa-revision-v1");
    hash.update((task_id.len() as u64).to_be_bytes());
    hash.update(task_id.as_bytes());
    hash.update(claim_state.as_bytes());
    hex::encode(hash.finalize())
}

fn inactive_rpa_state_for_revision(task_id: &str, state: String, revision: &str) -> SqlVal {
    if !state.starts_with("active:") && manual_rpa_revision(task_id, &state) == revision {
        state.into()
    } else {
        SqlVal::Null
    }
}

fn manual_step_field<'a>(step: &'a Value, name: &str) -> Option<&'a Value> {
    step.get(name).filter(|value| !value.is_null())
}

fn manual_step_integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.trim().parse().ok())
}

fn manual_rpa_url(raw: &str) -> Option<url::Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 4096 || raw.contains(['"', '\\'])
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let absolute = raw
        .split_once("://")
        .filter(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let location = absolute.map_or(raw, |(_, location)| location);
    let authority = location.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let parsed = if absolute.is_some() {
        url::Url::parse(raw)
    } else {
        if !authority.starts_with('[') {
            if let Some((host, _)) = authority.split_once(':') {
                // An unqualified scheme-like string is ambiguous with a bare host and port.
                if !host.contains('.') && !host.eq_ignore_ascii_case("localhost") {
                    return None;
                }
            }
        }
        url::Url::parse(&format!("https://{raw}"))
    }
    .ok()?;
    (matches!(parsed.scheme(), "http" | "https")
        && parsed.host().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.as_str().len() <= 4096)
        .then_some(parsed)
}

fn manual_rpa_selector(step: &Value) -> Option<&str> {
    let selector = step["selector"].as_str()?.trim();
    (!selector.is_empty() && selector.len() <= 512 && !selector.chars().any(char::is_control))
        .then_some(selector)
}

fn manual_rpa_step(step: &Value) -> Option<Value> {
    if !step.is_object() {
        return None;
    }
    let kind = manual_step_field(step, "type").map_or(Some("open_url"), Value::as_str)?;
    let legacy_value = manual_step_field(step, "value");
    let ordinary = match kind {
        "" | "open_url" | "url" => {
            let mut raw = manual_step_field(step, "url").map_or(Some(""), Value::as_str)?;
            if raw.trim().is_empty() {
                raw = legacy_value?.as_str()?;
            }
            let url = manual_rpa_url(raw)?;
            let mut ordinary = json!({"type": "open_url", "url": url.to_string()});
            if let Some(wait) = manual_step_field(step, "waitMs") {
                ordinary["waitMs"] = json!(u64::try_from(manual_step_integer(wait)?).ok()?);
            }
            ordinary
        }
        "delay" | "wait" => {
            let ms = match manual_step_field(step, "ms").or(legacy_value) {
                Some(value) => u64::try_from(manual_step_integer(value)?).ok()?,
                None => 2000,
            };
            json!({"type": "delay", "ms": ms})
        }
        "scroll" => {
            let pixels = match manual_step_field(step, "pixels").or(legacy_value) {
                Some(value) => manual_step_integer(value)?,
                None => 600,
            };
            if pixels == 0 || !(-5000..=5000).contains(&pixels) {
                return None;
            }
            json!({"type": "scroll", "pixels": pixels})
        }
        "click" => json!({"type": "click", "selector": manual_rpa_selector(step)?}),
        "input" => {
            let selector = manual_rpa_selector(step)?;
            let text = manual_step_field(step, "text").or(legacy_value)
                .map_or(Some(""), Value::as_str)?;
            if text.len() > 16 * 1024
                || text.chars().any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
            {
                return None;
            }
            json!({"type": "input", "selector": selector, "text": text})
        }
        _ => return None,
    };
    Some(ordinary)
}

fn manual_rpa_task_from_row(row: SqlRow) -> Option<ManualRpaTask> {
    let browser_ids_json = row.get_str(8);
    let steps_json = row.get_str(12);
    let claim_state = row.get_str(19);
    let revision = manual_rpa_revision(&row.get_str(0), &claim_state);
    let mut task = rpa_task_from_row(row);
    let profiles = task["browserIds"].as_array()?;
    let steps = task["steps"].as_array()?;
    if !(1..=100).contains(&profiles.len()) || !(1..=100).contains(&steps.len()) {
        return None;
    }
    let mut seen = HashSet::with_capacity(profiles.len());
    let mut profile_ids = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let id = profile.as_str()?;
        if id.trim().is_empty() || id.contains('\0') || !seen.insert(id) {
            return None;
        }
        profile_ids.push(id.to_owned());
    }

    let ordinary_steps = steps.iter().map(manual_rpa_step).collect::<Option<Vec<_>>>()?;
    let concurrency = task["concurrency"].as_i64()?.clamp(1, 10);
    task["steps"] = json!(ordinary_steps);
    task["concurrency"] = json!(concurrency);
    task["manualRevision"] = json!(revision);
    Some(ManualRpaTask {
        task,
        profile_ids,
        browser_ids_json,
        steps_json,
        claim_state,
    })
}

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
                cron_expr TEXT NOT NULL DEFAULT '',
                interval_minutes BIGINT NOT NULL DEFAULT 60,
                start_time TEXT NOT NULL DEFAULT '',
                end_time TEXT NOT NULL DEFAULT '',
                browser_ids_json TEXT NOT NULL DEFAULT '[]',
                concurrency BIGINT NOT NULL DEFAULT 2,
                timeout_seconds BIGINT NOT NULL DEFAULT 300,
                running_strategy TEXT NOT NULL DEFAULT 'skip_opened',
                steps_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'pending',
                remark TEXT NOT NULL DEFAULT '',
                created_by TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                last_run_time TEXT NOT NULL DEFAULT '',
                manual_run_claim TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS rpa_logs (
                id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
                task_id TEXT NOT NULL,
                team_id TEXT NOT NULL,
                browser_id TEXT NOT NULL DEFAULT '',
                browser_seq BIGINT NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'success',
                content TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profile_sync_blobs (
                profile_id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                data_b64 TEXT NOT NULL DEFAULT '',
                size_bytes BIGINT NOT NULL DEFAULT 0,
                updated_by TEXT NOT NULL DEFAULT '',
                updated_time TEXT NOT NULL
            );
            DO $migration$
            BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conrelid = 'profile_sync_blobs'::regclass
                      AND conname = 'profile_sync_blobs_profile_fk'
                ) THEN
                    -- Existing installations may have orphaned backups. Enforce
                    -- new writes and cascade future deletions without removing old data.
                    ALTER TABLE profile_sync_blobs ADD CONSTRAINT profile_sync_blobs_profile_fk
                        FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE NOT VALID;
                END IF;
            EXCEPTION WHEN duplicate_object THEN NULL;
            END
            $migration$;
            "#,
        )?;
        for stmt in [
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS two_factor_secret TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS two_factor_enabled BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS require_delete_pwd BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS require_transfer_pwd BIGINT NOT NULL DEFAULT 0;",
            "ALTER TABLE rpa_tasks ADD COLUMN IF NOT EXISTS cron_expr TEXT NOT NULL DEFAULT '';",
            "ALTER TABLE rpa_tasks ADD COLUMN IF NOT EXISTS manual_run_claim TEXT NOT NULL DEFAULT '';",
        ] {
            self.conn.exec_batch(stmt)?;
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
            &format!("SELECT {RPA_TASK_COLUMNS} FROM rpa_tasks WHERE team_id = ? ORDER BY created_time DESC"),
            &[team_id.into()],
        )?;
        Ok(rows.into_iter().map(rpa_task_from_row).collect())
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
        let text = |key| payload.get(key).and_then(Value::as_str).map_or(SqlVal::Null, SqlVal::from);
        let number = |key| payload.get(key).and_then(Value::as_i64);
        let browser_ids = payload.get("browserIds").map(serde_json::to_string).transpose()?.map_or(SqlVal::Null, SqlVal::from);
        let steps = payload.get("steps").map(serde_json::to_string).transpose()?.map_or(SqlVal::Null, SqlVal::from);
        let timeout_seconds = number("timeoutSec").or_else(|| number("timeoutSeconds")).map(|value| value.max(0));

        let row = self.conn.query_one(
            &format!("INSERT INTO rpa_tasks (
                id, team_id, name, task_type, frequency, interval_minutes, start_time, end_time,
                browser_ids_json, concurrency, timeout_seconds, running_strategy, steps_json,
                status, remark, created_by, created_time, cron_expr, manual_run_claim
             ) VALUES (
                $1, $2, $3, COALESCE($4, 'rpa'), COALESCE($5, 'immediately'),
                COALESCE($6::bigint, 60), COALESCE($7, ''), COALESCE($8, ''), COALESCE($9, '[]'),
                COALESCE($10::bigint, 2), COALESCE($11::bigint, 300), COALESCE($12, 'skip_opened'),
                COALESCE($13, '[]'), COALESCE($14, 'pending'), COALESCE($15, ''), $16, $17, COALESCE($18, ''), $19
             )
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name, task_type=COALESCE($4, rpa_tasks.task_type),
                frequency=COALESCE($5, rpa_tasks.frequency), interval_minutes=COALESCE($6, rpa_tasks.interval_minutes),
                start_time=COALESCE($7, rpa_tasks.start_time), end_time=COALESCE($8, rpa_tasks.end_time),
                browser_ids_json=COALESCE($9, rpa_tasks.browser_ids_json),
                concurrency=COALESCE($10, rpa_tasks.concurrency), timeout_seconds=COALESCE($11, rpa_tasks.timeout_seconds),
                running_strategy=COALESCE($12, rpa_tasks.running_strategy), steps_json=COALESCE($13, rpa_tasks.steps_json),
                status=COALESCE($14, rpa_tasks.status), remark=COALESCE($15, rpa_tasks.remark),
                cron_expr=COALESCE($18, rpa_tasks.cron_expr)
             WHERE rpa_tasks.team_id = excluded.team_id
                AND rpa_tasks.manual_run_claim NOT LIKE 'active:%'
             RETURNING {RPA_TASK_COLUMNS}"),
            &[
                id.into(),
                user.team_id.clone().into(),
                name.into(),
                text("taskType"),
                text("frequency"),
                number("intervalMinutes").into(),
                text("startTime"),
                text("endTime"),
                browser_ids,
                number("concurrency").map(|value| value.max(1)).into(),
                timeout_seconds.into(),
                text("runningStrategy"),
                steps,
                text("status"),
                text("remark"),
                user.username.clone().into(),
                now_str().into(),
                text("cronExpr"),
                format!("new:{}", Uuid::new_v4().simple()).into(),
            ],
        )?;
        row.map(rpa_task_from_row).ok_or_else(|| anyhow!("任务不存在、正在运行或无权编辑"))
    }

    fn manual_rpa_task(&self, user: &UserAccount, id: &str) -> Result<Option<ManualRpaTask>> {
        let row = self.conn.query_one(
            &format!("SELECT {RPA_TASK_COLUMNS}, manual_run_claim FROM rpa_tasks
                      WHERE id = ? AND team_id = ? AND task_type = 'rpa'"),
            &[id.into(), user.team_id.clone().into()],
        )?;
        let Some(task) = row.and_then(manual_rpa_task_from_row) else {
            return Ok(None);
        };
        if self.visible_profile_ids(user, &task.profile_ids, false)? != task.profile_ids {
            return Ok(None);
        }
        Ok(Some(task))
    }

    pub fn get_manual_rpa_task(&self, user: &UserAccount, id: &str) -> Result<Option<Value>> {
        Ok(self.manual_rpa_task(user, id)?.map(|task| task.task))
    }

    pub fn claim_manual_rpa_task(
        &self,
        user: &UserAccount,
        id: &str,
        tag: &str,
        revision: &str,
    ) -> Result<Option<Value>> {
        let Some(task) = self.manual_rpa_task(user, id)? else {
            return Ok(None);
        };
        let active = format!("active:{tag}");
        let expected = inactive_rpa_state_for_revision(id, task.claim_state, revision);
        let mut params = vec![
            now_str().into(),
            active.clone().into(),
            id.into(),
            user.team_id.clone().into(),
            task.browser_ids_json.clone().into(),
            task.steps_json.into(),
            active.into(),
            expected,
            task.browser_ids_json.into(),
        ];
        let scope = Self::profile_access_scope(user, &mut params);
        let row = self.conn.query_one(
            &format!("UPDATE rpa_tasks
                      SET last_run_time = CASE WHEN manual_run_claim LIKE 'active:%'
                                              THEN last_run_time ELSE ? END,
                          status = 'running', manual_run_claim = ?
                      WHERE id = ? AND team_id = ? AND task_type = 'rpa'
                        AND browser_ids_json = ? AND steps_json = ?
                        AND (manual_run_claim = ? OR (
                            manual_run_claim = ? AND status NOT IN ('running', 'paused')
                        ))
                        AND NOT EXISTS (
                            SELECT 1 FROM jsonb_array_elements_text(?::text::jsonb) AS requested(profile_id)
                            WHERE NOT EXISTS (
                                SELECT 1 FROM profiles p
                                WHERE p.id = requested.profile_id AND p.deleted_at = '' AND {scope}
                            )
                        )
                      RETURNING {RPA_TASK_COLUMNS}, manual_run_claim"),
            &params,
        )?;
        Ok(row.and_then(manual_rpa_task_from_row).map(|task| task.task))
    }

    pub fn finish_manual_rpa_task(
        &self,
        team_id: &str,
        id: &str,
        tag: &str,
        revision: &str,
    ) -> Result<bool> {
        let Some(row) = self.conn.query_one(
            "SELECT manual_run_claim FROM rpa_tasks WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )? else {
            return Ok(false);
        };
        let expected = inactive_rpa_state_for_revision(id, row.get_str(0), revision);
        let active = format!("active:{tag}");
        let finished = format!("finished:{tag}");
        // If the claim arrives first, finish that same run. Otherwise replacing
        // the matching inactive state prevents a late claim from acquiring it.
        let updated = self.conn.execute(
            "UPDATE rpa_tasks SET status = CASE WHEN manual_run_claim = ? THEN 'idle' ELSE status END,
                 manual_run_claim = ?
             WHERE id = ? AND team_id = ? AND manual_run_claim IN (?, ?, ?)",
            &[
                active.clone().into(),
                finished.clone().into(),
                id.into(),
                team_id.into(),
                active.into(),
                finished.into(),
                expected,
            ],
        )?;
        Ok(updated != 0)
    }

    pub fn update_rpa_status(&self, team_id: &str, id: &str, status: &str, touch_run: bool) -> Result<()> {
        let updated = if touch_run {
            let now = now_str();
            self.conn.execute(
                "UPDATE rpa_tasks SET status = ?, last_run_time = ?
                 WHERE id = ? AND team_id = ? AND manual_run_claim NOT LIKE 'active:%'",
                &[status.into(), now.into(), id.into(), team_id.into()],
            )?
        } else {
            self.conn.execute(
                "UPDATE rpa_tasks SET status = ?
                 WHERE id = ? AND team_id = ? AND manual_run_claim NOT LIKE 'active:%'",
                &[status.into(), id.into(), team_id.into()],
            )?
        };
        if updated == 0 {
            return Err(anyhow!("任务不存在、已被领取或无权操作"));
        }
        Ok(())
    }

    pub fn delete_rpa_tasks(&self, team_id: &str, ids: &[String]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let team_id = team_id.to_owned();
        let ids = ids.to_vec();
        self.conn.run(move |client| {
            // The log delete must see log writes that commit while the task lock waits.
            let mut tx = client
                .build_transaction()
                .isolation_level(IsolationLevel::ReadCommitted)
                .start()?;
            let locked = tx.query(
                "SELECT id, manual_run_claim LIKE 'active:%' FROM rpa_tasks
                 WHERE team_id = $1 AND id = ANY($2::text[])
                 ORDER BY id FOR UPDATE",
                &[&team_id, &ids],
            )?;
            if locked.iter().any(|row| row.get::<_, bool>(1)) {
                return Err(anyhow!("请先结束已领取的手动任务再删除"));
            }
            let locked_ids = locked
                .into_iter()
                .map(|row| row.get::<_, String>(0))
                .collect::<Vec<_>>();
            if locked_ids.is_empty() {
                return Ok(0);
            }
            tx.execute(
                "DELETE FROM rpa_logs WHERE team_id = $1 AND task_id = ANY($2::text[])",
                &[&team_id, &locked_ids],
            )?;
            let count = usize::try_from(tx.execute(
                "DELETE FROM rpa_tasks WHERE team_id = $1 AND id = ANY($2::text[])",
                &[&team_id, &locked_ids],
            )?)?;
            tx.commit()?;
            Ok(count)
        })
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
        let inserted = self.conn.execute(
            "INSERT INTO rpa_logs (task_id, team_id, browser_id, browser_seq, status, content, created_time)
             SELECT id, team_id, ?, ?, ?, ?, ? FROM rpa_tasks
             WHERE id = ? AND team_id = ?
             FOR KEY SHARE",
            &[
                browser_id.into(),
                browser_seq.into(),
                status.into(),
                content.into(),
                now.into(),
                task_id.into(),
                team_id.into(),
            ],
        )?;
        if inserted == 0 {
            return Err(anyhow!("任务不存在或无权写入日志"));
        }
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
        let now = now_str();
        let size = data_b64.len() as i64;
        let mut params = vec![data_b64.into(), size.into(), user.username.clone().into(), now.clone().into(), profile_id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let written = self.conn.execute(
            &format!("INSERT INTO profile_sync_blobs (profile_id, team_id, data_b64, size_bytes, updated_by, updated_time)
             SELECT p.id, p.team_id, ?, ?, ?, ? FROM profiles p WHERE p.id = ? AND {scope} FOR SHARE OF p
             ON CONFLICT(profile_id) DO UPDATE SET
                team_id=excluded.team_id, data_b64=excluded.data_b64, size_bytes=excluded.size_bytes,
                updated_by=excluded.updated_by, updated_time=excluded.updated_time"),
            &params,
        )?;
        anyhow::ensure!(written == 1, "无权同步该窗口数据");
        Ok(json!({ "profileId": profile_id, "sizeBytes": size, "updatedTime": now }))
    }

    pub fn pull_profile_sync_blob(&self, user: &UserAccount, profile_id: &str) -> Result<Option<Value>> {
        let mut params = vec![profile_id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let row = self.conn.query_one(
            &format!("SELECT b.data_b64, b.size_bytes, b.updated_by, b.updated_time, b.profile_id IS NOT NULL
                FROM profiles p LEFT JOIN profile_sync_blobs b ON b.profile_id=p.id AND b.team_id=p.team_id
                WHERE p.id = ? AND {scope}"),
            &params,
        )?.ok_or_else(|| anyhow!("无权拉取该窗口同步数据"))?;
        Ok(row.get_bool(4).then(|| {
            let r = row;
            json!({
                "profileId": profile_id,
                "dataBase64": r.get_str(0),
                "sizeBytes": r.get_i64(1),
                "updatedBy": r.get_str(2),
                "updatedTime": r.get_str(3),
            })
        }))
    }

    pub fn clear_profile_sync_blob(&self, user: &UserAccount, profile_id: Option<&str>) -> Result<i64> {
        let mut params = vec![user.team_id.clone().into()];
        // Team-wide administrators may explicitly clear legacy snapshots even
        // when the original profile no longer exists. Members need a visible profile.
        let visibility = if user.user_type <= 2 {
            String::new()
        } else {
            let scope = Self::profile_access_scope(user, &mut params);
            format!(" AND EXISTS (SELECT 1 FROM profiles p WHERE p.id=b.profile_id AND {scope})")
        };
        let selection = if let Some(id) = profile_id {
            anyhow::ensure!(!id.trim().is_empty(), "窗口 ID 不能为空");
            params.push(id.into());
            " AND b.profile_id = ?"
        } else { "" };
        self.conn.execute(&format!("DELETE FROM profile_sync_blobs b
            WHERE b.team_id = ?{visibility}{selection}"), &params)
    }
}
