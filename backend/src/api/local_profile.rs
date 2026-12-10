use super::{api_error, ApiError, AppState, AuthUser};
use crate::{
    db::{LocalProfilePatch, LocalProfileRecord, LocalProfileWriteError},
    models::ApiResponse,
};
use axum::{
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use url::Url;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SaveLocalProfileReq {
    #[serde(default, deserialize_with = "present_id")]
    id: Option<String>,
    name: Option<String>,
    remark: Option<String>,
    tags: Option<String>,
    platform: Option<String>,
    group_id: Option<String>,
    start_urls: Option<Vec<String>>,
}

fn present_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(super) fn optional_text(
    value: Option<String>,
    label: &str,
    max_bytes: usize,
    multiline: bool,
) -> Result<Option<String>, ApiError> {
    value
        .map(|value| {
            let text = value.trim();
            if text.len() > max_bytes
                || text
                    .chars()
                    .any(|ch| ch.is_control() && !(multiline && matches!(ch, '\n' | '\r' | '\t')))
            {
                return Err(api_error(
                    StatusCode::BAD_REQUEST,
                    format!("{label}格式无效或内容过长"),
                ));
            }
            Ok(text.to_owned())
        })
        .transpose()
}

fn ordinary_web_url(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw.len() > 4096
        || raw.contains(['"', '\\'])
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    if raw == "about:blank" {
        return Url::parse(raw).ok();
    }
    let absolute = raw
        .split_once("://")
        .filter(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let authority = absolute
        .map_or(raw, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let parsed = if absolute.is_some() {
        Url::parse(raw)
    } else {
        if !authority.starts_with('[')
            && authority.split_once(':').is_some_and(|(host, _)| {
                !host.contains('.') && !host.eq_ignore_ascii_case("localhost")
            })
        {
            return None;
        }
        Url::parse(&format!("https://{raw}"))
    }
    .ok()?;
    (matches!(parsed.scheme(), "http" | "https")
        && parsed.host().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then_some(parsed)
}

pub(super) fn persisted_url(raw: &str) -> Option<String> {
    let url = ordinary_web_url(raw)?.to_string().replace(',', "%2C");
    (url.len() <= 4096).then_some(url)
}

fn metadata_url(raw: &str) -> Option<String> {
    let mut url = ordinary_web_url(raw)?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

pub(super) fn platform_is_address(value: &str) -> bool {
    value.contains("://")
        || value.split_once(':').is_some_and(|(scheme, _)| {
            ["about", "chrome", "data", "file", "javascript", "blob"]
                .iter()
                .any(|blocked| scheme.eq_ignore_ascii_case(blocked))
        })
        || !crate::fingerprint::native_startup_urls(value, "").is_empty()
}

pub(super) fn browser_urls(urls: Vec<String>) -> Result<String, ApiError> {
    let bad_url = || {
        api_error(
            StatusCode::BAD_REQUEST,
            "启动网址须为有效的普通网页地址或 about:blank",
        )
    };
    if urls.len() > 32 {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "最多可保存 32 个启动网址",
        ));
    }
    let canonical = urls
        .into_iter()
        .map(|url| persisted_url(&url).ok_or_else(bad_url))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    if canonical.len() > 16 * 1024 {
        return Err(api_error(StatusCode::BAD_REQUEST, "启动网址超过总长度限制"));
    }
    Ok(canonical)
}

fn public_metadata(record: LocalProfileRecord) -> Value {
    let data_url = record
        .url
        .trim_start()
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"));
    let urls = if data_url {
        Vec::new()
    } else {
        record
            .url
            .split([',', '\r', '\n'])
            .filter_map(metadata_url)
            .collect()
    };
    let platform = if platform_is_address(&record.platform) {
        metadata_url(&record.platform).unwrap_or_default()
    } else {
        record.platform
    };
    json!({
        "id": record.id,
        "seq": record.seq,
        "name": record.name,
        "remark": record.remark,
        "tags": record.tags,
        "platform": platform,
        "groupId": record.group_id,
        "groupName": record.group_name,
        "createdTime": record.created_time,
        "lastOpenTime": record.last_open_time,
        "startUrls": urls,
    })
}

pub(super) async fn save(
    State(st): State<AppState>,
    auth: AuthUser,
    Json(req): Json<SaveLocalProfileReq>,
) -> Result<impl IntoResponse, ApiError> {
    let creating = req.id.is_none();
    let required = if creating {
        "browser:create:single"
    } else {
        "browser:update:single"
    };
    if !auth.has_perm(required) {
        return Err(api_error(StatusCode::FORBIDDEN, "无保存窗口资料权限"));
    }
    if req
        .id
        .as_deref()
        .is_some_and(|id| !super::valid_native_profile_id(id))
        || req
            .group_id
            .as_deref()
            .is_some_and(|id| !id.is_empty() && !super::valid_native_profile_id(id))
    {
        return Err(api_error(StatusCode::BAD_REQUEST, "窗口或分组标识无效"));
    }
    let name = optional_text(req.name, "名称", 256, false)?;
    if !creating && name.as_deref() == Some("") {
        return Err(api_error(StatusCode::BAD_REQUEST, "请输入窗口名称"));
    }
    let mut platform = optional_text(req.platform, "平台", 512, false)?;
    if let Some(value) = platform.as_mut().filter(|value| platform_is_address(value)) {
        *value = persisted_url(value).ok_or_else(|| {
            api_error(
                StatusCode::BAD_REQUEST,
                "平台网址须为有效的普通网页地址或 about:blank",
            )
        })?;
    }
    let patch = LocalProfilePatch {
        name: name.filter(|value| !value.is_empty()),
        remark: optional_text(req.remark, "备注", 4096, true)?,
        tags: optional_text(req.tags, "标签", 4096, false)?,
        platform,
        group_id: req.group_id,
        url: req.start_urls.map(browser_urls).transpose()?,
    };
    if !creating
        && patch.name.is_none()
        && patch.remark.is_none()
        && patch.tags.is_none()
        && patch.platform.is_none()
        && patch.group_id.is_none()
        && patch.url.is_none()
    {
        return Err(api_error(StatusCode::BAD_REQUEST, "请提交要修改的窗口资料"));
    }
    let saved =
        st.db
            .save_local_profile(&auth.user, req.id, patch)
            .map_err(
                |error| match error.downcast_ref::<LocalProfileWriteError>() {
                    Some(expected) => {
                        let status = match expected {
                            LocalProfileWriteError::Inaccessible => StatusCode::FORBIDDEN,
                            LocalProfileWriteError::Quota
                            | LocalProfileWriteError::ExistingTags => StatusCode::CONFLICT,
                        };
                        api_error(status, expected.to_string())
                    }
                    None => api_error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "暂时无法保存窗口资料，请重试",
                    ),
                },
            )?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(ApiResponse::ok(public_metadata(saved))),
    ))
}
