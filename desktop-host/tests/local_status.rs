use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, TcpListener},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn local_api_reports_why_it_is_not_listening() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    for (port, expected_port, expected_error) in [
        (None, 54345, None),
        (Some("0"), 0, Some("DISABLED")),
        (Some("65536"), 54345, Some("INVALID_PORT")),
    ] {
        let mut host = Command::new(env!("CARGO_BIN_EXE_fingerbox-host"));
        host.env("FINGERBOX_DATA_DIR", root.path())
            .env("FINGERBOX_RESOURCES_DIR", root.path())
            .env_remove("FINGERBOX_LOCAL_API_PORT")
            .env_remove("FINGERBOX_BACKEND_URL")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(port) = port {
            host.env("FINGERBOX_LOCAL_API_PORT", port);
        }
        let mut child = host.spawn()?;
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"id":"1","method":"getLocalApiStatus"})
        )?;
        let output = child.wait_with_output()?;
        assert!(output.status.success());
        let line = BufReader::new(output.stdout.as_slice())
            .lines()
            .next()
            .unwrap()?;
        let reply: Value = serde_json::from_str(&line)?;
        assert_eq!(reply["id"], "1");
        let state = &reply["result"];
        assert_eq!(state["port"], expected_port);
        if let Some(expected) = expected_error {
            assert_eq!(state["listening"], false);
            assert_eq!(state["error"], expected);
        } else if state["listening"] == true {
            assert_eq!(state["error"], "");
        } else {
            assert!(
                matches!(state["error"].as_str(), Some("STARTING" | "EADDRINUSE")),
                "unexpected default listener status: {state}"
            );
        }
    }
    Ok(())
}

#[test]
fn status_tracks_port_ownership_and_the_desktop_session() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = occupied.local_addr()?.port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_fingerbox-host"))
        .env("FINGERBOX_DATA_DIR", root.path())
        .env("FINGERBOX_RESOURCES_DIR", root.path())
        .env("FINGERBOX_LOCAL_API_PORT", port.to_string())
        .env_remove("FINGERBOX_BACKEND_URL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut wait_status = |expected: &str, signed_in: bool| -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            writeln!(
                input,
                "{}",
                json!({"id":"probe","method":"getLocalApiStatus","logged_in":signed_in})
            )?;
            let mut line = String::new();
            output.read_line(&mut line)?;
            let reply: Value = serde_json::from_str(&line)?;
            let state = &reply["result"];
            assert_eq!(state["port"], port);
            if state["error"] == expected {
                assert_eq!(state["listening"], expected.is_empty());
                return Ok(());
            }
            assert!(Instant::now() < deadline, "listener state: {state}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait_status("EADDRINUSE", false)?;
    drop(occupied);
    wait_status("", true)?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()?;
    let url = format!("http://127.0.0.1:{port}/status");
    for route in ["status", "health"] {
        let status: Value = client
            .get(format!("http://127.0.0.1:{port}/{route}"))
            .send()?
            .error_for_status()?
            .json()?;
        assert_eq!(status["success"], true);
        let data = &status["data"];
        assert_eq!(data["service"], "fingerbox-desktop-local-api");
        assert_eq!(data["compatible"], "bitbrowser");
        assert_eq!(data["loggedIn"], true);
        assert_eq!(data["openedCount"], 0);
        assert_eq!(data["port"], port);
        let capabilities = data["capabilities"]
            .as_array()
            .expect("route capability list");
        for expected in [
            "health",
            "status",
            "browser/list",
            "browser/open",
            "browser/close",
            "browser/stop-opening",
            "group/detail",
            "recycle/list",
        ] {
            assert!(
                capabilities
                    .iter()
                    .any(|value| value.as_str() == Some(expected)),
                "{expected}"
            );
        }
    }
    assert_eq!(
        client
            .get(&url)
            .header("Host", "example.invalid")
            .send()?
            .status(),
        403
    );
    assert_eq!(
        client
            .get(&url)
            .header("Origin", "https://example.invalid")
            .send()?
            .status(),
        403
    );
    wait_status("", false)?;
    let status: Value = client.get(&url).send()?.error_for_status()?.json()?;
    assert_eq!(status["data"]["loggedIn"], false);
    drop(input);
    assert!(child.wait()?.success());
    assert!(client.get(&url).send().is_err());
    Ok(())
}
