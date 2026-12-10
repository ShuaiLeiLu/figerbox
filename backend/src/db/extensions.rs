use super::{now_str, Database};
use crate::db::postgres_db::{SqlRow, SqlVal};
use crate::models::{ExtensionItem, UserAccount};
use anyhow::{anyhow, Result};
use uuid::Uuid;

impl Database {
    pub(super) fn init_extensions_schema(&self) -> Result<()> {
        self.conn.exec_batch(
            r#"
            CREATE TABLE IF NOT EXISTS extensions (
                id TEXT PRIMARY KEY,
                team_id TEXT NOT NULL,
                name TEXT NOT NULL,
                version TEXT NOT NULL DEFAULT '1.0.0',
                description TEXT NOT NULL DEFAULT '',
                icon_data TEXT NOT NULL DEFAULT '',
                source_type TEXT NOT NULL DEFAULT 'local',
                store_url TEXT NOT NULL DEFAULT '',
                chrome_ext_id TEXT NOT NULL DEFAULT '',
                local_path TEXT NOT NULL DEFAULT '',
                package_b64 TEXT NOT NULL DEFAULT '',
                enabled BIGINT NOT NULL DEFAULT 1,
                scope TEXT NOT NULL DEFAULT 'all',
                pin_mode BIGINT NOT NULL DEFAULT 0,
                target_browser_ids_json TEXT NOT NULL DEFAULT '[]',
                target_group_ids_json TEXT NOT NULL DEFAULT '[]',
                uploader_id TEXT NOT NULL DEFAULT '',
                uploader_name TEXT NOT NULL DEFAULT '',
                created_time TEXT NOT NULL,
                updated_time TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    fn row_to_extension(r: SqlRow) -> ExtensionItem {
        let target_browsers: Vec<String> = serde_json::from_str(&r.get_str(14)).unwrap_or_default();
        let target_groups: Vec<String> = serde_json::from_str(&r.get_str(15)).unwrap_or_default();
        ExtensionItem {
            id: r.get_str(0),
            team_id: r.get_str(1),
            name: r.get_str(2),
            version: r.get_str(3),
            description: r.get_str(4),
            icon_data: r.get_str(5),
            source_type: r.get_str(6),
            store_url: r.get_str(7),
            chrome_ext_id: r.get_str(8),
            local_path: r.get_str(9),
            has_package: r.get_i64(10) > 0,
            enabled: r.get_bool(11),
            scope: r.get_str(12),
            pin_mode: r.get_i64(13),
            target_browser_ids: target_browsers,
            target_group_ids: target_groups,
            uploader_id: r.get_str(16),
            uploader_name: r.get_str(17),
            created_time: r.get_str(18),
            updated_time: r.get_str(19),
        }
    }

    pub fn list_extensions_scoped(
        &self,
        team_id: &str,
        keyword: &str,
        status: Option<i64>,
    ) -> Result<Vec<ExtensionItem>> {
        let mut where_parts = vec!["team_id = ?".to_string()];
        let mut params: Vec<SqlVal> = vec![team_id.into()];
        if !keyword.trim().is_empty() {
            where_parts.push("(name ILIKE ? OR description ILIKE ?)".to_string());
            let kw = format!("%{}%", keyword.trim());
            params.push(kw.clone().into());
            params.push(kw.into());
        }
        if let Some(st) = status {
            if st == 0 || st == 1 {
                where_parts.push("enabled = ?".to_string());
                params.push(st.into());
            }
        }
        let sql = format!(
            "SELECT id, team_id, name, version, description, icon_data, source_type, store_url,
                    chrome_ext_id, local_path, LENGTH(package_b64) AS pkg_len, enabled, scope,
                    pin_mode, target_browser_ids_json, target_group_ids_json,
                    uploader_id, uploader_name, created_time, updated_time
             FROM extensions
             WHERE {}
             ORDER BY created_time DESC",
            where_parts.join(" AND ")
        );
        let rows = self.conn.query(&sql, &params)?;
        Ok(rows.into_iter().map(Self::row_to_extension).collect())
    }

    pub fn get_extension(&self, team_id: &str, id: &str) -> Result<Option<ExtensionItem>> {
        let row = self.conn.query_one(
            "SELECT id, team_id, name, version, description, icon_data, source_type, store_url,
                    chrome_ext_id, local_path, LENGTH(package_b64) AS pkg_len, enabled, scope,
                    pin_mode, target_browser_ids_json, target_group_ids_json,
                    uploader_id, uploader_name, created_time, updated_time
             FROM extensions WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?;
        Ok(row.map(Self::row_to_extension))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_extension(
        &self,
        user: &UserAccount,
        name: &str,
        version: &str,
        description: &str,
        icon_data: &str,
        source_type: &str,
        store_url: &str,
        chrome_ext_id: &str,
        local_path: &str,
        package_b64: &str,
    ) -> Result<ExtensionItem> {
        let id = Uuid::new_v4().simple().to_string();
        let now = now_str();
        self.conn.execute(
            "INSERT INTO extensions (
                id, team_id, name, version, description, icon_data, source_type, store_url,
                chrome_ext_id, local_path, package_b64, enabled, scope, pin_mode,
                target_browser_ids_json, target_group_ids_json,
                uploader_id, uploader_name, created_time, updated_time
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, 'all', 0, '[]', '[]', ?, ?, ?, ?)",
            &[
                id.clone().into(),
                user.team_id.clone().into(),
                name.trim().into(),
                version.trim().into(),
                description.trim().into(),
                icon_data.into(),
                source_type.into(),
                store_url.trim().into(),
                chrome_ext_id.trim().into(),
                local_path.trim().into(),
                package_b64.into(),
                user.id.clone().into(),
                user.username.clone().into(),
                now.clone().into(),
                now.into(),
            ],
        )?;
        self.get_extension(&user.team_id, &id)?
            .ok_or_else(|| anyhow!("扩展保存失败"))
    }

    pub fn toggle_extension(&self, team_id: &str, id: &str, enabled: bool) -> Result<ExtensionItem> {
        let now = now_str();
        let n = self.conn.execute(
            "UPDATE extensions SET enabled = ?, updated_time = ? WHERE id = ? AND team_id = ?",
            &[(if enabled { 1i64 } else { 0i64 }).into(), now.into(), id.into(), team_id.into()],
        )?;
        if n == 0 {
            return Err(anyhow!("扩展不存在"));
        }
        self.get_extension(team_id, id)?
            .ok_or_else(|| anyhow!("扩展不存在"))
    }

    pub fn update_extension_settings(
        &self,
        team_id: &str,
        id: &str,
        scope: &str,
        pin_mode: i64,
        target_browser_ids: &[String],
        target_group_ids: &[String],
    ) -> Result<ExtensionItem> {
        let now = now_str();
        let sc = if scope == "selected" { "selected" } else { "all" };
        let pm = pin_mode.clamp(0, 2);
        let bjson = serde_json::to_string(target_browser_ids)?;
        let gjson = serde_json::to_string(target_group_ids)?;
        let n = self.conn.execute(
            "UPDATE extensions SET scope = ?, pin_mode = ?, target_browser_ids_json = ?,
                target_group_ids_json = ?, updated_time = ?
             WHERE id = ? AND team_id = ?",
            &[
                sc.into(),
                pm.into(),
                bjson.into(),
                gjson.into(),
                now.into(),
                id.into(),
                team_id.into(),
            ],
        )?;
        if n == 0 {
            return Err(anyhow!("扩展不存在"));
        }
        self.get_extension(team_id, id)?
            .ok_or_else(|| anyhow!("扩展不存在"))
    }

    pub fn delete_extension(&self, user: &UserAccount, id: &str) -> Result<()> {
        let Some(ext) = self.get_extension(&user.team_id, id)? else {
            return Err(anyhow!("扩展不存在"));
        };
        if user.user_type > 2 && ext.uploader_id != user.id {
            return Err(anyhow!("不是您上传的扩展，无法删除！"));
        }
        self.conn.execute(
            "DELETE FROM extensions WHERE id = ? AND team_id = ?",
            &[id.into(), user.team_id.clone().into()],
        )?;
        Ok(())
    }

    pub fn get_extension_package(&self, team_id: &str, id: &str) -> Result<Option<(String, String)>> {
        let row = self.conn.query_one(
            "SELECT local_path, package_b64 FROM extensions WHERE id = ? AND team_id = ?",
            &[id.into(), team_id.into()],
        )?;
        Ok(row.map(|r| (r.get_str(0), r.get_str(1))))
    }

    pub fn get_extensions_for_profile(
        &self,
        user: &UserAccount,
        profile_id: &str,
    ) -> Result<Vec<ExtensionItem>> {
        let mut params = vec![profile_id.into()];
        let scope = Self::profile_access_scope(user, &mut params);
        let profile = self.conn.query_one(
            &format!("SELECT p.group_id FROM profiles p WHERE p.id=? AND p.deleted_at='' AND {scope}"),
            &params,
        )?.ok_or_else(|| anyhow!("窗口不存在或无权使用"))?;
        let group_id = profile.get_str(0);
        let all_enabled = self.list_extensions_scoped(&user.team_id, "", Some(1))?;
        let matched = all_enabled
            .into_iter()
            .filter(|ext| {
                if ext.scope != "selected" {
                    return true;
                }
                if ext.target_browser_ids.iter().any(|b| b == profile_id) {
                    return true;
                }
                if !group_id.is_empty() && ext.target_group_ids.contains(&group_id) {
                    return true;
                }
                false
            })
            .collect();
        Ok(matched)
    }
}
