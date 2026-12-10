use serde_json::Value;
use std::{collections::HashSet, io};

pub fn receipt(value: &Value, selected: Option<&[String]>) -> io::Result<Vec<String>> {
    let ids: Vec<String> = serde_json::from_value(value["ids"].clone())?;
    let allowed = selected.map(|list| list.iter().collect::<HashSet<_>>());
    let mut seen = HashSet::new();
    if value
        .get("count")
        .is_some_and(|count| count.as_u64() != Some(ids.len() as u64))
        || ids.iter().any(|id| {
            !valid_id(id)
                || !seen.insert(id)
                || allowed.as_ref().is_some_and(|set| !set.contains(id))
        })
    {
        return Err(io::Error::other("服务端返回的删除清单异常，本机缓存已保留"));
    }
    Ok(ids)
}

pub fn valid_id(id: &str) -> bool {
    let name = id.to_ascii_uppercase();
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        && !matches!(name.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        && !(name.len() == 4
            && (name.starts_with("COM") || name.starts_with("LPT"))
            && name.as_bytes()[3].is_ascii_digit())
}
