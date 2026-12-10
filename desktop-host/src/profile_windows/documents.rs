use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
};

pub(super) fn apply(directory: &Path, name: &str, read_existing: bool,
    update: impl FnOnce(Option<&[u8]>) -> io::Result<Option<Value>>) -> io::Result<()> {
    let target = directory.join(name);
    let old = match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&target)
    {
        Ok(file) => Some(file),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    let mut existing = None;
    if let Some(mut file) = old.as_ref() {
        let meta = file.metadata()?;
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other(format!("窗口 {name} 文件包含链接或类型异常")));
        }
        if read_existing {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            existing = Some(bytes);
        }
    }
    if let Some(document) = update(existing.as_deref())? {
        let mut next = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut next, &document)?;
        next.flush()?;
        next.as_file().sync_all()?;
        // MoveFileEx cannot replace the open destination on Windows. The
        // caller holds the profile directories while the leaf is replaced.
        drop(old);
        next.persist(&target).map_err(|err| err.error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_existing_preferences_after_reading() -> io::Result<()> {
        let profile = tempfile::tempdir()?;
        let file = profile.path().join("Preferences");
        std::fs::write(&file, r#"{"existing":true}"#)?;
        apply(profile.path(), "Preferences", true, |old| {
            let mut preferences: Value = serde_json::from_slice(old.expect("existing file"))?;
            preferences["updated"] = Value::Bool(true);
            Ok(Some(preferences))
        })?;
        let preferences: Value = serde_json::from_slice(&std::fs::read(file)?)?;
        assert_eq!(preferences, serde_json::json!({"existing":true,"updated":true}));
        Ok(())
    }
}
