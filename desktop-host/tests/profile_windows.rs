#![cfg(windows)]

use fingerbox_host::profile_windows::ProfileProcess;
use std::{fs, io, path::PathBuf};

#[test]
#[ignore = "requires an interactive Windows session and FINGERBOX_QA_CHROME"]
fn historical_profile_opens_reuses_closes_and_reopens() -> io::Result<()> {
    let kernel = PathBuf::from(std::env::var_os("FINGERBOX_QA_CHROME").expect("QA Chromium path"));
    let data = tempfile::tempdir()?;
    let root = data.path().join("资料 副本");
    let default = root.join("qa-147/Default");
    fs::create_dir_all(&default)?;
    let bookmark = default.join("Bookmarks");
    let document = serde_json::json!({
        "version":1, "roots":{
            "bookmark_bar":{"id":"1","name":"Bookmarks bar","type":"folder","children":[
                {"id":"4","name":"Migration QA","type":"url","url":"https://example.invalid/qa"}
            ]},
            "other":{"id":"2","name":"Other bookmarks","type":"folder","children":[]},
            "synced":{"id":"3","name":"Mobile bookmarks","type":"folder","children":[]}
        }
    });
    fs::write(&bookmark, serde_json::to_vec(&document)?)?;
    let start = |id: &str| {
        ProfileProcess::start(
            &root,
            id,
            &kernel,
            148,
            &[],
            &Default::default(),
            |_| Ok(()),
        )
    };
    let version_file = default.parent().unwrap().join("Last Version");
    fs::write(&version_file, "150.0.1.1")?;
    let error = start("qa-147").err().expect("prevent profile downgrade");
    assert!(error.to_string().contains("更新的内核"));
    assert_eq!(fs::read_to_string(&version_file)?, "150.0.1.1");
    fs::write(version_file, "147.0.1.1")?;
    let browser_file = default.parent().unwrap().join("Last Browser");
    let marker: Vec<_> = r"C:\历史内核\chrome-bin\150\chrome.exe"
        .encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
    fs::write(&browser_file, marker)?;
    let error = start("qa-147").err().expect("respect the newer Last Browser marker");
    assert!(error.to_string().contains("Chrome 150"));
    fs::remove_file(browser_file)?;
    assert!(start("../outside").is_err());
    fs::create_dir(root.join("incomplete"))?;
    fs::write(root.join("incomplete/marker"), "preserve")?;
    assert!(start("incomplete").is_err());
    assert_eq!(
        fs::read_to_string(root.join("incomplete/marker"))?,
        "preserve"
    );
    assert!(!root.join("incomplete/Default").exists());
    let fresh_root = data.path().join("fresh/cache");
    let mut fresh = ProfileProcess::start(
        &fresh_root,
        "new",
        &kernel,
        148,
        &[],
        &Default::default(),
        |_| Ok(()),
    )?;
    fresh.wait_ready()?;
    fresh.close()?;
    drop(fresh);
    assert!(fresh_root.join("new/Default/Preferences").is_file());
    let mut first = start("qa-147")?;
    let pid = first.wait_ready()?;
    assert_eq!(first.wait_ready()?, pid);
    assert!(start("qa-147").is_err());
    first.close()?;
    assert!(!first.running()?);
    drop(first);
    assert!(default.join("Preferences").is_file());
    let mut second = start("qa-147")?;
    second.wait_ready()?;
    second.close()?;
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(bookmark)?)?;
    assert_eq!(
        saved["roots"]["bookmark_bar"]["children"][0]["url"],
        "https://example.invalid/qa"
    );
    Ok(())
}
