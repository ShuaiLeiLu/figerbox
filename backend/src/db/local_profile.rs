use super::{
    now_str,
    postgres_db::numbered_parameters,
    Database,
};
use crate::models::{BrowserFingerPrint, UserAccount};
use anyhow::Result;
use postgres::{types::ToSql, IsolationLevel, Row, Transaction};
use serde_json::{json, Value};
use std::fmt;
use uuid::Uuid;

const METADATA_COLUMNS: &str =
    "id, seq, name, remark, platform, group_id, url, extra_json, created_time, last_open_time";

pub(crate) struct LocalProfilePatch {
    pub name: Option<String>,
    pub remark: Option<String>,
    pub tags: Option<String>,
    pub platform: Option<String>,
    pub group_id: Option<String>,
    pub url: Option<String>,
}

impl LocalProfilePatch {
    fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.remark.is_none()
            && self.tags.is_none()
            && self.platform.is_none()
            && self.group_id.is_none()
            && self.url.is_none()
    }
}

#[derive(Default)]
pub(crate) struct LocalProfileProxyPatch {
    pub method: Option<i64>,
    pub id: Option<String>,
    pub kind: Option<String>,
    pub host: Option<String>,
    pub port: Option<i64>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub udp: Option<bool>,
}

impl LocalProfileProxyPatch {
    pub(crate) fn is_empty(&self) -> bool {
        self.method.is_none()
            && self.id.is_none()
            && self.kind.is_none()
            && self.host.is_none()
            && self.port.is_none()
            && self.username.is_none()
            && self.password.is_none()
            && self.udp.is_none()
    }
}

struct ProfileProxy {
    method: i64,
    id: String,
    kind: String,
    host: String,
    port: i64,
    username: String,
    password: String,
    udp: i64,
}

impl Default for ProfileProxy {
    fn default() -> Self {
        Self {
            method: 2,
            id: String::new(),
            kind: "noproxy".into(),
            host: String::new(),
            port: 0,
            username: String::new(),
            password: String::new(),
            udp: 0,
        }
    }
}

impl ProfileProxy {
    fn from_profile(row: &Row) -> Result<Self> {
        Ok(Self {
            method: row.try_get("proxy_method")?,
            id: row.try_get("proxy_id")?,
            kind: row.try_get("proxy_type")?,
            host: row.try_get("host")?,
            port: row.try_get("port")?,
            username: row.try_get("proxy_user_name")?,
            password: row.try_get("proxy_password")?,
            udp: row.try_get("enable_socks5_udp")?,
        })
    }

    fn from_pool(
        tx: &mut Transaction<'_>,
        actor: &UserAccount,
        patch: &LocalProfileProxyPatch,
    ) -> Result<Option<Self>> {
        let Some(id) = patch.id.as_ref().filter(|id| !id.is_empty()) else {
            return Ok(None);
        };
        anyhow::ensure!(patch.method != Some(2), "代理池标识与直连设置冲突");
        let proxy = Database::lock_profile_proxy(tx, actor, id)?
            .ok_or_else(|| anyhow::anyhow!("代理不存在或无权使用"))?;
        let config = Self {
            method: 3,
            id: id.clone(),
            kind: proxy.try_get::<_, String>(0)?.to_ascii_lowercase(),
            host: proxy.try_get(1)?,
            port: proxy.try_get(2)?,
            username: proxy.try_get(3)?,
            password: proxy.try_get(4)?,
            udp: proxy.try_get(5)?,
        };
        config.validate_endpoint()?;
        Ok(Some(config))
    }

    fn with_patch(self, patch: LocalProfileProxyPatch) -> Result<Option<Self>> {
        if patch.method == Some(3) {
            anyhow::ensure!(
                self.method == 3 && !self.id.is_empty() && patch.id.is_none(),
                "请选择要绑定的代理"
            );
            anyhow::ensure!(
                patch.kind.is_none()
                    && patch.host.is_none()
                    && patch.port.is_none()
                    && patch.username.is_none()
                    && patch.password.is_none()
                    && patch.udp.is_none(),
                "请在代理池中修改该代理"
            );
            return Ok(None);
        }
        let switching = self.method != 2;
        if switching {
            anyhow::ensure!(
                patch.method == Some(2) || patch.id.is_some() || patch.kind.is_some(),
                "请先指定要替换的代理类型"
            );
        }
        let no_proxy = patch.kind.as_deref() == Some("noproxy");
        if no_proxy {
            return Ok(Some(Self::default()));
        }
        // Pool credentials describe the pool endpoint. A move to a fixed
        // proxy must not reuse them as defaults for a different connection.
        let current = if switching { Self::default() } else { self };
        let endpoint_changed = patch
            .kind
            .as_deref()
            .is_some_and(|kind| !kind.eq_ignore_ascii_case(&current.kind))
            || patch.host.as_deref().is_some_and(|host| host != current.host.as_str())
            || patch.port.is_some_and(|port| port != current.port);
        if endpoint_changed && (!current.username.is_empty() || !current.password.is_empty()) {
            anyhow::ensure!(
                patch.username.is_some() && patch.password.is_some(),
                "变更已认证代理的地址时，请明确填写或清空代理凭证"
            );
        }
        let kind = patch.kind.unwrap_or(current.kind);
        let next = Self {
            method: 2,
            id: patch.id.unwrap_or(current.id),
            kind,
            host: patch.host.unwrap_or(current.host),
            port: patch.port.unwrap_or(current.port),
            username: patch.username.unwrap_or(current.username),
            password: patch.password.unwrap_or(current.password),
            udp: patch.udp.map(i64::from).unwrap_or(current.udp),
        };
        if next.kind.is_empty() || next.kind.eq_ignore_ascii_case("noproxy") {
            anyhow::ensure!(
                next.host.is_empty()
                    && next.port == 0
                    && next.username.is_empty()
                    && next.password.is_empty()
                    && next.udp == 0,
                "指定代理地址时需提供代理类型"
            );
            return Ok(Some(next));
        }
        next.validate_endpoint()?;
        Ok(Some(next))
    }

    fn validate_endpoint(&self) -> Result<()> {
        use crate::native_launch::{Host, ProxyCredentials, Scheme};

        let scheme = match self.kind.to_ascii_lowercase().as_str() {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "socks5" => Scheme::Socks5,
            "ssh" => Scheme::Ssh,
            _ => anyhow::bail!("不支持该代理类型"),
        };
        anyhow::ensure!(
            Host::try_from(self.host.clone()).is_ok() && (1..=65535).contains(&self.port),
            "代理地址或端口无效"
        );
        let credentials = ProxyCredentials {
            username: self.username.clone(),
            // Native SSH uses the local OpenSSH authentication configuration.
            password: if scheme == Scheme::Ssh { String::new() } else { self.password.clone() },
        };
        if !credentials.username.is_empty() || !credentials.password.is_empty() {
            credentials.validate(&scheme).map_err(|message| anyhow::anyhow!(message))?;
        }
        Ok(())
    }
}

pub(crate) struct LocalProfileRecord {
    pub id: String,
    pub seq: i64,
    pub name: String,
    pub remark: String,
    pub tags: String,
    pub platform: String,
    pub group_id: String,
    pub group_name: String,
    pub url: String,
    pub created_time: String,
    pub last_open_time: String,
}

#[derive(Debug)]
pub(crate) enum LocalProfileWriteError {
    Inaccessible,
    Quota,
    ExistingTags,
}

impl fmt::Display for LocalProfileWriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Inaccessible => "窗口或分组不存在或无权操作",
            Self::Quota => "已超出可创建浏览器窗口额度",
            Self::ExistingTags => "已有窗口的标签资料无效，无法安全修改标签",
        })
    }
}

impl std::error::Error for LocalProfileWriteError {}

impl LocalProfileRecord {
    fn from_row(row: Row) -> Result<Self> {
        let extra: String = row.try_get(7)?;
        let tags = serde_json::from_str::<Value>(&extra)
            .ok()
            .and_then(|extra| extra["tags"].as_str().map(str::to_owned))
            .unwrap_or_default();
        Ok(Self {
            id: row.try_get(0)?,
            seq: row.try_get(1)?,
            name: row.try_get(2)?,
            remark: row.try_get(3)?,
            platform: row.try_get(4)?,
            group_id: row.try_get(5)?,
            url: row.try_get(6)?,
            tags,
            group_name: String::new(),
            created_time: row.try_get(8)?,
            last_open_time: row.try_get(9)?,
        })
    }
}

fn scoped_group_name(
    tx: &mut Transaction<'_>,
    user: &UserAccount,
    id: &str,
) -> Result<Option<String>> {
    let mut params = vec![id.into()];
    let scope = Database::group_access_scope(user, &mut params);
    let sql = numbered_parameters(&format!(
        "SELECT g.group_name FROM groups g WHERE g.id = ? AND {scope}"
    ));
    let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
    tx.query_opt(&sql, &bound)?
        .map(|row| Ok(row.try_get(0)?))
        .transpose()
}

fn create_profile(
    tx: &mut Transaction<'_>,
    user: &UserAccount,
    patch: LocalProfilePatch,
    proxy_patch: Option<LocalProfileProxyPatch>,
) -> Result<Row> {
    // Use the same allocation lock as other creation paths. Check the quota
    // and allocate the historical next sequence after acquiring the lock.
    tx.batch_execute("LOCK TABLE profiles IN SHARE ROW EXCLUSIVE MODE")?;
    if user.user_type != 1 && user.max_browsers > 0 {
        let count: i64 = tx
            .query_one(
                "SELECT COUNT(*) FROM profiles WHERE owner_id = $1 AND deleted_at = ''",
                &[&user.id],
            )?
            .try_get(0)?;
        if count >= user.max_browsers {
            return Err(LocalProfileWriteError::Quota.into());
        }
    }
    let seq: i64 = tx
        .query_one("SELECT COALESCE(MAX(seq), 0) + 1 FROM profiles", &[])?
        .try_get(0)?;
    let id = Uuid::new_v4().simple().to_string();
    let name = patch.name.unwrap_or_else(|| format!("窗口 {seq}"));
    let group_id = patch.group_id.unwrap_or_default();
    let remark = patch.remark.unwrap_or_default();
    let platform = patch.platform.unwrap_or_default();
    let url = patch.url.unwrap_or_default();
    let fingerprint = serde_json::to_string(&BrowserFingerPrint::ordinary_window())?;
    let extra = json!({"tags": patch.tags.unwrap_or_default(), "allowMultiOpen": true}).to_string();
    let proxy = match proxy_patch {
        Some(patch) => match ProfileProxy::from_pool(tx, user, &patch)? {
            Some(bound) => bound,
            None => ProfileProxy::default().with_patch(patch)?.unwrap_or_default(),
        },
        None => ProfileProxy::default(),
    };
    Ok(tx.query_one(
        &format!(
            "INSERT INTO profiles (id, seq, name, remark, platform, group_id, url,
                 fingerprint_json, extra_json, created_time, team_id, owner_id,
                 proxy_method, proxy_id, proxy_type, host, port,
                 proxy_user_name, proxy_password, enable_socks5_udp)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
             RETURNING {METADATA_COLUMNS}"
        ),
        &[
            &id,
            &seq,
            &name,
            &remark,
            &platform,
            &group_id,
            &url,
            &fingerprint,
            &extra,
            &now_str(),
            &user.team_id,
            &user.id,
            &proxy.method,
            &proxy.id,
            &proxy.kind,
            &proxy.host,
            &proxy.port,
            &proxy.username,
            &proxy.password,
            &proxy.udp,
        ],
    )?)
}

fn extra_for_tags(raw: String) -> Result<String> {
    if raw.trim().is_empty() {
        return Ok("{}".into());
    }
    match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(_)) => Ok(raw),
        Ok(Value::Null) => Ok("{}".into()),
        _ => Err(LocalProfileWriteError::ExistingTags.into()),
    }
}

fn edit_profile(
    tx: &mut Transaction<'_>,
    user: &UserAccount,
    id: &str,
    patch: LocalProfilePatch,
    proxy_patch: Option<LocalProfileProxyPatch>,
) -> Result<Row> {
    let mut params = vec![id.into()];
    let scope = Database::profile_access_scope(user, &mut params);
    let filter = format!("FROM profiles p WHERE p.id=? AND p.deleted_at='' AND {scope}");
    let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|value| value as _).collect();
    if patch.is_empty() && proxy_patch.is_none() {
        let sql = numbered_parameters(&format!("SELECT {METADATA_COLUMNS} {filter}"));
        return tx.query_opt(&sql, &bound)?.ok_or_else(|| LocalProfileWriteError::Inaccessible.into());
    }
    if proxy_patch.as_ref().and_then(|proxy| proxy.id.as_deref()).is_some_and(|id| !id.is_empty()) {
        // Use the lock strength UPDATE will need before taking a pool row
        // lock, so an intervening locked allocator cannot invert that order.
        tx.batch_execute("LOCK TABLE profiles IN ROW EXCLUSIVE MODE")?;
    }
    let bound_proxy = match proxy_patch.as_ref() {
        Some(proxy) => ProfileProxy::from_pool(tx, user, proxy)?,
        None => None,
    };
    let proxy_columns = if proxy_patch.is_some() && bound_proxy.is_none() {
        ", p.proxy_method,p.proxy_id,p.proxy_type,p.host,p.port,
           p.proxy_user_name,p.proxy_password,p.enable_socks5_udp"
    } else {
        ""
    };
    let sql = numbered_parameters(&format!(
        "SELECT p.extra_json{proxy_columns} {filter} FOR UPDATE OF p"
    ));
    let current = tx
        .query_opt(&sql, &bound)?
        .ok_or(LocalProfileWriteError::Inaccessible)?;
    let extra = if patch.tags.is_some() {
        Some(extra_for_tags(current.try_get(0)?)?)
    } else {
        None
    };
    let proxy = match (bound_proxy, proxy_patch) {
        (Some(proxy), _) => Some(proxy),
        (None, Some(patch)) => ProfileProxy::from_profile(&current)?.with_patch(patch)?,
        (None, None) => None,
    };
    let proxy = proxy.as_ref();
    Ok(tx.query_one(
        &format!(
            "UPDATE profiles SET
                 name = COALESCE($2, name), remark = COALESCE($3, remark),
                 platform = COALESCE($4, platform), group_id = COALESCE($5, group_id),
                 url = COALESCE($6, url),
                 extra_json = CASE WHEN $7::text IS NULL THEN extra_json
                     ELSE jsonb_set($7::text::jsonb, '{{tags}}', to_jsonb($8::text))::text END,
                 proxy_method=COALESCE($9,proxy_method), proxy_id=COALESCE($10,proxy_id),
                 proxy_type=COALESCE($11,proxy_type), host=COALESCE($12,host), port=COALESCE($13,port),
                 proxy_user_name=COALESCE($14,proxy_user_name), proxy_password=COALESCE($15,proxy_password),
                 enable_socks5_udp=COALESCE($16,enable_socks5_udp)
             WHERE id = $1 RETURNING {METADATA_COLUMNS}"
        ),
        &[
            &id,
            &patch.name,
            &patch.remark,
            &patch.platform,
            &patch.group_id,
            &patch.url,
            &extra,
            &patch.tags,
            &proxy.map(|proxy| proxy.method),
            &proxy.map(|proxy| &proxy.id),
            &proxy.map(|proxy| &proxy.kind),
            &proxy.map(|proxy| &proxy.host),
            &proxy.map(|proxy| proxy.port),
            &proxy.map(|proxy| &proxy.username),
            &proxy.map(|proxy| &proxy.password),
            &proxy.map(|proxy| proxy.udp),
        ],
    )?)
}

impl Database {
    pub(crate) fn save_local_profile(
        &self,
        user: &UserAccount,
        id: Option<String>,
        patch: LocalProfilePatch,
    ) -> Result<LocalProfileRecord> {
        self.save_csv_profile(user, id, patch, None)
    }

    pub(crate) fn save_csv_profile(
        &self,
        user: &UserAccount,
        id: Option<String>,
        patch: LocalProfilePatch,
        proxy_patch: Option<LocalProfileProxyPatch>,
    ) -> Result<LocalProfileRecord> {
        let user = user.clone();
        self.conn.run(move |client| {
            let mut tx = client
                .build_transaction()
                .isolation_level(IsolationLevel::ReadCommitted)
                .start()?;
            // Group deletion locks the group before detaching profiles. Follow
            // the same order for assignments, including newly created windows.
            let assigned_group = match patch.group_id.as_deref() {
                Some(id) => Some(
                    Self::lock_profile_group(&mut tx, &user, id)?
                        .ok_or(LocalProfileWriteError::Inaccessible)?,
                ),
                None => None,
            };
            let row = match id.as_deref() {
                Some(id) => edit_profile(&mut tx, &user, id, patch, proxy_patch)?,
                None => create_profile(&mut tx, &user, patch, proxy_patch)?,
            };
            let mut record = LocalProfileRecord::from_row(row)?;
            match assigned_group {
                Some(name) => record.group_name = name,
                None if !record.group_id.is_empty() => {
                    record.group_name =
                        scoped_group_name(&mut tx, &user, &record.group_id)?.unwrap_or_default();
                }
                None => (),
            }
            tx.commit()?;
            Ok(record)
        })
    }
}
