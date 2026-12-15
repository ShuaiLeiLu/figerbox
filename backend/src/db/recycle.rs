use super::{now_str, Database};
use crate::db::postgres_db::SqlVal;
use crate::models::{RecycledProfile, UserAccount};
use anyhow::{anyhow, Result};
use std::collections::HashSet;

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
    pub fn soft_delete_profiles(&self, user: &UserAccount, ids: &[String]) -> Result<Vec<String>> {
        let mut params = vec![now_str().into(), user.id.clone().into(), serde_json::to_string(ids)?.into()];
        let scope = Self::profile_edit_scope(user, &mut params);
        let sql = format!("UPDATE profiles p SET deleted_at=?, deleted_by=? WHERE p.deleted_at=''
            AND p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb)) AND {scope} RETURNING p.id");
        let mut changed: HashSet<_> = self.conn.query(&sql, &params)?.into_iter().map(|r| r.get_str(0)).collect();
        Ok(ids.iter().filter(|id| changed.remove(*id)).cloned().collect())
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
        let mut params = Vec::new();
        let mut where_parts = vec![Self::recycled_filter(user, false, None, &mut params)?];
        if only_self {
            where_parts.push("p.owner_id = ?".into());
            params.push(user.id.clone().into());
        }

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
             LEFT JOIN groups g ON p.group_id = g.id AND p.team_id = g.team_id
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

    fn recycled_filter(user: &UserAccount, include_shares: bool, ids: Option<&[String]>, params: &mut Vec<SqlVal>) -> Result<String> {
        let mut scope = Self::profile_visibility(user, params, include_shares);
        if user.user_type > 2 && !include_shares {
            scope = format!("(({scope}) OR (p.team_id = ? AND p.deleted_by = ?))");
            params.push(user.team_id.clone().into());
            params.push(user.id.clone().into());
        }
        let mut filter = format!("p.deleted_at != '' AND {scope}");
        if let Some(ids) = ids {
            filter.push_str(" AND p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb))");
            params.push(serde_json::to_string(ids)?.into());
        }
        Ok(filter)
    }

    fn recycled_edit_filter(user: &UserAccount, ids: Option<&[String]>, params: &mut Vec<SqlVal>) -> Result<String> {
        let scope = Self::profile_edit_scope(user, params);
        let mut filter = format!("p.deleted_at != '' AND {scope}");
        if let Some(ids) = ids {
            filter.push_str(" AND p.id IN (SELECT jsonb_array_elements_text(?::text::jsonb))");
            params.push(serde_json::to_string(ids)?.into());
        }
        Ok(filter)
    }

    pub fn recover_recycled_profiles(
        &self, user: &UserAccount, ids: Option<&[String]>, group: &str,
    ) -> Result<Vec<String>> {
        use super::postgres_db::numbered_parameters;
        use postgres::types::ToSql;

        let mut filters = Vec::new();
        let filter = Self::recycled_edit_filter(user, ids, &mut filters)?;
        let raw_group = group.trim();
        let keep_original = raw_group == "__original__";
        let target_group = if raw_group == "none" {
            String::new()
        } else {
            raw_group.to_owned()
        };
        let user = user.clone();
        let all = ids.is_none();
        let recovered = self.conn.run(move |client| {
            let mut tx = client.transaction()?;
            if keep_original {
                let sql = numbered_parameters(&format!(
                    "UPDATE profiles p SET deleted_at='', deleted_by='',
                     group_id = CASE
                         WHEN p.group_id != '' AND EXISTS (
                             SELECT 1 FROM groups g WHERE g.id = p.group_id AND g.team_id = p.team_id
                         ) THEN p.group_id
                         ELSE ''
                     END
                     WHERE {filter} RETURNING p.id"
                ));
                let bound: Vec<&(dyn ToSql + Sync)> = filters.iter().map(|value| value as _).collect();
                let rows = tx.query(&sql, &bound)?;
                let recovered = rows.into_iter().map(|row| row.get::<_, String>(0)).collect();
                tx.commit()?;
                return Ok(recovered);
            }
            if !target_group.is_empty() && Self::lock_profile_group(&mut tx, &user, &target_group)?.is_none() {
                if all {
                    let exists = numbered_parameters(&format!("SELECT 1 FROM profiles p WHERE {filter} LIMIT 1"));
                    let bound: Vec<&(dyn ToSql + Sync)> = filters.iter().map(|value| value as _).collect();
                    if tx.query_opt(&exists, &bound)?.is_none() {
                        return Ok(Vec::new());
                    }
                }
                return Err(anyhow!("目标分组不存在或无权使用"));
            }
            let sql = numbered_parameters(&format!(
                "UPDATE profiles p SET deleted_at='', deleted_by='', group_id=? WHERE {filter} RETURNING p.id"
            ));
            let mut params = vec![target_group.into()];
            params.extend(filters);
            let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
            let rows = tx.query(&sql, &bound)?;
            let recovered = rows.into_iter().map(|row| row.get::<_, String>(0)).collect();
            tx.commit()?;
            Ok(recovered)
        })?;
        Ok(if let Some(ids) = ids {
            let mut remaining: HashSet<_> = recovered.into_iter().collect();
            ids.iter().filter(|id| remaining.remove(*id)).cloned().collect()
        } else {
            recovered
        })
    }

    pub fn recycled_versions(&self, user: &UserAccount, ids: Option<&[String]>) -> Result<std::collections::BTreeMap<String,String>> {
        let mut params = Vec::new();
        let filter = Self::recycled_edit_filter(user, ids, &mut params)?;
        let sql = format!("SELECT p.id, p.xmin::text FROM profiles p WHERE {filter}");
        Ok(self.conn.query(&sql, &params)?.into_iter().map(|r| (r.get_str(0),r.get_str(1))).collect())
    }

    pub fn delete_recycled_forever(
        &self, user: &UserAccount, ids: Option<&[String]>, _include_shares: bool,
    ) -> Result<Vec<String>> {
        let mut params = Vec::new();
        let filter = Self::recycled_edit_filter(user, ids, &mut params)?;
        self.delete_matching_profiles(&filter, &params)
    }

    pub fn delete_recycled_versions(
        &self, user: &UserAccount, versions: &std::collections::BTreeMap<String,String>, _include_shares: bool,
    ) -> Result<Vec<String>> {
        let mut params = Vec::new();
        let mut filter = Self::recycled_edit_filter(user, None, &mut params)?;
        filter.push_str(" AND (p.id, p.xmin::text) IN (SELECT key, value FROM jsonb_each_text(?::text::jsonb))");
        params.push(serde_json::to_string(versions)?.into());
        self.delete_matching_profiles(&filter, &params)
    }

    /// Clear persisted cookie text in `extra_json` for the given profile IDs (matches BitBrowser's clearBrowserCookies).
    pub fn cleanup_cookie_rows(&self, ids: &[String], plan_only: bool) -> Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // Update only the requested field, using the version of the row locked
        // by this statement. A malformed historical record aborts the batch.
        let statement = if plan_only {
            "SELECT id FROM profiles WHERE deleted_at = '' AND id IN (SELECT jsonb_array_elements_text(?::text::jsonb))"
        } else {
            r#"UPDATE profiles
               SET extra_json = jsonb_set(COALESCE(NULLIF(extra_json, ''), '{}')::jsonb,
                                          '{cookie}', '""'::jsonb)::text
               WHERE deleted_at = '' AND id IN (SELECT jsonb_array_elements_text(?::text::jsonb))
               RETURNING id"#
        };
        let rows = self.conn.query(statement, &[serde_json::to_string(ids)?.into()])?;
        let mut updated: HashSet<String> = rows.into_iter().map(|r| r.get_str(0)).collect();
        Ok(ids.iter().filter(|id| updated.remove(id.as_str())).cloned().collect())
    }
}
