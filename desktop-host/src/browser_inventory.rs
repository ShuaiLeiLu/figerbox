use serde_json::{json, Value};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

fn listening(port: u16, own_port: Option<u16>) -> bool {
    Some(port) != own_port
        && TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            Duration::from_millis(450),
        )
        .is_ok()
}

pub fn detect(local_status: Value) -> io::Result<Value> {
    let mut providers: Vec<Value> =
        serde_json::from_str(include_str!("../../config/external-browsers.json"))?;
    let own_port = (local_status["listening"] == true)
        .then(|| {
            local_status["port"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
        })
        .flatten();
    std::thread::scope(|scope| {
        for provider in &mut providers {
            scope.spawn(move || {
                let mut port = provider["port"].as_u64().unwrap() as u16;
                let mut online = listening(port, own_port);
                if !online && provider["id"] == "yunlogin" && listening(55555, own_port) {
                    online = true;
                    port = 55555;
                }
                provider["online"] = json!(online);
                provider["activeUrl"] = json!(format!("http://127.0.0.1:{port}"));
            });
        }
    });
    #[cfg(windows)]
    let installations = installations();
    #[cfg(not(windows))]
    let installations: Vec<Value> = Vec::new();
    Ok(json!({"providers":providers,"installations":installations}))
}

#[cfg(windows)]
fn installations() -> Vec<Value> {
    use std::{
        env, fs,
        path::{Path, PathBuf},
    };
    let roaming = env::var_os("APPDATA").map(PathBuf::from);
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut found = Vec::new();
    let mut add = |provider: &str,
                   name: &str,
                   dirs: Vec<PathBuf>,
                   count_in: Option<(&str, &str)>| {
        let Some(path) = dirs.into_iter().find(|p| p.is_dir()) else {
            return;
        };
        let count = count_in
            .and_then(|(sub, prefix)| {
                fs::read_dir(path.join(sub)).ok().map(|dir| {
                    dir.flatten()
                        .filter(|e| {
                            e.file_type().is_ok_and(|t| t.is_dir())
                                && e.file_name().to_string_lossy().starts_with(prefix)
                        })
                        .count()
                })
            })
            .unwrap_or(0);
        found.push(json!({"provider":provider,"name":name,"dataPath":path,"profileDirCount":count,"note":"检测到本地目录"}));
    };
    let under =
        |root: &Option<PathBuf>, sub: &str| root.iter().map(|p| p.join(sub)).collect::<Vec<_>>();
    add(
        "yunlogin",
        "云登指纹浏览器 (YunLogin)",
        vec![Path::new(r"C:\.YunLogin\User Data").into()],
        Some(("", "Shop-")),
    );
    add(
        "bitbrowser",
        "比特浏览器 (BitBrowser)",
        under(&roaming, "BitBrowser"),
        Some(("BrowserCache", "")),
    );
    let mut ads = under(&roaming, "adspower_global");
    ads.extend(under(&local, "adspower_global-updater"));
    ads.push(Path::new(r"C:\.ADSPOWER_GLOBAL").into());
    add("adspower", "AdsPower", ads, None);
    for (id, name, sub) in [
        ("morelogin", "MoreLogin", "MoreLogin"),
        ("dolphin", "Dolphin{anty}", "dolphin_anty"),
        ("hubstudio", "HubStudio", "HubStudio"),
    ] {
        let mut dirs = under(&roaming, sub);
        dirs.extend(under(&local, sub));
        add(id, name, dirs, None);
    }
    found
}
