use super::{now_str, Database};
use crate::db::sqlite_ffi::SqlVal;
use crate::models::{OperationLogItem, UserAccount};
use anyhow::Result;

impl Database {
    pub(super) fn init_logs_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS operation_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                team_id TEXT NOT NULL,
                user_id TEXT NOT NULL,
                username TEXT NOT NULL,
                log_kind TEXT NOT NULL DEFAULT 'action',
                category TEXT NOT NULL DEFAULT 'app',
                action TEXT NOT NULL DEFAULT '',
                target_id TEXT NOT NULL DEFAULT '',
                content TEXT NOT NULL DEFAULT '',
                ip_addr TEXT NOT NULL DEFAULT '127.0.0.1',
                created_time TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_oplogs_team_kind_time
                ON operation_logs(team_id, log_kind, created_time DESC);
            "#,
        )?;
        Ok(())
    }

    pub fn is_logs_masked(&self, team_id: &str) -> bool {
        self.get_setting(&format!("mask_logs:{}", team_id))
            .map(|v| v == "1")
            .unwrap_or(false)
    }

    pub fn set_logs_masked(&self, team_id: &str) -> Result<()> {
        self.set_setting(&format!("mask_logs:{}", team_id), "1")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_log(
        &self,
        team_id: &str,
        user_id: &str,
        username: &str,
        log_kind: &str,
        category: &str,
        action: &str,
        target_id: &str,
        content: &str,
        ip_addr: &str,
    ) {
        if team_id.is_empty() {
            return;
        }
        let now = now_str();
        let _ = self.conn.execute(
            "INSERT INTO operation_logs (
                team_id, user_id, username, log_kind, category, action, target_id, content, ip_addr, created_time
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                team_id.into(),
                user_id.into(),
                username.into(),
                log_kind.into(),
                category.into(),
                action.into(),
                target_id.into(),
                content.into(),
                ip_addr.into(),
                now.into(),
            ],
        );
    }

    pub fn record_user_action(
        &self,
        user: &UserAccount,
        category: &str,
        action: &str,
        target_id: &str,
        content: &str,
    ) {
        self.record_log(
            &user.team_id,
            &user.id,
            &user.username,
            "action",
            category,
            action,
            target_id,
            content,
            "127.0.0.1",
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn list_logs_scoped(
        &self,
        user: &UserAccount,
        log_kind: &str,
        category: &str,
        filter_user_id: &str,
        content: &str,
        date_start: &str,
        date_end: &str,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<OperationLogItem>, i64, bool)> {
        let masked = log_kind == "action" && self.is_logs_masked(&user.team_id);
        if masked {
            return Ok((vec![], 0, true));
        }

        let mut where_parts = vec!["team_id = ?".to_string(), "log_kind = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![user.team_id.clone().into(), log_kind.into()];

        if let Some(vis_owners) = self.get_visible_owner_ids(user) {
            let ph = vec!["?"; vis_owners.len()].join(",");
            where_parts.push(format!("user_id IN ({})", ph));
            for oid in vis_owners {
                params.push(oid.into());
            }
        }

        if !category.trim().is_empty() && category != "all" {
            where_parts.push("category = ?".to_string());
            params.push(category.trim().into());
        }
        if !filter_user_id.trim().is_empty() && filter_user_id != "all" {
            where_parts.push("user_id = ?".to_string());
            params.push(filter_user_id.trim().into());
        }
        if !content.trim().is_empty() {
            where_parts.push("(content LIKE ? OR action LIKE ? OR username LIKE ?)".to_string());
            let kw = format!("%{}%", content.trim());
            params.push(kw.clone().into());
            params.push(kw.clone().into());
            params.push(kw.into());
        }
        if !date_start.trim().is_empty() {
            where_parts.push("created_time >= ?".to_string());
            let ds = if date_start.trim().len() == 10 {
                format!("{} 00:00:00", date_start.trim())
            } else {
                date_start.trim().to_string()
            };
            params.push(ds.into());
        }
        if !date_end.trim().is_empty() {
            where_parts.push("created_time <= ?".to_string());
            let de = if date_end.trim().len() == 10 {
                format!("{} 23:59:59", date_end.trim())
            } else {
                date_end.trim().to_string()
            };
            params.push(de.into());
        }

        let where_sql = where_parts.join(" AND ");
        let total = self
            .conn
            .query_one(
                &format!("SELECT COUNT(*) FROM operation_logs WHERE {}", where_sql),
                &params,
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let offset = page.max(0) * page_size.max(1);
        let mut qparams = params;
        qparams.push(page_size.max(1).into());
        qparams.push(offset.into());

        let sql = format!(
            "SELECT id, team_id, user_id, username, log_kind, category, action, target_id, content, ip_addr, created_time
             FROM operation_logs
             WHERE {}
             ORDER BY id DESC
             LIMIT ? OFFSET ?",
            where_sql
        );
        let rows = self.conn.query(&sql, &qparams)?;
        let list = rows
            .into_iter()
            .map(|r| OperationLogItem {
                id: r.get_i64(0),
                team_id: r.get_str(1),
                user_id: r.get_str(2),
                username: r.get_str(3),
                log_kind: r.get_str(4),
                category: r.get_str(5),
                action: r.get_str(6),
                target_id: r.get_str(7),
                content: r.get_str(8),
                ip_addr: r.get_str(9),
                created_time: r.get_str(10),
            })
            .collect();
        Ok((list, total, false))
    }

    pub fn delete_logs(&self, team_id: &str, ids: &[i64]) -> Result<i64> {
        let mut count = 0i64;
        for id in ids {
            let n = self.conn.execute(
                "DELETE FROM operation_logs WHERE id = ? AND team_id = ?",
                &[(*id).into(), team_id.into()],
            )?;
            count += n;
        }
        Ok(count)
    }
}
