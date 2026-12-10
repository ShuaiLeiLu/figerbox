#![cfg(windows)]

use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener},
    process::{Command, Stdio},
    time::Duration,
};

#[test]
fn older_service_without_preflight_preserves_local_files() -> io::Result<()> {
    verify_preserved(
        "clearCookies",
        "/browser/cookies/clear-plan",
        "404 Not Found",
        "",
        "升级服务端",
    )
}

#[test]
fn older_inventory_without_an_explicit_cache_root_preserves_local_files() -> io::Result<()> {
    verify_preserved(
        "clearAllLocalCache",
        "/browser/list",
        "200 OK",
        r#"{"success":true,"data":{"totalNum":1,"list":[{"id":"test-profile","status":0}]}}"#,
        "升级服务端",
    )
}

#[test]
fn missing_delete_preflight_never_sends_a_delete() -> io::Result<()> {
    verify_preserved(
        "deleteProfiles",
        "/browser/delete/plan",
        "404 Not Found",
        "",
        "升级服务端",
    )
}

#[test]
fn incomplete_inventory_preserves_all_profiles() -> io::Result<()> {
    verify_preserved(
        "clearAllLocalCache",
        "/browser/list",
        "200 OK",
        r#"{"success":true,"data":{"cacheDir":null,"totalNum":2,"list":[{"id":"test-profile","status":0}]}}"#,
        "窗口清单",
    )
}

#[test]
fn recycle_cleanup_preserves_files_when_preflight_is_missing_or_invalid() -> io::Result<()> {
    verify_preserved(
        "deleteRecycledProfiles",
        "/recycle/delete/plan",
        "404 Not Found",
        "",
        "升级服务端",
    )?;
    verify_preserved(
        "emptyRecycleBin",
        "/recycle/delete/plan",
        "200 OK",
        r#"{"success":true,"data":{"ids":["test-profile","../other"],"count":2,"cacheDir":null}}"#,
        "删除清单异常",
    )
}

fn verify_preserved(
    method: &str,
    route: &str,
    status: &'static str,
    body: &'static str,
    message: &str,
) -> io::Result<()> {
    verify_sequence(method, route, vec![(status, body)], Some(message))
}

#[test]
fn selected_cache_checks_the_directory_and_window_state_again_before_cleanup() -> io::Result<()> {
    let ready = (
        "200 OK",
        r#"{"success":true,"data":{"cacheDir":null,"ids":["test-profile"]}}"#,
    );
    let route = "/cache/clear/plan";
    verify_preserved("clearCache", route, "404 Not Found", "", "升级服务端")?;
    verify_sequence(
        "clearCache",
        route,
        vec![
            ready,
            (
                "200 OK",
                r#"{"success":true,"data":{"cacheDir":null,"ids":[]}}"#,
            ),
        ],
        None,
    )?;
    verify_sequence(
        "clearCache",
        route,
        vec![
            ready,
            (
                "200 OK",
                r#"{"success":true,"data":{"cacheDir":"changed","ids":["test-profile"]}}"#,
            ),
        ],
        Some("目录已变更"),
    )
}

fn verify_sequence(
    method: &str,
    route: &str,
    responses: Vec<(&'static str, &'static str)>,
    message: Option<&str>,
) -> io::Result<()> {
    let data = tempfile::tempdir()?;
    let dir = data.path().join("BrowserCache/test-profile/Default");
    fs::create_dir_all(&dir)?;
    let fixture = dir.join("Cookies");
    fs::write(&fixture, b"preserve")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let expected_requests = responses.len();
    let server = std::thread::spawn(move || -> io::Result<Vec<String>> {
        let mut requests = Vec::new();
        for (status, body) in responses {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request)?;
            let mut length = None;
            for header in reader.by_ref().lines() {
                let header = header?;
                if header.is_empty() {
                    break;
                }
                if let Some((key, value)) = header.split_once(':') {
                    if key.eq_ignore_ascii_case("Content-Length") {
                        length = Some(value.trim().parse::<u64>().map_err(io::Error::other)?);
                    }
                }
            }
            io::copy(&mut reader.take(length.unwrap_or(0)), &mut io::sink())?;
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
            requests.push(request);
        }
        Ok(requests)
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_fingerbox-host"))
        .env("FINGERBOX_DATA_DIR", data.path())
        .env("FINGERBOX_RESOURCES_DIR", data.path())
        .env("FINGERBOX_BACKEND_URL", format!("http://{address}"))
        .env("NO_PROXY", "127.0.0.1")
        .env_remove("FINGERBOX_LOCAL_API_PORT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"id":"1","method":method,"session":"fixture","params":{"ids":["test-profile"],"exceptExtensions":false}})
    )?;
    let result = child.wait_with_output()?;
    assert!(result.status.success());
    let reply: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(reply["id"], "1");
    if let Some(message) = message {
        assert!(reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains(message));
    } else {
        assert_eq!(reply["result"]["ids"], json!([]));
    }
    assert_eq!(
        server.join().unwrap()?,
        vec![format!("POST {route} HTTP/1.1\r\n"); expected_requests]
    );
    assert_eq!(fs::read(fixture)?, b"preserve");
    Ok(())
}
