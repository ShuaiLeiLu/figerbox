//! Opt-in local `SKILL.md` sources for the built-in Side Agent (ported from Moltskin-Browser MIT).
//! Supports scanning local folders (`.agents/skills`, `.claude/skills`, `.codex/skills`, `skills`,
//! or a direct skill folder), explicit `$skill-name` invocation, and `load_skill` tool reads.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const MAX_SOURCES: usize = 8;
const MAX_ENABLED: usize = 64;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const PAGE_CHARS: usize = 12_000;

static SKILLS_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> &'static Mutex<()> {
    SKILLS_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSkillMeta {
    pub name: String,
    pub summary: String,
    pub manual: bool,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedSource {
    path: String,
    enabled: Vec<String>,
}

fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("ai-agent").join("local_skills.json")
}

fn is_plain_entry(path: &Path, expect_dir: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return false;
    }
    if expect_dir {
        meta.is_dir()
    } else {
        meta.is_file() && meta.len() <= MAX_FILE_BYTES
    }
}

fn valid_skill_name(name: &str) -> bool {
    let n = name.trim();
    if n.is_empty() || n.len() > 64 {
        return false;
    }
    if n.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    n.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn parse_skill_md(folder: &Path) -> io::Result<(LocalSkillMeta, String)> {
    let file = folder.join("SKILL.md");
    if !is_plain_entry(&file, false) {
        return Err(io::Error::other("SKILL.md 不可读、为符号链接或超过 256 KiB"));
    }
    let bytes = fs::read(&file)?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err(io::Error::other("无效的技能文件"));
    }
    let raw = String::from_utf8(bytes)
        .map_err(|_| io::Error::other("SKILL.md 需为 UTF-8 编码"))?
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n");

    let rest = raw
        .strip_prefix("---\n")
        .ok_or_else(|| io::Error::other("SKILL.md 缺少 YAML Frontmatter 头部 (---)"))?;
    let end_idx = rest
        .find("\n---\n")
        .or_else(|| rest.find("\n---"))
        .ok_or_else(|| io::Error::other("SKILL.md Frontmatter 缺少结束分隔符 (---)"))?;
    let header = &rest[..end_idx];
    let body = rest[end_idx + 4..].trim().to_owned();
    if body.is_empty() {
        return Err(io::Error::other("技能正文不能为空"));
    }

    let mut name = folder
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut description = String::new();
    let mut manual = false;

    for line in header.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches('"').trim_matches('\'').trim();
            match key.as_str() {
                "name" if !val.is_empty() => name = val.to_owned(),
                "description" | "summary" if !val.is_empty() => description = val.to_owned(),
                "disable-model-invocation" => {
                    manual = val.eq_ignore_ascii_case("true");
                }
                _ => {}
            }
        }
    }

    if !valid_skill_name(&name) {
        return Err(io::Error::other(format!("无效技能名称: {name}")));
    }
    if description.is_empty() {
        description = body
            .lines()
            .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
            .unwrap_or(&name)
            .trim()
            .to_owned();
    }
    let summary: String = description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(360)
        .collect();

    Ok((
        LocalSkillMeta {
            name,
            summary,
            manual,
            folder: folder.to_string_lossy().to_string(),
        },
        body,
    ))
}

fn resolve_skill_root(raw: &str) -> io::Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(io::Error::other("请输入本地技能目录的绝对路径"));
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .ok_or_else(|| io::Error::other("无法解析用户主目录"))?;
        PathBuf::from(home).join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    if !expanded.is_absolute() {
        return Err(io::Error::other("请提供本地技能目录的绝对路径"));
    }
    let mut path = expanded;
    if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") && path.is_file() {
        if let Some(p) = path.parent() {
            path = p.to_path_buf();
        }
    }
    let canon = fs::canonicalize(&path)
        .map_err(|_| io::Error::other(format!("无法打开技能目录: {trimmed}")))?;
    if !is_plain_entry(&canon, true) {
        return Err(io::Error::other("技能目录不可用"));
    }
    if canon.join("SKILL.md").is_file() {
        return Ok(canon);
    }
    for sub in [".agents/skills", ".claude/skills", ".codex/skills", "skills"] {
        let cand = canon.join(sub);
        if is_plain_entry(&cand, true) {
            return Ok(cand);
        }
    }
    Ok(canon)
}

fn scan_root(root: &Path) -> io::Result<(BTreeMap<String, LocalSkillMeta>, Vec<String>)> {
    let mut skills = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut folders = Vec::new();
    if root.join("SKILL.md").is_file() {
        folders.push(root.to_path_buf());
    } else {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let p = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if is_plain_entry(&p, true) && p.join("SKILL.md").is_file() {
                folders.push(p);
                if folders.len() > 256 {
                    break;
                }
            }
        }
    }
    folders.sort();
    for folder in folders {
        match parse_skill_md(&folder) {
            Ok((meta, _)) => {
                skills.insert(meta.name.clone(), meta);
            }
            Err(_) => {
                skipped.push(
                    folder
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                );
            }
        }
    }
    Ok((skills, skipped))
}

fn load_saved(data_dir: &Path) -> Vec<SavedSource> {
    let _g = lock().lock().unwrap();
    fs::read(store_path(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<SavedSource>>(&b).ok())
        .unwrap_or_default()
}

fn write_saved(data_dir: &Path, items: &[SavedSource]) -> io::Result<()> {
    let _g = lock().lock().unwrap();
    let path = store_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(items).map_err(io::Error::other)?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, &path)
}

pub fn scan_source_dir(raw_path: &str) -> io::Result<Value> {
    let root = resolve_skill_root(raw_path)?;
    let (skills, skipped) = scan_root(&root)?;
    if skills.is_empty() {
        return Err(io::Error::other("未在该目录中发现有效的 SKILL.md 技能"));
    }
    let list: Vec<Value> = skills
        .values()
        .map(|s| json!({ "name": s.name, "summary": s.summary, "manual": s.manual }))
        .collect();
    Ok(json!({
        "path": root.to_string_lossy(),
        "skills": list,
        "skipped": skipped,
    }))
}

pub fn list_sources(data_dir: &Path) -> Value {
    let saved = load_saved(data_dir);
    let mut out = Vec::new();
    for src in saved {
        let root = PathBuf::from(&src.path);
        let (skills, skipped) = scan_root(&root).unwrap_or_default();
        let list: Vec<Value> = skills
            .values()
            .map(|s| {
                json!({
                    "name": s.name,
                    "summary": s.summary,
                    "manual": s.manual,
                    "enabled": src.enabled.iter().any(|e| e == &s.name),
                })
            })
            .collect();
        out.push(json!({
            "path": src.path,
            "skills": list,
            "enabled": src.enabled,
            "skipped": skipped,
        }));
    }
    json!({ "sources": out })
}

pub fn upsert_source(data_dir: &Path, raw_path: &str, enabled_names: &[String]) -> io::Result<Value> {
    let root = resolve_skill_root(raw_path)?;
    let (skills, _) = scan_root(&root)?;
    if skills.is_empty() {
        return Err(io::Error::other("未发现有效的 SKILL.md"));
    }
    let canon_str = root.to_string_lossy().to_string();
    let valid_enabled: Vec<String> = enabled_names
        .iter()
        .filter(|n| skills.contains_key(n.as_str()))
        .take(MAX_ENABLED)
        .cloned()
        .collect();

    let mut saved = load_saved(data_dir);
    if let Some(existing) = saved.iter_mut().find(|s| s.path == canon_str) {
        existing.enabled = valid_enabled;
    } else {
        if saved.len() >= MAX_SOURCES {
            return Err(io::Error::other(format!("最多挂载 {MAX_SOURCES} 个本地技能目录")));
        }
        saved.push(SavedSource {
            path: canon_str,
            enabled: valid_enabled,
        });
    }
    write_saved(data_dir, &saved)?;
    Ok(list_sources(data_dir))
}

pub fn remove_source(data_dir: &Path, raw_path: &str) -> io::Result<Value> {
    let mut saved = load_saved(data_dir);
    saved.retain(|s| s.path != raw_path);
    write_saved(data_dir, &saved)?;
    Ok(list_sources(data_dir))
}

/// Detect explicit `$skill-name` prefix at the start of a Side Agent user prompt.
pub fn extract_explicit_skill_name(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    let rest = trimmed.strip_prefix('$')?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if valid_skill_name(&name) {
        Some(name)
    } else {
        None
    }
}

pub fn load_enabled_skill(data_dir: &Path, skill_name: &str) -> io::Result<Value> {
    let target = skill_name.trim();
    let saved = load_saved(data_dir);
    for src in saved {
        if !src.enabled.iter().any(|e| e == target) {
            continue;
        }
        let root = PathBuf::from(&src.path);
        if let Ok((skills, _)) = scan_root(&root) {
            if let Some(meta) = skills.get(target) {
                let (_, body) = parse_skill_md(Path::new(&meta.folder))?;
                let content: String = body.chars().take(PAGE_CHARS).collect();
                return Ok(json!({
                    "name": meta.name,
                    "summary": meta.summary,
                    "content": content,
                    "truncated": body.chars().count() > PAGE_CHARS,
                }));
            }
        }
    }
    Err(io::Error::other(format!("未找到已启用的本地技能 `{target}`")))
}

pub fn enabled_catalog_prompt(data_dir: &Path) -> String {
    let saved = load_saved(data_dir);
    let mut lines = Vec::new();
    for src in saved {
        let root = PathBuf::from(&src.path);
        let Ok((skills, _)) = scan_root(&root) else {
            continue;
        };
        for name in &src.enabled {
            if let Some(meta) = skills.get(name) {
                if !meta.manual {
                    lines.push(format!("- {}: {}", meta.name, meta.summary));
                }
            }
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "\n[已启用的本地技能库（按需调用 load_skill(name) 读取完整指引）]\n{}",
            lines.join("\n")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_skill_scan_enable_explicit_and_load_roundtrip() {
        let data_dir = tempfile::tempdir().unwrap();
        let skill_repo = tempfile::tempdir().unwrap();
        let skill_folder = skill_repo.path().join("skills").join("weekly-report");
        fs::create_dir_all(&skill_folder).unwrap();
        fs::write(
            skill_folder.join("SKILL.md"),
            "---\nname: weekly-report\ndescription: Collect weekly metrics across profiles\n---\n\n# Steps\n1. Open dashboard\n2. Snapshot metrics\n",
        )
        .unwrap();

        let scanned = scan_source_dir(&skill_repo.path().to_string_lossy()).unwrap();
        assert_eq!(scanned["skills"].as_array().unwrap().len(), 1);
        assert_eq!(scanned["skills"][0]["name"], "weekly-report");

        let saved = upsert_source(
            data_dir.path(),
            &skill_repo.path().to_string_lossy(),
            &["weekly-report".to_owned()],
        )
        .unwrap();
        assert_eq!(saved["sources"].as_array().unwrap().len(), 1);

        assert_eq!(
            extract_explicit_skill_name("$weekly-report 帮我跑本周数据").as_deref(),
            Some("weekly-report")
        );
        let loaded = load_enabled_skill(data_dir.path(), "weekly-report").unwrap();
        assert!(loaded["content"].as_str().unwrap().contains("Snapshot metrics"));
        assert!(enabled_catalog_prompt(data_dir.path()).contains("weekly-report"));
    }
}
