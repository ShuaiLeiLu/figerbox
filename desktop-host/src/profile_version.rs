use std::{
    fs::File,
    io::{self, Read},
};

fn marker(file: File, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("已有资料的版本标记过大"));
    }
    Ok(bytes)
}

fn browser_path(bytes: &[u8]) -> String {
    // Chromium on Windows may store a native UTF-16LE path without a BOM.
    if bytes.starts_with(&[0xff, 0xfe])
        || (bytes.len() % 2 == 0 && bytes.get(1) == Some(&0))
    {
        let pairs = bytes.strip_prefix(&[0xff, 0xfe]).unwrap_or(bytes).chunks_exact(2);
        let words: Vec<_> = pairs.map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        return String::from_utf16_lossy(&words);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn path_major(path: &str) -> Option<u32> {
    let mut after_kernel_root = false;
    let mut detected = None;
    for part in path.trim_matches(['\0', ' ', '\r', '\n']).split(['/', '\\']) {
        if after_kernel_root && (2..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) {
            detected = part.parse().ok();
        }
        let bundle = part.to_ascii_lowercase();
        let version_dir = after_kernel_root || bundle.contains("chromium") || bundle.contains("chrome");
        for token in part.split(|c: char| !c.is_ascii_digit() && c != '.').filter(|_| version_dir) {
            let mut pieces = token.split('.');
            let major = pieces.next().unwrap_or_default();
            if (2..=3).contains(&major.len()) && pieces.clone().count() == 3
                && pieces.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
                detected = major.parse().ok();
            }
        }
        after_kernel_root = part.eq_ignore_ascii_case("chrome-bin");
    }
    detected
}

pub fn minimum_major(mut open: impl FnMut(&str) -> io::Result<Option<File>>) -> io::Result<u32> {
    let mut major = 0;
    if let Some(file) = open("Last Version")? {
        let bytes = marker(file, 256)?;
        major = std::str::from_utf8(&bytes).ok().and_then(|s| s.trim().split('.').next())
            .and_then(|s| s.parse::<u32>().ok()).filter(|n| *n > 0)
            .ok_or_else(|| io::Error::other("无法识别已有资料的内核版本"))?;
    }
    if let Some(file) = open("Last Browser")? {
        let path = browser_path(&marker(file, 65536)?);
        major = major.max(path_major(&path).unwrap_or(0));
    }
    Ok(major)
}

pub fn require_compatible(minimum: u32, actual: u32) -> io::Result<()> {
    if actual < minimum {
        return Err(io::Error::other(format!("已有资料使用了更新的内核 Chrome {minimum}，请选择此版本或更高版本")));
    }
    Ok(())
}
