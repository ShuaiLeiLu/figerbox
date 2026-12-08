use super::{now_str, Database};
use crate::db::postgres_db::{SqlRow, SqlVal};
use crate::models::{
    FeedbackAttachment, FeedbackAttachmentStored, FeedbackEnvInfo, FeedbackRecord, UserAccount,
};
use anyhow::Result;
use std::collections::HashMap;

const FEEDBACK_SELECT_COLS: &str = "
    id, team_id, user_id, username, role_name, kind, module, severity,
    title, description, contact, env_json, sync_status, github_repo,
    github_issue_number, github_issue_url, github_issue_state,
    sync_error, retry_count, last_sync_time, created_time, updated_time
";

fn row_to_feedback(r: &SqlRow) -> FeedbackRecord {
    let env_json = r.get_str(11);
    let env: FeedbackEnvInfo = serde_json::from_str(&env_json).unwrap_or_default();
    FeedbackRecord {
        id: r.get_str(0),
        team_id: r.get_str(1),
        user_id: r.get_str(2),
        username: r.get_str(3),
        role_name: r.get_str(4),
        kind: r.get_str(5),
        module: r.get_str(6),
        severity: r.get_str(7),
        title: r.get_str(8),
        description: r.get_str(9),
        contact: r.get_str(10),
        env,
        attachments: Vec::new(),
        sync_status: r.get_str(12),
        github_repo: r.get_str(13),
        github_issue_number: r.get_i64(14),
        github_issue_url: r.get_str(15),
        github_issue_state: r.get_str(16),
        sync_error: r.get_str(17),
        retry_count: r.get_i64(18),
        last_sync_time: r.get_str(19),
        created_time: r.get_str(20),
        updated_time: r.get_str(21),
    }
}

fn row_to_attachment(r: &SqlRow) -> FeedbackAttachmentStored {
    FeedbackAttachmentStored {
        meta: FeedbackAttachment {
            id: r.get_str(0),
            feedback_id: r.get_str(1),
            filename: r.get_str(3),
            mime_type: r.get_str(4),
            size_bytes: r.get_i64(5),
            access_token: r.get_str(7),
            created_time: r.get_str(8),
        },
        user_id: r.get_str(2),
        storage_path: r.get_str(6),
    }
}

impl Database {
    pub(super) fn init_feedback_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS feedbacks (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL DEFAULT '',
                user_id TEXT NOT NULL,
                username TEXT NOT NULL,
                role_name TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                module TEXT NOT NULL DEFAULT 'other',
                severity TEXT NOT NULL DEFAULT 'normal',
                title TEXT NOT NULL,
                description TEXT NOT NULL,
                contact TEXT NOT NULL DEFAULT '',
                env_json TEXT NOT NULL DEFAULT '{}',
                sync_status TEXT NOT NULL DEFAULT 'pending',
                github_repo TEXT NOT NULL DEFAULT '',
                github_issue_number BIGINT NOT NULL DEFAULT 0,
                github_issue_url TEXT NOT NULL DEFAULT '',
                github_issue_state TEXT NOT NULL DEFAULT '',
                sync_error TEXT NOT NULL DEFAULT '',
                retry_count BIGINT NOT NULL DEFAULT 0,
                last_sync_time TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                updated_time TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_feedbacks_user_time
                ON feedbacks(user_id, created_time DESC);
            CREATE INDEX IF NOT EXISTS idx_feedbacks_team_time
                ON feedbacks(team_id, created_time DESC);
            CREATE INDEX IF NOT EXISTS idx_feedbacks_sync_status
                ON feedbacks(sync_status);
            CREATE INDEX IF NOT EXISTS idx_feedbacks_repo_issue
                ON feedbacks(github_repo, github_issue_number);

            CREATE TABLE IF NOT EXISTS feedback_attachments (
                id TEXT PRIMARY KEY,
                feedback_id TEXT NOT NULL DEFAULT '',
                user_id TEXT NOT NULL,
                filename TEXT NOT NULL,
                mime_type TEXT NOT NULL,
                size_bytes BIGINT NOT NULL,
                storage_path TEXT NOT NULL,
                access_token TEXT NOT NULL,
                created_time TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_feedback_att_fid
                ON feedback_attachments(feedback_id);
            CREATE INDEX IF NOT EXISTS idx_feedback_att_user_time
                ON feedback_attachments(user_id, created_time DESC);
            "#,
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_feedback_attachment(
        &self,
        id: &str,
        user_id: &str,
        filename: &str,
        mime_type: &str,
        size_bytes: i64,
        storage_path: &str,
        access_token: &str,
    ) -> Result<FeedbackAttachment> {
        let now = now_str();
        self.conn.execute(
            "INSERT INTO feedback_attachments (
                id, feedback_id, user_id, filename, mime_type, size_bytes,
                storage_path, access_token, created_time
            ) VALUES (?, '', ?, ?, ?, ?, ?, ?, ?)",
            &[
                id.into(),
                user_id.into(),
                filename.into(),
                mime_type.into(),
                size_bytes.into(),
                storage_path.into(),
                access_token.into(),
                now.clone().into(),
            ],
        )?;
        Ok(FeedbackAttachment {
            id: id.to_string(),
            feedback_id: String::new(),
            filename: filename.to_string(),
            mime_type: mime_type.to_string(),
            size_bytes,
            access_token: access_token.to_string(),
            created_time: now,
        })
    }

    pub fn get_feedback_attachment(&self, id: &str) -> Result<Option<FeedbackAttachmentStored>> {
        let row = self.conn.query_one(
            "SELECT id, feedback_id, user_id, filename, mime_type, size_bytes,
                    storage_path, access_token, created_time
             FROM feedback_attachments
             WHERE id = ?",
            &[id.into()],
        )?;
        Ok(row.as_ref().map(row_to_attachment))
    }

    pub fn list_attachments_for_feedback(&self, feedback_id: &str) -> Result<Vec<FeedbackAttachment>> {
        let rows = self.conn.query(
            "SELECT id, feedback_id, user_id, filename, mime_type, size_bytes,
                    storage_path, access_token, created_time
             FROM feedback_attachments
             WHERE feedback_id = ?
             ORDER BY created_time ASC",
            &[feedback_id.into()],
        )?;
        Ok(rows.iter().map(|r| row_to_attachment(r).meta).collect())
    }

    pub fn attach_files_to_feedback(
        &self,
        user_id: &str,
        feedback_id: &str,
        attachment_ids: &[String],
    ) -> Result<Vec<FeedbackAttachment>> {
        let mut attached = Vec::new();
        for att_id in attachment_ids.iter().take(4) {
            let trimmed = att_id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let updated = self.conn.execute(
                "UPDATE feedback_attachments
                 SET feedback_id = ?
                 WHERE id = ? AND user_id = ? AND feedback_id = ''",
                &[feedback_id.into(), trimmed.into(), user_id.into()],
            )?;
            if updated > 0 {
                if let Some(stored) = self.get_feedback_attachment(trimmed)? {
                    attached.push(stored.meta);
                }
            }
        }
        Ok(attached)
    }

    pub fn cleanup_orphan_attachments(&self, older_than: &str) -> Result<Vec<String>> {
        let rows = self.conn.query(
            "SELECT id, storage_path FROM feedback_attachments
             WHERE feedback_id = '' AND created_time < ?",
            &[older_than.into()],
        )?;
        let mut paths = Vec::new();
        for r in rows {
            let id = r.get_str(0);
            let path = r.get_str(1);
            let _ = self.conn.execute(
                "DELETE FROM feedback_attachments WHERE id = ? AND feedback_id = ''",
                &[id.into()],
            );
            paths.push(path);
        }
        Ok(paths)
    }

    pub fn hydrate_feedback_attachments(&self, records: &mut [FeedbackRecord]) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        let ph = vec!["?"; records.len()].join(",");
        let params: Vec<SqlVal> = records.iter().map(|r| r.id.clone().into()).collect();
        let sql = format!(
            "SELECT id, feedback_id, user_id, filename, mime_type, size_bytes,
                    storage_path, access_token, created_time
             FROM feedback_attachments
             WHERE feedback_id IN ({})
             ORDER BY created_time ASC",
            ph
        );
        let rows = self.conn.query(&sql, &params)?;
        let mut map: HashMap<String, Vec<FeedbackAttachment>> = HashMap::new();
        for r in &rows {
            let att = row_to_attachment(r).meta;
            map.entry(att.feedback_id.clone()).or_default().push(att);
        }
        for rec in records.iter_mut() {
            if let Some(list) = map.remove(&rec.id) {
                rec.attachments = list;
            }
        }
        Ok(())
    }

    pub fn count_recent_feedbacks(
        &self,
        user_id: &str,
        since_short: &str,
        since_hour: &str,
    ) -> Result<(i64, i64)> {
        let short_cnt = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM feedbacks WHERE user_id = ? AND created_time >= ?",
                &[user_id.into(), since_short.into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        let hour_cnt = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM feedbacks WHERE user_id = ? AND created_time >= ?",
                &[user_id.into(), since_hour.into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        Ok((short_cnt, hour_cnt))
    }

    pub fn find_duplicate_feedback(
        &self,
        user_id: &str,
        kind: &str,
        title: &str,
        description: &str,
        since_time: &str,
    ) -> Result<Option<FeedbackRecord>> {
        let sql = format!(
            "SELECT {} FROM feedbacks
             WHERE user_id = ? AND kind = ? AND title = ? AND description = ? AND created_time >= ?
             ORDER BY created_time DESC LIMIT 1",
            FEEDBACK_SELECT_COLS
        );
        let row = self.conn.query_one(
            &sql,
            &[
                user_id.into(),
                kind.into(),
                title.into(),
                description.into(),
                since_time.into(),
            ],
        )?;
        let mut rec = match row {
            Some(r) => row_to_feedback(&r),
            None => return Ok(None),
        };
        rec.attachments = self.list_attachments_for_feedback(&rec.id)?;
        Ok(Some(rec))
    }

    pub fn insert_feedback(&self, rec: &FeedbackRecord) -> Result<()> {
        let env_json = serde_json::to_string(&rec.env).unwrap_or_else(|_| "{}".to_string());
        self.conn.execute(
            "INSERT INTO feedbacks (
                id, team_id, user_id, username, role_name, kind, module, severity,
                title, description, contact, env_json, sync_status, github_repo,
                github_issue_number, github_issue_url, github_issue_state,
                sync_error, retry_count, last_sync_time, created_time, updated_time
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                rec.id.clone().into(),
                rec.team_id.clone().into(),
                rec.user_id.clone().into(),
                rec.username.clone().into(),
                rec.role_name.clone().into(),
                rec.kind.clone().into(),
                rec.module.clone().into(),
                rec.severity.clone().into(),
                rec.title.clone().into(),
                rec.description.clone().into(),
                rec.contact.clone().into(),
                env_json.into(),
                rec.sync_status.clone().into(),
                rec.github_repo.clone().into(),
                rec.github_issue_number.into(),
                rec.github_issue_url.clone().into(),
                rec.github_issue_state.clone().into(),
                rec.sync_error.clone().into(),
                rec.retry_count.into(),
                rec.last_sync_time.clone().into(),
                rec.created_time.clone().into(),
                rec.updated_time.clone().into(),
            ],
        )?;
        Ok(())
    }

    pub fn get_feedback_by_id(&self, id: &str) -> Result<Option<FeedbackRecord>> {
        let sql = format!("SELECT {} FROM feedbacks WHERE id = ?", FEEDBACK_SELECT_COLS);
        let row = self.conn.query_one(&sql, &[id.into()])?;
        let mut rec = match row {
            Some(r) => row_to_feedback(&r),
            None => return Ok(None),
        };
        rec.attachments = self.list_attachments_for_feedback(&rec.id)?;
        Ok(Some(rec))
    }

    pub fn get_feedback_by_github_issue(
        &self,
        repo: &str,
        issue_number: i64,
    ) -> Result<Option<FeedbackRecord>> {
        let sql = format!(
            "SELECT {} FROM feedbacks
             WHERE LOWER(github_repo) = LOWER(?) AND github_issue_number = ?
             LIMIT 1",
            FEEDBACK_SELECT_COLS
        );
        let row = self.conn.query_one(&sql, &[repo.into(), issue_number.into()])?;
        Ok(row.as_ref().map(row_to_feedback))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn list_feedbacks_scoped(
        &self,
        user: &UserAccount,
        only_mine: bool,
        kind: &str,
        sync_status: &str,
        issue_state: &str,
        keyword: &str,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<FeedbackRecord>, i64)> {
        let is_admin = user.user_type <= 2;
        let mut where_parts: Vec<String> = Vec::new();
        let mut params: Vec<SqlVal> = Vec::new();

        if !is_admin || only_mine {
            where_parts.push("user_id = ?".to_string());
            params.push(user.id.clone().into());
        } else if !user.team_id.is_empty() {
            where_parts.push("team_id = ?".to_string());
            params.push(user.team_id.clone().into());
        }

        if !kind.trim().is_empty() && kind != "all" {
            where_parts.push("kind = ?".to_string());
            params.push(kind.trim().into());
        }
        if !sync_status.trim().is_empty() && sync_status != "all" {
            where_parts.push("sync_status = ?".to_string());
            params.push(sync_status.trim().into());
        }
        if !issue_state.trim().is_empty() && issue_state != "all" {
            where_parts.push("github_issue_state = ?".to_string());
            params.push(issue_state.trim().into());
        }
        if !keyword.trim().is_empty() {
            where_parts.push(
                "(title ILIKE ? OR description ILIKE ? OR username ILIKE ? OR id ILIKE ?)"
                    .to_string(),
            );
            let kw = format!("%{}%", keyword.trim());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.into());
        }

        let where_sql = if where_parts.is_empty() {
            "1=1".to_string()
        } else {
            where_parts.join(" AND ")
        };

        let total = self
            .conn
            .query_one(
                &format!("SELECT COUNT(*) FROM feedbacks WHERE {}", where_sql),
                &params,
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let limit = page_size.clamp(1, 100);
        let offset = page.max(0) * limit;
        let mut qparams = params;
        qparams.push(limit.into());
        qparams.push(offset.into());

        let sql = format!(
            "SELECT {} FROM feedbacks
             WHERE {}
             ORDER BY created_time DESC
             LIMIT ? OFFSET ?",
            FEEDBACK_SELECT_COLS, where_sql
        );
        let rows = self.conn.query(&sql, &qparams)?;
        let mut list: Vec<FeedbackRecord> = rows.iter().map(row_to_feedback).collect();
        self.hydrate_feedback_attachments(&mut list)?;
        Ok((list, total))
    }

    pub fn update_feedback_sync_success(
        &self,
        id: &str,
        repo: &str,
        issue_number: i64,
        issue_url: &str,
        issue_state: &str,
    ) -> Result<()> {
        let now = now_str();
        self.conn.execute(
            "UPDATE feedbacks
             SET sync_status = 'synced',
                 github_repo = ?,
                 github_issue_number = ?,
                 github_issue_url = ?,
                 github_issue_state = ?,
                 sync_error = '',
                 last_sync_time = ?,
                 updated_time = ?
             WHERE id = ?",
            &[
                repo.into(),
                issue_number.into(),
                issue_url.into(),
                issue_state.into(),
                now.clone().into(),
                now.into(),
                id.into(),
            ],
        )?;
        Ok(())
    }

    pub fn update_feedback_sync_failure(
        &self,
        id: &str,
        sync_status: &str,
        err_msg: &str,
        increment_retry: bool,
    ) -> Result<()> {
        let now = now_str();
        let sql = if increment_retry {
            "UPDATE feedbacks
             SET sync_status = ?,
                 sync_error = ?,
                 retry_count = retry_count + 1,
                 last_sync_time = ?,
                 updated_time = ?
             WHERE id = ?"
        } else {
            "UPDATE feedbacks
             SET sync_status = ?,
                 sync_error = ?,
                 last_sync_time = ?,
                 updated_time = ?
             WHERE id = ?"
        };
        self.conn.execute(
            sql,
            &[
                sync_status.into(),
                err_msg.into(),
                now.clone().into(),
                now.into(),
                id.into(),
            ],
        )?;
        Ok(())
    }

    pub fn update_feedback_issue_state_by_number(
        &self,
        repo: &str,
        issue_number: i64,
        issue_state: &str,
        issue_url: Option<&str>,
    ) -> Result<Option<FeedbackRecord>> {
        let existing = self.get_feedback_by_github_issue(repo, issue_number)?;
        let Some(rec) = existing else {
            return Ok(None);
        };
        let now = now_str();
        let next_url = issue_url
            .filter(|s| !s.is_empty())
            .unwrap_or(&rec.github_issue_url);
        self.conn.execute(
            "UPDATE feedbacks
             SET github_issue_state = ?,
                 github_issue_url = ?,
                 last_sync_time = ?,
                 updated_time = ?
             WHERE id = ?",
            &[
                issue_state.into(),
                next_url.into(),
                now.clone().into(),
                now.into(),
                rec.id.clone().into(),
            ],
        )?;
        self.get_feedback_by_id(&rec.id)
    }

    pub fn list_retryable_feedbacks(&self, max_retries: i64, limit: i64) -> Result<Vec<FeedbackRecord>> {
        let sql = format!(
            "SELECT {} FROM feedbacks
             WHERE sync_status IN ('pending', 'failed')
               AND github_issue_number = 0
               AND retry_count < ?
             ORDER BY created_time ASC
             LIMIT ?",
            FEEDBACK_SELECT_COLS
        );
        let rows = self.conn.query(&sql, &[max_retries.into(), limit.clamp(1, 50).into()])?;
        let mut list: Vec<FeedbackRecord> = rows.iter().map(row_to_feedback).collect();
        self.hydrate_feedback_attachments(&mut list)?;
        Ok(list)
    }

    pub fn list_synced_feedbacks_for_state_check(&self, limit: i64) -> Result<Vec<FeedbackRecord>> {
        let sql = format!(
            "SELECT {} FROM feedbacks
             WHERE sync_status = 'synced'
               AND github_issue_number > 0
               AND github_repo <> ''
             ORDER BY updated_time DESC
             LIMIT ?",
            FEEDBACK_SELECT_COLS
        );
        let rows = self.conn.query(&sql, &[limit.clamp(1, 200).into()])?;
        Ok(rows.iter().map(row_to_feedback).collect())
    }
}
