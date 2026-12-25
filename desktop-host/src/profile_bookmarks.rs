use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    io,
};

const MANAGED_KEY: &str = "fingerbox_managed";
const MANAGED_ID_KEY: &str = "fingerbox_id";
const MANAGED_FOLDER_KEY: &str = "fingerbox_folder";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub show_on_bookmark_bar: bool,
    #[serde(default)]
    pub remark: String,
}

#[derive(Debug, Default)]
pub struct BookmarkSyncResult {
    pub document: Option<Value>,
    pub show_bookmark_bar: Option<bool>,
}

#[derive(Clone)]
struct PreservedNodeMeta {
    id: String,
    guid: Option<String>,
    date_added: Option<String>,
}

fn new_bookmarks() -> Value {
    let folder = |id, name| json!({"id": id, "type": "folder", "name": name, "children": []});
    json!({
        "version": 1,
        "roots": {
            "bookmark_bar": folder("1", "Bookmarks bar"),
            "other": folder("2", "Other bookmarks"),
            "synced": folder("3", "Mobile bookmarks")
        }
    })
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

fn is_managed(node: &Value) -> bool {
    node.get("meta_info")
        .and_then(|m| m.get(MANAGED_KEY))
        .and_then(Value::as_str)
        == Some("1")
}

fn is_managed_folder(node: &Value) -> bool {
    is_managed(node)
        && node.get("meta_info")
            .and_then(|m| m.get(MANAGED_FOLDER_KEY))
            .and_then(Value::as_str)
            == Some("1")
}

fn managed_key(bookmark: &Bookmark) -> String {
    let trimmed = bookmark.id.trim();
    if !trimmed.is_empty() {
        trimmed.to_owned()
    } else {
        bookmark.url.trim().to_owned()
    }
}

fn normalize_folder(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("bookmarks bar")
        || trimmed.eq_ignore_ascii_case("bookmarks")
        || trimmed.eq_ignore_ascii_case("other bookmarks")
        || trimmed.eq_ignore_ascii_case("mobile bookmarks")
        || matches!(trimmed, "书签栏" | "收藏夹栏" | "其他书签" | "移动设备书签")
    {
        ""
    } else {
        trimmed
    }
}

fn is_valid_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && !trimmed.chars().any(char::is_control)
}

fn collect_preserved_meta(
    node: &Value,
    url_meta: &mut HashMap<String, PreservedNodeMeta>,
    folder_meta: &mut HashMap<String, PreservedNodeMeta>,
) {
    let Some(children) = node.get("children").and_then(Value::as_array) else {
        return;
    };
    for child in children {
        let meta = child.get("id").and_then(Value::as_str).map(|id| PreservedNodeMeta {
            id: id.to_owned(),
            guid: child.get("guid").and_then(Value::as_str).map(str::to_owned),
            date_added: child
                .get("date_added")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
        if child["type"].as_str() == Some("url") && is_managed(child) {
            if let Some(m) = meta {
                if let Some(key) = child
                    .get("meta_info")
                    .and_then(|mi| mi.get(MANAGED_ID_KEY))
                    .and_then(Value::as_str)
                {
                    url_meta.entry(key.to_owned()).or_insert_with(|| m.clone());
                }
                if let Some(url) = child.get("url").and_then(Value::as_str) {
                    url_meta.entry(url.to_owned()).or_insert(m);
                }
            }
        } else if child["type"].as_str() == Some("folder") {
            if is_managed_folder(child) {
                if let (Some(name), Some(m)) = (child.get("name").and_then(Value::as_str), meta) {
                    folder_meta.entry(name.to_owned()).or_insert(m);
                }
            }
            collect_preserved_meta(child, url_meta, folder_meta);
        }
    }
}

fn strip_managed_nodes(node: &mut Value) -> bool {
    let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut removed = false;
    let mut kept = Vec::with_capacity(children.len());
    for mut child in children.drain(..) {
        if child["type"].as_str() == Some("url") && is_managed(&child) {
            removed = true;
            continue;
        }
        if child["type"].as_str() == Some("folder") {
            if strip_managed_nodes(&mut child) {
                removed = true;
            }
            let empty = child
                .get("children")
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty);
            if empty && is_managed_folder(&child) {
                removed = true;
                continue;
            }
        }
        kept.push(child);
    }
    *children = kept;
    removed
}

fn ensure_root_folder<'a>(document: &'a mut Value, root_key: &str, default_id: &str, default_name: &str) -> io::Result<&'a mut Value> {
    let roots = document
        .get_mut("roots")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| io::Error::other("书签缺少根目录"))?;
    let entry = roots.entry(root_key).or_insert_with(|| {
        json!({"id": default_id, "type": "folder", "name": default_name, "children": []})
    });
    if !entry.get("children").is_some_and(Value::is_array) {
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("children".into(), json!([]));
        } else {
            return Err(io::Error::other("书签目录格式异常"));
        }
    }
    Ok(entry)
}

fn allocate_id(counter: &mut u64, used: &mut HashSet<String>, preferred: Option<&str>) -> io::Result<String> {
    if let Some(id) = preferred {
        if !id.is_empty() && used.insert(id.to_owned()) {
            return Ok(id.to_owned());
        }
    }
    loop {
        *counter = counter
            .checked_add(1)
            .ok_or_else(|| io::Error::other("书签编号超过范围"))?;
        let candidate = counter.to_string();
        if used.insert(candidate.clone()) {
            return Ok(candidate);
        }
    }
}

fn collect_used_ids(node: &Value, used: &mut HashSet<String>) {
    if let Some(id) = node.get("id").and_then(Value::as_str) {
        used.insert(id.to_owned());
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_used_ids(child, used);
        }
    }
}

fn build_managed_url_node(
    id: String,
    title: &str,
    url: &str,
    key: &str,
    preserved: Option<&PreservedNodeMeta>,
) -> Value {
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id));
    obj.insert("name".into(), json!(title));
    obj.insert("type".into(), json!("url"));
    obj.insert("url".into(), json!(url));
    if let Some(meta) = preserved {
        if let Some(guid) = &meta.guid {
            obj.insert("guid".into(), json!(guid));
        }
        if let Some(date_added) = &meta.date_added {
            obj.insert("date_added".into(), json!(date_added));
        }
    }
    obj.insert(
        "meta_info".into(),
        json!({
            MANAGED_KEY: "1",
            MANAGED_ID_KEY: key
        }),
    );
    Value::Object(obj)
}

fn build_managed_folder_node(
    id: String,
    name: &str,
    preserved: Option<&PreservedNodeMeta>,
) -> Value {
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id));
    obj.insert("name".into(), json!(name));
    obj.insert("type".into(), json!("folder"));
    obj.insert("children".into(), json!([]));
    if let Some(meta) = preserved {
        if let Some(guid) = &meta.guid {
            obj.insert("guid".into(), json!(guid));
        }
        if let Some(date_added) = &meta.date_added {
            obj.insert("date_added".into(), json!(date_added));
        }
    }
    obj.insert(
        "meta_info".into(),
        json!({
            MANAGED_KEY: "1",
            MANAGED_FOLDER_KEY: "1"
        }),
    );
    Value::Object(obj)
}

pub fn sync(
    old: Option<&[u8]>,
    bookmarks: &[Bookmark],
    replace: bool,
) -> io::Result<BookmarkSyncResult> {
    let valid: Vec<&Bookmark> = bookmarks
        .iter()
        .filter(|b| is_valid_http_url(&b.url))
        .collect();

    if valid.is_empty() && old.is_none() {
        return Ok(BookmarkSyncResult::default());
    }

    let mut document = match old {
        Some(bytes) => match serde_json::from_slice::<Value>(bytes) {
            Ok(doc) => doc,
            Err(_) if replace => new_bookmarks(),
            Err(_) => return Err(io::Error::other("已有书签格式异常，已保留原文件")),
        },
        None => new_bookmarks(),
    };

    let original_roots = document.get("roots").cloned();

    // Ensure standard roots exist before inspecting.
    ensure_root_folder(&mut document, "bookmark_bar", "1", "Bookmarks bar")?;
    ensure_root_folder(&mut document, "other", "2", "Other bookmarks")?;
    ensure_root_folder(&mut document, "synced", "3", "Mobile bookmarks")?;

    let mut preserved_urls = HashMap::new();
    let mut preserved_folders = HashMap::new();
    if let Some(roots) = document.get("roots").and_then(Value::as_object) {
        for key in ["bookmark_bar", "other"] {
            if let Some(root) = roots.get(key) {
                collect_preserved_meta(root, &mut preserved_urls, &mut preserved_folders);
            }
        }
    }

    let mut had_managed = false;
    if replace {
        for key in ["bookmark_bar", "other"] {
            if let Some(children) = document
                .pointer_mut(&format!("/roots/{key}/children"))
                .and_then(Value::as_array_mut)
            {
                if !children.is_empty() {
                    had_managed = true;
                }
                children.clear();
            }
        }
    } else {
        for key in ["bookmark_bar", "other"] {
            if let Some(root) = document.pointer_mut(&format!("/roots/{key}")) {
                if strip_managed_nodes(root) {
                    had_managed = true;
                }
            }
        }
    }

    if valid.is_empty() {
        if !had_managed {
            return Ok(BookmarkSyncResult::default());
        }
        if let Some(root) = document.as_object_mut() {
            root.remove("checksum");
        }
        let bar_empty = document
            .pointer("/roots/bookmark_bar/children")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty);
        return Ok(BookmarkSyncResult {
            document: Some(document),
            show_bookmark_bar: bar_empty.then_some(false),
        });
    }

    let mut used_ids = HashSet::new();
    let mut id_counter = 3u64;
    if let Some(roots) = document.get("roots").and_then(Value::as_object) {
        for root in roots.values() {
            id_counter = id_counter.max(max_id(root));
            collect_used_ids(root, &mut used_ids);
        }
    }

    let mut seen_urls = HashSet::new();
    let mut any_shared_on_bar = false;

    for bookmark in &valid {
        let url = bookmark.url.trim();
        if !seen_urls.insert(url.to_owned()) {
            continue;
        }
        let target_root = if bookmark.show_on_bookmark_bar {
            any_shared_on_bar = true;
            "bookmark_bar"
        } else {
            "other"
        };
        let folder_name = normalize_folder(&bookmark.folder);
        let key = managed_key(bookmark);
        let title = if bookmark.title.trim().is_empty() {
            url
        } else {
            bookmark.title.trim()
        };
        let preserved = preserved_urls.get(&key).or_else(|| preserved_urls.get(url));

        let root_children = document
            .pointer_mut(&format!("/roots/{target_root}/children"))
            .and_then(Value::as_array_mut)
            .ok_or_else(|| io::Error::other("书签栏格式异常"))?;

        let target_children = if folder_name.is_empty() {
            root_children
        } else {
            let folder_pos = root_children.iter().position(|node| {
                node["type"].as_str() == Some("folder")
                    && node["name"].as_str() == Some(folder_name)
            });
            let idx = match folder_pos {
                Some(idx) => idx,
                None => {
                    let f_preserved = preserved_folders.get(folder_name);
                    let fid = allocate_id(
                        &mut id_counter,
                        &mut used_ids,
                        f_preserved.map(|m| m.id.as_str()),
                    )?;
                    root_children.push(build_managed_folder_node(fid, folder_name, f_preserved));
                    root_children.len() - 1
                }
            };
            root_children[idx]
                .get_mut("children")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| io::Error::other("书签文件夹格式异常"))?
        };

        let already_exists = target_children
            .iter()
            .any(|node| node["type"].as_str() == Some("url") && node["url"].as_str() == Some(url));
        if already_exists {
            continue;
        }

        let node_id = allocate_id(
            &mut id_counter,
            &mut used_ids,
            preserved.map(|m| m.id.as_str()),
        )?;
        target_children.push(build_managed_url_node(node_id, title, url, &key, preserved));
    }

    let bar_has_items = document
        .pointer("/roots/bookmark_bar/children")
        .and_then(Value::as_array)
        .is_some_and(|c| !c.is_empty());

    let show_bookmark_bar = if any_shared_on_bar {
        Some(true)
    } else if !bar_has_items {
        Some(false)
    } else {
        None
    };

    let changed = old.is_none() || original_roots.as_ref() != document.get("roots");
    if changed {
        if let Some(root) = document.as_object_mut() {
            root.remove("checksum");
        }
        Ok(BookmarkSyncResult {
            document: Some(document),
            show_bookmark_bar,
        })
    } else {
        Ok(BookmarkSyncResult {
            document: None,
            show_bookmark_bar,
        })
    }
}

pub fn update(
    old: Option<&[u8]>,
    bookmarks: &[Bookmark],
    replace: bool,
) -> io::Result<Option<Value>> {
    Ok(sync(old, bookmarks, replace)?.document)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bm(id: &str, title: &str, url: &str, folder: &str, show_on_bar: bool) -> Bookmark {
        Bookmark {
            id: id.into(),
            title: title.into(),
            url: url.into(),
            folder: folder.into(),
            show_on_bookmark_bar: show_on_bar,
            remark: String::new(),
        }
    }

    #[test]
    fn default_bookmarks_stay_off_bookmark_bar_and_sync_to_other() {
        let items = vec![
            bm("b1", "Google Ads", "https://ads.google.com/", "", false),
            bm("b2", "Meta", "https://business.facebook.com/", "广告", false),
        ];
        let res = sync(None, &items, false).unwrap();
        assert_eq!(res.show_bookmark_bar, Some(false));
        let doc = res.document.expect("should create bookmarks doc");
        assert!(doc["roots"]["bookmark_bar"]["children"]
            .as_array()
            .unwrap()
            .is_empty());
        let other = doc["roots"]["other"]["children"].as_array().unwrap();
        assert_eq!(other.len(), 2);
        assert_eq!(other[0]["url"], "https://ads.google.com/");
        assert_eq!(other[1]["type"], "folder");
        assert_eq!(other[1]["name"], "广告");
        assert_eq!(
            other[1]["children"][0]["url"],
            "https://business.facebook.com/"
        );
    }

    #[test]
    fn toggling_show_on_bookmark_bar_moves_item_and_preserves_personal_bookmarks() {
        let existing = json!({
            "version": 1,
            "roots": {
                "bookmark_bar": {
                    "id": "1",
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        {"id": "10", "type": "url", "name": "Personal", "url": "https://personal.example/"}
                    ]
                },
                "other": {"id": "2", "type": "folder", "name": "Other bookmarks", "children": []},
                "synced": {"id": "3", "type": "folder", "name": "Mobile bookmarks", "children": []}
            }
        });
        let raw = serde_json::to_vec(&existing).unwrap();

        // 1. Add shared bookmark with show_on_bookmark_bar = true
        let items_on = vec![bm("b1", "Shared", "https://shared.example/", "", true)];
        let res1 = sync(Some(&raw), &items_on, false).unwrap();
        assert_eq!(res1.show_bookmark_bar, Some(true));
        let doc1 = res1.document.unwrap();
        let bar1 = doc1["roots"]["bookmark_bar"]["children"].as_array().unwrap();
        assert_eq!(bar1.len(), 2);
        assert_eq!(bar1[0]["url"], "https://personal.example/");
        assert_eq!(bar1[1]["url"], "https://shared.example/");

        // 2. Re-sync identical bookmarks -> idempotent (no rewrite)
        let raw1 = serde_json::to_vec(&doc1).unwrap();
        let res_same = sync(Some(&raw1), &items_on, false).unwrap();
        assert!(res_same.document.is_none());
        assert_eq!(res_same.show_bookmark_bar, Some(true));

        // 3. Toggle show_on_bookmark_bar = false -> moves to other, keeps personal on bar
        let items_off = vec![bm("b1", "Shared", "https://shared.example/", "", false)];
        let res2 = sync(Some(&raw1), &items_off, false).unwrap();
        // Personal bookmark still on bar, so don't force-hide user's bar
        assert_eq!(res2.show_bookmark_bar, None);
        let doc2 = res2.document.unwrap();
        let bar2 = doc2["roots"]["bookmark_bar"]["children"].as_array().unwrap();
        assert_eq!(bar2.len(), 1);
        assert_eq!(bar2[0]["url"], "https://personal.example/");
        let other2 = doc2["roots"]["other"]["children"].as_array().unwrap();
        assert_eq!(other2.len(), 1);
        assert_eq!(other2[0]["url"], "https://shared.example/");

        // 4. Delete all shared bookmarks -> removes managed item, keeps personal
        let raw2 = serde_json::to_vec(&doc2).unwrap();
        let res3 = sync(Some(&raw2), &[], false).unwrap();
        let doc3 = res3.document.unwrap();
        assert_eq!(doc3["roots"]["bookmark_bar"]["children"].as_array().unwrap().len(), 1);
        assert!(doc3["roots"]["other"]["children"].as_array().unwrap().is_empty());
    }

    #[test]
    fn deleting_last_shared_bar_bookmark_hides_empty_bar() {
        let items = vec![bm("b1", "Shared", "https://shared.example/", "工具", true)];
        let res1 = sync(None, &items, false).unwrap();
        assert_eq!(res1.show_bookmark_bar, Some(true));
        let raw1 = serde_json::to_vec(&res1.document.unwrap()).unwrap();

        let res2 = sync(Some(&raw1), &[], false).unwrap();
        assert_eq!(res2.show_bookmark_bar, Some(false));
        let doc2 = res2.document.unwrap();
        assert!(doc2["roots"]["bookmark_bar"]["children"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}
