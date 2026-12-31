use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, Write},
    path::{Component, Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipWriter};

const MAX_ICON: u64 = 200 * 1024;
const MAX_PACKAGE: u64 = 24 * 1024 * 1024;

fn grant_path(data_dir: &Path, selected: &str) -> PathBuf {
    let key = format!("{:x}", Sha256::digest(selected.as_bytes()));
    data_dir.join("extension-selections").join(key)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileExtension {
    id: String,
    local_path: String,
    chrome_ext_id: String,
    has_package: bool,
    pin_mode: i64,
}

pub(super) fn prepare_for_profile(
    host: &crate::Host,
    session: &str,
    profile_id: &str,
    options: &mut fingerbox_host::window_options::WindowOptions,
    cancelled: &dyn Fn() -> bool,
) -> io::Result<()> {
    let plan = host.service_request(session, "/extension/for-profile", Some(json!({"profileId": profile_id})))?;
    let extensions: Vec<ProfileExtension> = serde_json::from_value(plan)?;
    if extensions.is_empty() {
        return Ok(());
    }
    let directory = host.data_dir.join("Extensions");
    fs::create_dir_all(&directory)?;
    let root = directory.canonicalize()?;
    if root != host.data_dir.canonicalize()?.join("Extensions") {
        return Err(io::Error::other("扩展缓存目录已被重定向"));
    }
    for extension in extensions {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消启动"));
        }
        if extension.id.len() > 100 || !fingerbox_host::profile_selection::valid_id(&extension.id) {
            continue;
        }
        let path = match cached_for_profile(host, session, profile_id, &root, &extension) {
            Ok(path) => path,
            Err(err) => {
                // Match the existing launch behavior when an optional team
                // extension is unavailable. Other extensions are independent.
                eprintln!("无法准备扩展 {}: {err}", extension.id);
                continue;
            }
        };
        let Some(path) = path else { continue };
        options.extension_paths.push(path);
        if let Ok(id) = extension_id(&extension.chrome_ext_id) {
            match extension.pin_mode {
                1 => options.pin_extensions.push(id),
                2 => options.unpin_extensions.push(id),
                _ => (),
            }
        }
    }
    Ok(())
}

fn cached_for_profile(
    host: &crate::Host,
    session: &str,
    profile_id: &str,
    root: &Path,
    extension: &ProfileExtension,
) -> io::Result<Option<PathBuf>> {
    let usable = |path: &Path| {
        let canonical = path.canonicalize().ok()?;
        if canonical.parent() == Some(root) && canonical.file_name() == path.file_name()
            && !path.to_string_lossy().contains(',') && child(&canonical, Path::new("manifest.json")).is_some() {
            // Chromium derives the identity of an unpacked extension without
            // a manifest key from its path. Reuse the original path spelling.
            return Some(path.to_owned());
        }
        None
    };
    if !extension.local_path.is_empty() && !extension.local_path.contains(',') {
        let selected = Path::new(&extension.local_path);
        let grant = fs::read(grant_path(&host.data_dir, &extension.local_path)).ok()
            .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok());
        if let Some(granted) = grant.filter(|_| selected.is_absolute()) {
            if selected.canonicalize().is_ok_and(|path| path == granted && child(&path, Path::new("manifest.json")).is_some()) {
                return Ok(Some(selected.to_owned()));
            }
        }
    }
    let dest = host.data_dir.join("Extensions").join(&extension.id);
    if let Some(path) = usable(&dest) {
        return Ok(Some(path));
    }
    // The store import also stages a local copy. Accept its exact cache path
    // without treating a path saved on the team server as a local directory grant.
    let store_copy = Path::new(&extension.local_path).file_name().and_then(|name| name.to_str());
    if let Ok(id) = extension_id(&extension.chrome_ext_id) {
        let prefix = format!("store_{id}_");
        if let Some(name) = store_copy.filter(|name| {
            name.strip_prefix(&prefix).is_some_and(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        }) {
            if let Some(path) = usable(&host.data_dir.join("Extensions").join(name)) {
                return Ok(Some(path));
            }
        }
    }
    if !extension.has_package {
        return Ok(None);
    }
    let receipt = host.service_request(session, "/extension/for-profile/package", Some(json!({
        "profileId": profile_id, "id": extension.id
    })))?;
    let encoded = receipt["packageBase64"].as_str().filter(|value| value.len() as u64 <= MAX_PACKAGE * 4 / 3)
        .ok_or_else(|| io::Error::other("扩展包超过大小限制或格式异常"))?;
    if receipt["id"].as_str() != Some(extension.id.as_str()) {
        return Err(io::Error::other("扩展包与所选扩展不匹配"));
    }
    let bytes = STANDARD.decode(encoded).map_err(io::Error::other)?;
    let stage = tempfile::Builder::new().prefix(".profile-extension-").tempdir_in(root)?;
    crate::download::unpack(io::Cursor::new(bytes), stage.path(), 256 * 1024 * 1024)?;
    metadata(&stage.path().canonicalize()?)?;
    if let Err(err) = fs::rename(stage.path(), &dest) {
        if !dest.is_dir() {
            return Err(err);
        }
    }
    usable(&dest).map(Some).ok_or_else(|| io::Error::other("扩展包未能安装到本机缓存"))
}

// Browser manifests and locale names are input files. Resolve referenced
// files against the directory selected by the user, including symlink targets.
fn child(root: &Path, relative: &Path) -> Option<PathBuf> {
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path = root.join(relative).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

fn read_manifest_json(path: &Path) -> io::Result<Value> {
    let bytes = fs::read(path)?;
    let utf8 = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    Ok(serde_json::from_slice(utf8)?)
}

fn localized(root: &Path, text: &str, locale: &str) -> String {
    if let Some(key) = text
        .strip_prefix("__MSG_")
        .and_then(|s| s.strip_suffix("__"))
    {
        for language in ["zh_CN", locale, "en", "en_US"] {
            let relative = Path::new("_locales").join(language).join("messages.json");
            let Some(path) = child(root, &relative) else {
                continue;
            };
            let Ok(messages) = read_manifest_json(&path) else {
                continue;
            };
            let entry = messages
                .get(key)
                .or_else(|| messages.as_object()?.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_,v)| v));
            if let Some(message) = entry.and_then(|e| e["message"].as_str()).filter(|s| !s.is_empty()) {
                return message.into();
            }
        }
    }
    text.into()
}

fn icon(root: &Path, icons: &Value) -> Option<String> {
    let mut sizes: Vec<_> = icons
        .as_object()?
        .iter()
        .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?)))
        .collect();
    sizes.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    let (_, name) = sizes
        .iter()
        .find(|(size, _)| *size <= 128)
        .or_else(|| sizes.first())?;
    let path = child(root, Path::new(name))?;
    let file = fs::File::open(&path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_ICON + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_ICON {
        return None;
    }
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let mime = match ext.as_str() {
        "svg" => "image/svg+xml",
        "jpeg" | "jpg" => "image/jpeg",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn package(root: &Path) -> io::Result<String> {
    let mut file = tempfile::tempfile()?;
    let mut writer = ZipWriter::new(&mut file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let ty = entry.file_type()?;
            if ty.is_symlink() || !path.canonicalize()?.starts_with(root) {
                continue;
            }
            let name = path
                .strip_prefix(root)
                .map_err(io::Error::other)?
                .to_string_lossy()
                .replace('\\', "/");
            if ty.is_dir() {
                writer.add_directory(name, options)?;
                dirs.push(path);
            } else if ty.is_file() {
                writer.start_file(name, options)?;
                io::copy(&mut fs::File::open(path)?, &mut writer)?;
            }
        }
    }
    writer.finish()?;
    if file.metadata()?.len() > MAX_PACKAGE {
        return Ok(String::new());
    }
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(STANDARD.encode(bytes))
}

pub fn inspect(selected: &str, data_dir: &Path) -> io::Result<Value> {
    let root = Path::new(selected).canonicalize()?;
    let mut info = metadata(&root)?;
    info["sourceType"] = json!("local");
    info["localPath"] = json!(selected);
    info["chromeExtId"] = json!("");
    info["packageBase64"] = json!(package(&root).unwrap_or_default());
    let grant = grant_path(data_dir, selected);
    let directory = grant.parent().ok_or_else(|| io::Error::other("扩展选择目录无效"))?;
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut file, &root)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(grant).map_err(|err| err.error)?;
    Ok(info)
}

fn metadata(root: &Path) -> io::Result<Value> {
    let manifest = child(root, Path::new("manifest.json"))
        .ok_or_else(|| io::Error::other("目录中不存在 manifest.json 文件，请重新选择"))?;
    let manifest = read_manifest_json(&manifest)?;
    let locale = manifest["default_locale"].as_str().unwrap_or("en");
    let name = manifest["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| root.file_name().and_then(|s| s.to_str()))
        .unwrap_or_default();
    Ok(json!({
        "name": localized(root, name, locale),
        "version": manifest["version"].as_str().unwrap_or("1.0.0"),
        "description": localized(root, manifest["description"].as_str().unwrap_or(""), locale),
        "iconData": icon(root, &manifest["icons"]).unwrap_or_default(),
    }))
}

fn extension_id(input: &str) -> io::Result<String> {
    let input = input.trim();
    let candidate = if let Ok(url) = reqwest::Url::parse(input) {
        if url.scheme() != "https"
            || !matches!(
                url.host_str(),
                Some("chromewebstore.google.com" | "chrome.google.com")
            )
        {
            return Err(io::Error::other("请输入 Chrome 应用商店详情页链接"));
        }
        url.path_segments()
            .and_then(|mut parts| parts.rfind(|p| !p.is_empty()))
            .unwrap_or("")
            .to_owned()
    } else {
        input.to_owned()
    };
    let id = candidate.to_ascii_lowercase();
    if id.len() != 32 || !id.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
        return Err(io::Error::other("扩展 ID 无效"));
    }
    Ok(id)
}

fn crx_zip(package: &[u8]) -> io::Result<&[u8]> {
    fn number(buf: &[u8], offset: usize) -> io::Result<usize> {
        let bytes = buf
            .get(offset..offset + 4)
            .ok_or_else(|| io::Error::other("扩展包头不完整"))?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()) as usize)
    }
    if !package.starts_with(b"Cr24") {
        return Err(io::Error::other("扩展包格式无效"));
    }
    let offset = match number(package, 4)? {
        2 => 16usize
            .checked_add(number(package, 8)?)
            .and_then(|n| n.checked_add(number(package, 12).ok()?)),
        3 => 12usize.checked_add(number(package, 8)?),
        _ => return Err(io::Error::other("不支持此扩展包版本")),
    };
    offset
        .and_then(|n| package.get(n..))
        .filter(|data| !data.is_empty())
        .ok_or_else(|| io::Error::other("缺少扩展压缩数据"))
}

fn latest_store_prodversion() -> String {
    crate::kernel::catalog()
        .ok()
        .and_then(|entries| entries.into_iter().next())
        .map(|entry| entry.version)
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "158.0.8127.107".into())
}

pub fn fetch(store_url: &str, extensions: &Path) -> io::Result<Value> {
    let id = extension_id(store_url)?;
    let prodversion = latest_store_prodversion();
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(io::Error::other)?;
    let response = client
        .get("https://clients2.google.com/service/update2/crx")
        .query(&[
            ("response", "redirect"),
            ("prodversion", prodversion.as_str()),
            ("acceptformat", "crx2,crx3"),
            ("x", &format!("id={id}&uc")),
        ])
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(io::Error::other)?;
    const MAX_CRX: u64 = 256 * 1024 * 1024;
    let mut package = Vec::new();
    response.take(MAX_CRX + 1).read_to_end(&mut package)?;
    if package.len() as u64 > MAX_CRX {
        return Err(io::Error::other("商店扩展包过大"));
    }
    publish(store_url, &id, crx_zip(&package)?, extensions)
}

fn publish(store_url: &str, id: &str, zip: &[u8], extensions: &Path) -> io::Result<Value> {
    let digest = format!("{:x}", Sha256::digest(zip));
    fs::create_dir_all(extensions)?;
    // A running profile may still be using the previous unpacked version.
    // Publish the new package in a separate directory after validating it.
    let dest = extensions.join(format!("store_{id}_{digest}"));
    if !dest.exists() {
        let stage = tempfile::Builder::new()
            .prefix(".store-")
            .tempdir_in(extensions)?;
        crate::download::unpack(io::Cursor::new(zip), stage.path(), 1024 * 1024 * 1024)?;
        metadata(&stage.path().canonicalize()?)?;
        if let Err(err) = fs::rename(stage.path(), &dest) {
            if !dest.is_dir() {
                return Err(err);
            }
        }
    }
    let mut result = metadata(&dest.canonicalize()?)?;
    result["sourceType"] = json!("store");
    result["storeUrl"] = json!(store_url.trim());
    result["chromeExtId"] = json!(id);
    result["localPath"] = json!(dest);
    result["packageBase64"] = json!(if zip.len() as u64 <= MAX_PACKAGE {
        STANDARD.encode(zip)
    } else {
        String::new()
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_store_links_and_crx_headers() {
        let id = "abcdefghijklmnopabcdefghijklmnop";
        assert_eq!(
            extension_id(&format!(
                "https://chromewebstore.google.com/detail/demo/{id}?hl=zh"
            ))
            .unwrap(),
            id
        );
        assert!(extension_id(&format!("https://example.invalid/{id}")).is_err());
        assert_eq!(crx_zip(b"Cr24\x03\0\0\0\x01\0\0\0xPK").unwrap(), b"PK");
        assert_eq!(
            crx_zip(b"Cr24\x02\0\0\0\x01\0\0\0\x02\0\0\0abcPK").unwrap(),
            b"PK"
        );
        assert!(crx_zip(b"Cr24\x03\0\0\0\xff\xff\xff\xff").is_err());
    }

    #[test]
    fn reads_localized_manifest_and_creates_a_portable_package() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("测试扩展");
        fs::create_dir_all(root.join("_locales/zh_CN"))?;
        fs::write(
            root.join("manifest.json"),
            r#"{"name":"__MSG_name__","version":"2.3","icons":{"128":"icon.png"}}"#,
        )?;
        fs::write(
            root.join("_locales/zh_CN/messages.json"),
            r#"{"name":{"message":"测试"}}"#,
        )?;
        fs::write(root.join("icon.png"), b"image")?;
        let result = inspect(root.to_str().unwrap(), temp.path())?;
        assert_eq!(result["name"], "测试");
        assert_eq!(result["version"], "2.3");
        assert_eq!(result["iconData"], "data:image/png;base64,aW1hZ2U=");
        let bytes = STANDARD
            .decode(result["packageBase64"].as_str().unwrap())
            .unwrap();
        let mut zip = zip::ZipArchive::new(io::Cursor::new(&bytes))?;
        assert!(zip.by_name("_locales/zh_CN/messages.json").is_ok());
        assert!(zip.by_name("manifest.json").is_ok());
        let id = "abcdefghijklmnopabcdefghijklmnop";
        let store = temp.path().join("store");
        let result = publish(id, id, &bytes, &store)?;
        assert_eq!(result["sourceType"], "store");
        assert_eq!(result["name"], "测试");
        assert_eq!(result["packageBase64"], STANDARD.encode(&bytes));
        assert_eq!(
            publish(id, id, &bytes, &store)?["localPath"],
            result["localPath"]
        );
        assert!(publish(id, id, b"invalid zip", &store).is_err());
        assert_eq!(fs::read_dir(store)?.count(), 1);
        Ok(())
    }

    #[test]
    fn outside_manifest_paths_do_not_read_neighboring_files() -> io::Result<()> {
        let parent = tempfile::tempdir()?;
        let root = parent.path().join("extension");
        fs::create_dir(&root)?;
        fs::write(parent.path().join("outside.png"), b"outside")?;
        fs::write(
            root.join("manifest.json"),
            r#"{"icons":{"32":"../outside.png"}}"#,
        )?;
        assert_eq!(inspect(root.to_str().unwrap(), parent.path())?["iconData"], "");
        Ok(())
    }
}
