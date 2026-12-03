use super::{now_str, Database};
use crate::db::postgres_db::SqlVal;
use crate::models::{UserAccount, WindowTodo};
use anyhow::{anyhow, Result};
use uuid::Uuid;

impl Database {
    pub(super) fn init_todos_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS window_todos (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                browser_id TEXT NOT NULL,
                title TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                priority TEXT NOT NULL DEFAULT 'P1',
                status TEXT NOT NULL DEFAULT 'pending',
                created_by TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_todos_browser ON window_todos(browser_id, status);
            "#,
        )?;
        Ok(())
    }

    pub fn list_todos(
        &self,
        team_id: &str,
        browser_id: &str,
        status: &str,
    ) -> Result<Vec<WindowTodo>> {
        let mut where_parts = vec!["t.team_id = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![team_id.into()];
        if !browser_id.trim().is_empty() {
            where_parts.push("t.browser_id = ?".to_string());
            params.push(browser_id.trim().into());
        }
        if status == "pending" || status == "done" {
            where_parts.push("t.status = ?".to_string());
            params.push(status.into());
        }
        let sql = format!(
            "SELECT t.id, t.team_id, t.browser_id, COALESCE(p.name, '') AS browser_name,
                    COALESCE(p.seq, 0) AS browser_seq, t.title, t.description, t.priority,
                    t.status, t.created_by, t.created_time
             FROM window_todos t
             LEFT JOIN profiles p ON t.browser_id = p.id
             WHERE {}
             ORDER BY CASE t.status WHEN 'pending' THEN 0 ELSE 1 END,
                      CASE t.priority WHEN 'P0' THEN 0 WHEN 'P1' THEN 1 ELSE 2 END,
                      t.created_time DESC",
            where_parts.join(" AND ")
        );
        let rows = self.conn.query(&sql, &params)?;
        Ok(rows
            .into_iter()
            .map(|r| WindowTodo {
                id: r.get_str(0),
                team_id: r.get_str(1),
                browser_id: r.get_str(2),
                browser_name: r.get_str(3),
                browser_seq: r.get_i64(4),
                title: r.get_str(5),
                description: r.get_str(6),
                priority: r.get_str(7),
                status: r.get_str(8),
                created_by: r.get_str(9),
                created_time: r.get_str(10),
            })
            .collect())
    }

    pub fn add_todo(
        &self,
        user: &UserAccount,
        browser_id: &str,
        title: &str,
        description: &str,
        priority: &str,
    ) -> Result<WindowTodo> {
        let t = title.trim();
        if t.is_empty() {
            return Err(anyhow!("请填写待办标题"));
        }
        if !self.can_access_profile(user, browser_id)? {
            return Err(anyhow!("无权为该窗口添加待办"));
        }
        // 1:1 BitBrowser rule: max 3 incomplete todos per window
        let pending_cnt = self
            .conn
            .query_one(
                "SELECT COUNT(*) FROM window_todos WHERE browser_id = ? AND status = 'pending'",
                &[browser_id.into()],
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);
        if pending_cnt >= 3 {
            return Err(anyhow!("每个窗口最多 3 条未完成待办"));
        }
        let prio = match priority {
            "P0" | "P1" | "P2" => priority,
            _ => "P1",
        };
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO window_todos (id, team_id, browser_id, title, description, priority, status, created_by, created_time)
             VALUES (?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
            &[
                id.clone().into(),
                user.team_id.clone().into(),
                browser_id.into(),
                t.into(),
                description.trim().into(),
                prio.into(),
                user.username.clone().into(),
                now.clone().into(),
            ],
        )?;
        let list = self.list_todos(&user.team_id, browser_id, "all")?;
        list.into_iter()
            .find(|x| x.id == id)
            .ok_or_else(|| anyhow!("创建待办失败"))
    }

    pub fn update_todo(
        &self,
        team_id: &str,
        id: &str,
        title: Option<&str>,
        description: Option<&str>,
        priority: Option<&str>,
        status: Option<&str>,
    ) -> Result<()> {
        let Some(row) = self.conn.query_one(
            "SELECT title, description, priority, status FROM window_todos WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?
        else {
            return Err(anyhow!("待办不存在"));
        };
        let new_title = title.map(|s| s.trim().to_string()).unwrap_or_else(|| row.get_str(0));
        let new_desc = description.map(|s| s.trim().to_string()).unwrap_or_else(|| row.get_str(1));
        let new_prio = priority.map(|s| s.to_string()).unwrap_or_else(|| row.get_str(2));
        let new_status = status.map(|s| s.to_string()).unwrap_or_else(|| row.get_str(3));
        self.conn.execute(
            "UPDATE window_todos SET title = ?, description = ?, priority = ?, status = ? WHERE id = ? AND team_id = ?",
            &[
                new_title.into(),
                new_desc.into(),
                new_prio.into(),
                new_status.into(),
                id.into(),
                team_id.into(),
            ],
        )?;
        Ok(())
    }

    pub fn delete_todo(&self, team_id: &str, id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM window_todos WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?;
        Ok(())
    }
}
