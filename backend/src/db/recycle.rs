use super::{now_str, Database};
use crate::db::postgres_db::SqlVal;
use crate::models::{RecycledProfile, UserAccount};
use anyhow::{anyhow, Result};
use serde_json::Value;

/// Parse BitBrowser's exact seq filter syntax: comma-separated numbers and ranges `1-100`.
fn parse_seq_filter(expr: &str) -> Vec<(i64, i64)> {
    let mut ranges = Vec::new();
    for part in expr.split(|c| c == ',' || c == '，' || c == ' ') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(start), Ok(end)) = (a.trim().parse::<i64>(), b.trim().parse::<i64>()) {
                if start <= end {
                    ranges.push((start, end));
                }
            }
        } else if let Ok(v) = p.parse::<i64>() {
            ranges.push((v, v));
        }
    }
    ranges
}

impl Database {
    /// Soft-delete profiles into recycle bin (preserving row & local cache).
    pub fn soft_delete_profiles(&self, ids: &[String], deleted_by: &str) -> Result<Vec<String>> {
        let now = now_str();
        let mut affected = Vec::new();
        for id in ids {
            let n = self.conn.execute(
                "UPDATE profiles SET deleted_at = ?, deleted_by = ? WHERE id = ? AND deleted_at = ''",
                &[now.clone().into(), deleted_by.into(), id.clone().into()],
            )?;
            if n > 0 {
                affected.push(id.clone());
            }
        }
        Ok(affected)
    }

    fn build_recycle_scope_clauses(
        &self,
        user: &UserAccount,
        only_self: bool,
        where_parts: &mut Vec<String>,
        params: &mut Vec<SqlVal>,
    ) {
        where_parts.push("p.team_id = ?".to_string());
        params.push(user.team_id.clone().into());
        where_parts.push("p.deleted_at != ''".to_string());

        if only_self {
            where_parts.push("p.owner_id = ?".to_string());
            params.push(user.id.clone().into());
        } else if let Some(vis_owners) = self.get_visible_owner_ids(user) {
            let ph = vec!["?"; vis_owners.len()].join(",");
            let mut clauses = vec![format!("p.owner_id IN ({})", ph)];
            for oid in vis_owners {
                params.push(oid.into());
            }
            if !user.authorized_group_ids.is_empty() {
                let gph = vec!["?"; user.authorized_group_ids.len()].join(",");
                clauses.push(format!("p.group_id IN ({})", gph));
                for gid in &user.authorized_group_ids {
                    params.push(gid.clone().into());
                }
            }
            where_parts.push(format!("({})", clauses.join(" OR ")));
        }
    }

    pub fn list_recycled_profiles_scoped(
        &self,
        user: &UserAccount,
        page: i64,
        page_size: i64,
        group_id: &str,
        name: &str,
        seq_expr: &str,
        remark: &str,
        date_start: &str,
        date_end: &str,
        only_self: bool,
    ) -> Result<(Vec<RecycledProfile>, i64)> {
        let mut where_parts = Vec::new();
        let mut params: Vec<SqlVal> = Vec::new();
        self.build_recycle_scope_clauses(user, only_self, &mut where_parts, &mut params);

        if !group_id.trim().is_empty() && group_id != "all" {
            if group_id == "none" {
                where_parts.push("p.group_id = ''".to_string());
            } else {
                where_parts.push("p.group_id = ?".to_string());
                params.push(group_id.trim().into());
            }
        }
        if !name.trim().is_empty() {
            where_parts.push("p.name ILIKE ?".to_string());
            params.push(format!("%{}%", name.trim()).into());
        }
        if !remark.trim().is_empty() {
            where_parts.push("p.remark ILIKE ?".to_string());
            params.push(format!("%{}%", remark.trim()).into());
        }
        if !seq_expr.trim().is_empty() {
            let ranges = parse_seq_filter(seq_expr);
            if !ranges.is_empty() {
                let mut parts = Vec::new();
                for (a, b) in ranges {
                    if a == b {
                        parts.push("p.seq = ?".to_string());
                        params.push(a.into());
                    } else {
                        parts.push("(p.seq >= ? AND p.seq <= ?)".to_string());
                        params.push(a.into());
                        params.push(b.into());
                    }
                }
                where_parts.push(format!("({})", parts.join(" OR ")));
            } else {
                return Ok((vec![], 0));
            }
        }
        if !date_start.trim().is_empty() {
            where_parts.push("p.deleted_at >= ?".to_string());
            let ds = if date_start.trim().len() == 10 {
                format!("{} 00:00:00", date_start.trim())
            } else {
                date_start.trim().to_string()
            };
            params.push(ds.into());
        }
        if !date_end.trim().is_empty() {
            where_parts.push("p.deleted_at <= ?".to_string());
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
                &format!("SELECT COUNT(*) FROM profiles p WHERE {}", where_sql),
                &params,
            )?
            .map(|r| r.get_i64(0))
            .unwrap_or(0);

        let offset = page.max(0) * page_size.max(1);
        let mut qparams = params;
        qparams.push(page_size.max(1).into());
        qparams.push(offset.into());

        let sql = format!(
            "SELECT p.id, p.seq, p.group_id, COALESCE(g.group_name, '') AS group_name,
                    p.name, p.remark, COALESCE(p.owner_id, '') AS owner_id,
                    COALESCE(ou.username, '') AS owner_name,
                    COALESCE(p.deleted_by, '') AS deleted_by,
                    COALESCE(du.username, '') AS deleted_by_name,
                    p.deleted_at, p.created_time
             FROM profiles p
             LEFT JOIN groups g ON p.group_id = g.id
             LEFT JOIN users ou ON p.owner_id = ou.id
             LEFT JOIN users du ON p.deleted_by = du.id
             WHERE {}
             ORDER BY p.deleted_at DESC, p.seq DESC
             LIMIT ? OFFSET ?",
            where_sql
        );
        let rows = self.conn.query(&sql, &qparams)?;
        let list = rows
            .into_iter()
            .map(|r| RecycledProfile {
                id: r.get_str(0),
                seq: r.get_i64(1),
                group_id: r.get_str(2),
                group_name: r.get_str(3),
                name: r.get_str(4),
                remark: r.get_str(5),
                owner_id: r.get_str(6),
                owner_name: r.get_str(7),
                deleted_by: r.get_str(8),
                deleted_by_name: r.get_str(9),
                deleted_time: r.get_str(10),
                created_time: r.get_str(11),
            })
            .collect();
        Ok((list, total))
    }

    pub fn recover_recycled_profiles(
        &self,
        user: &UserAccount,
        ids: &[String],
        target_group_id: &str,
    ) -> Result<Vec<String>> {
        if target_group_id.trim().is_empty() {
            return Err(anyhow!("请选择要恢复到的目标分组"));
        }
        // Validate group exists in team
        let grp = self.conn.query_one(
            "SELECT id FROM groups WHERE id = ? AND team_id = ?",
            &[target_group_id.trim().into(), user.team_id.clone().into()],
        )?;
        if grp.is_none() {
            return Err(anyhow!("目标分组不存在，请先前往分组管理创建"));
        }
        let mut recovered = Vec::new();
        for id in ids {
            if !self.can_access_profile(user, id)? {
                continue;
            }
            let n = self.conn.execute(
                "UPDATE profiles SET deleted_at = '', deleted_by = '', group_id = ? WHERE id = ? AND deleted_at != ''",
                &[target_group_id.trim().into(), id.clone().into()],
            )?;
            if n > 0 {
                recovered.push(id.clone());
            }
        }
        Ok(recovered)
    }

    pub fn recover_all_recycled_profiles(
        &self,
        user: &UserAccount,
        target_group_id: &str,
    ) -> Result<Vec<String>> {
        let (list, _) = self.list_recycled_profiles_scoped(
            user, 0, 100_000, "", "", "", "", "", "", false,
        )?;
        let ids: Vec<String> = list.into_iter().map(|p| p.id).collect();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        self.recover_recycled_profiles(user, &ids, target_group_id)
    }

    pub fn delete_recycled_forever(
        &self,
        user: &UserAccount,
        ids: &[String],
    ) -> Result<Vec<String>> {
        let mut deleted = Vec::new();
        for id in ids {
            if !self.can_access_profile(user, id)? {
                continue;
            }
            let row = self.conn.query_one(
                "SELECT id FROM profiles WHERE id = ? AND deleted_at != ''",
                &[id.clone().into()],
            )?;
            if row.is_none() {
                continue;
            }
            let _ = self
                .conn
                .execute("DELETE FROM profile_shares WHERE profile_id = ?", &[id.clone().into()]);
            let _ = self
                .conn
                .execute("DELETE FROM window_bounds WHERE profile_id = ?", &[id.clone().into()]);
            self.conn
                .execute("DELETE FROM profiles WHERE id = ? AND deleted_at != ''", &[id.clone().into()])?;
            deleted.push(id.clone());
        }
        Ok(deleted)
    }

    pub fn delete_all_recycled_forever(&self, user: &UserAccount) -> Result<Vec<String>> {
        let (list, _) = self.list_recycled_profiles_scoped(
            user, 0, 100_000, "", "", "", "", "", "", false,
        )?;
        let ids: Vec<String> = list.into_iter().map(|p| p.id).collect();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        self.delete_recycled_forever(user, &ids)
    }

    /// Clear persisted cookie text in `extra_json` for the given profile IDs (matches BitBrowser's clearBrowserCookies).
    pub fn clear_profiles_saved_cookies(&self, ids: &[String]) -> Result<Vec<String>> {
        let mut cleared = Vec::new();
        for id in ids {
            let Some(row) = self.conn.query_one(
                "SELECT COALESCE(extra_json, '{}') FROM profiles WHERE id = ? AND deleted_at = ''",
                &[id.clone().into()],
            )?
            else {
                continue;
            };
            let raw = row.get_str(0);
            let mut extra: Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(obj) = extra.as_object_mut() {
                obj.insert("cookie".into(), Value::String(String::new()));
            }
            let new_json = serde_json::to_string(&extra)?;
            self.conn.execute(
                "UPDATE profiles SET extra_json = ? WHERE id = ?",
                &[new_json.into(), id.clone().into()],
            )?;
            cleared.push(id.clone());
        }
        Ok(cleared)
    }
}
