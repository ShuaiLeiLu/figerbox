use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    for var in [
        "FINGERBOX_VERSION_OVERRIDE",
        "FINGERBOX_UPDATE_MANIFEST_URL",
        "FINGERBOX_UPDATE_PUBLIC_KEY",
        "FINGERBOX_UPDATE_CHANNEL",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    println!("cargo:rerun-if-changed=../../build/icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon();
    }
}

fn embed_windows_icon() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon_path = manifest_dir.join("../../build/icon.ico");
    if !icon_path.is_file() {
        return;
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let rc_path = out_dir.join("fingerbox-icon.rc");
    let res_path = out_dir.join("fingerbox-icon.res");

    let icon_escaped = icon_path
        .canonicalize()
        .unwrap_or(icon_path)
        .display()
        .to_string()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    let rc_content = format!("1 ICON \"{icon_escaped}\"\n");
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let Some(rc_exe) = find_windows_rc() else {
        println!("cargo:warning=rc.exe not found; skipping Windows PE icon resource");
        return;
    };
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    if status.is_ok_and(|s| s.success()) && res_path.is_file() {
        println!("cargo:rustc-link-arg-bin=fingerbox={}", res_path.display());
    }
}

fn find_windows_rc() -> Option<PathBuf> {
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .is_ok()
    {
        return Some(PathBuf::from("rc.exe"));
    }
    let arch_dirs = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
        ["arm64", "x64", "x86"]
    } else {
        ["x64", "arm64", "x86"]
    };
    for root in [
        Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin"),
        Path::new(r"C:\Program Files\Windows Kits\10\bin"),
    ] {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver in versions {
            for arch in arch_dirs {
                let candidate = ver.join(arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}
