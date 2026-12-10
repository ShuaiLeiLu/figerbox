use crate::{Host, Request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io, path::PathBuf};

#[derive(Deserialize)]
struct Row {
    id: String,
    status: u32,
}

pub(super) fn inventory(
    host: &Host,
    request: &Request,
    resolve: impl Fn(&Value) -> io::Result<PathBuf>,
) -> io::Result<(PathBuf, HashSet<String>)> {
    const LIMIT: usize = 100;
    let mut seen = HashSet::new();
    let mut closed = HashSet::new();
    let mut expected = None;
    for page in 0usize.. {
        let response = host.service_request(
            &request.session,
            "/browser/list",
            Some(json!({
                "forCacheCleanup": true, "pageSize": LIMIT, "page": page,
            })),
        )?;
        let configured = response
            .get("cacheDir")
            .ok_or_else(|| io::Error::other("请升级服务端以确认本机缓存目录"))?;
        let root = resolve(configured)?;
        let total: usize = serde_json::from_value(response["totalNum"].clone())?;
        let rows: Vec<Row> = serde_json::from_value(response["list"].clone())?;
        if expected.get_or_insert((total, root.clone())) != &(total, root.clone())
            || rows.len() != total.saturating_sub(seen.len()).min(LIMIT)
        {
            return Err(io::Error::other("窗口清单或目录已变更，请重试"));
        }
        for row in rows {
            if row.id.is_empty()
                || !row
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                || !seen.insert(row.id.clone())
            {
                return Err(io::Error::other("窗口清单无效，请重试"));
            }
            if row.status == 0 {
                closed.insert(row.id);
            }
        }
        if seen.len() == total {
            return Ok((root, closed));
        }
    }
    unreachable!()
}
