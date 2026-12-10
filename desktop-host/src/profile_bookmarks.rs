use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io};
#[derive(Deserialize)]
pub struct Bookmark {
    #[serde(default)]
    title: String,
    url: String,
}

fn new_bookmarks() -> Value {
    let folder = |id, name| json!({"id":id,"type":"folder","name":name,"children":[]});
    json!({"version":1,"roots":{
        "bookmark_bar":folder("1","Bookmarks bar"),
        "other":folder("2","Other bookmarks"),
        "synced":folder("3","Mobile bookmarks")
    }})
}

fn max_id(node: &Value) -> u64 {
    let id = node["id"]
        .as_str()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    node["children"]
        .as_array()
        .into_iter()
        .flatten()
        .map(max_id)
        .fold(id, u64::max)
}

pub fn update(
    old: Option<&[u8]>,
    bookmarks: &[Bookmark],
    replace: bool,
) -> io::Result<Option<Value>> {
    if bookmarks.is_empty() {
        return Ok(None);
    }
    let mut document = match old.filter(|_| !replace) {
        Some(bytes) => serde_json::from_slice(bytes)
            .map_err(|_| io::Error::other("已有书签格式异常，已保留原文件"))?,
        None => new_bookmarks(),
    };
    let roots = document["roots"]
        .as_object()
        .ok_or_else(|| io::Error::other("书签缺少根目录"))?;
    let mut id = roots.values().map(max_id).max().unwrap_or(3);
    let children = document.pointer_mut("/roots/bookmark_bar/children")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| io::Error::other("书签栏格式异常"))?;
    let mut seen: HashSet<String> = children
        .iter()
        .filter_map(|node| node["url"].as_str().map(str::to_owned))
        .collect();
    let mut changed = false;
    for bookmark in bookmarks {
        if bookmark.url.is_empty() || !seen.insert(bookmark.url.clone()) {
            continue;
        }
        id = id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("书签编号超过范围"))?;
        let title = if bookmark.title.is_empty() {
            &bookmark.url
        } else {
            &bookmark.title
        };
        children.push(json!({"type":"url","id":id.to_string(),"name":title,"url":bookmark.url}));
        changed = true;
    }
    if changed || replace {
        if let Some(root) = document.as_object_mut() {
            root.remove("checksum");
        }
        Ok(Some(document))
    } else {
        Ok(None)
    }
}
