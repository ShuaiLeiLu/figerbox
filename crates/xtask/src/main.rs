//! Pure-Rust build, packaging, icon generation, Ed25519 signing, PE import audit,
//! and legacy SQLite migration tool for FingerBox.

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::Utc;
use ed25519_dalek::{
    pkcs8::{DecodePrivateKey, EncodePrivateKey, spki::der::pem::LineEnding},
    Signature, Signer, SigningKey, Verifier, VerifyingKey,
};
use flate2::{write::GzEncoder, Compression};
use goblin::pe::PE;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return Ok(());
    }
    match args[0].as_str() {
        "generate-icons" => cmd_generate_icons(&args[1..]),
        "sign-manifest" => cmd_sign_manifest(&args[1..]),
        "build-manifest" => cmd_build_manifest(&args[1..]),
        "release-notes" => cmd_release_notes(&args[1..]),
        "check-windows" => cmd_check_windows(&args[1..]),
        "migrate-legacy" => cmd_migrate_legacy(&args[1..]),
        "dist" => cmd_dist(&args[1..]),
        "verify-kernel" => cmd_verify_kernel(&args[1..]),
        _ => {
            print_usage();
            bail!("未知子命令: {}", args[0]);
        }
    }
}

fn print_usage() {
    eprintln!(
        "FingerBox xtask (100% Pure Rust)\n\
         Usage:\n\
         \tcargo run -p xtask -- generate-icons [--svg build/logo.svg]\n\
         \tcargo run -p xtask -- dist [--version X.Y.Z]\n\
         \tcargo run -p xtask -- sign-manifest --keygen | --sign | --verify\n\
         \tcargo run -p xtask -- build-manifest --inputs-dir <dir> --repo <owner/repo> --tag <vX.Y.Z> --out <path>\n\
         \tcargo run -p xtask -- release-notes --tag <vX.Y.Z> --assets-dir <dir> --output <path>\n\
         \tcargo run -p xtask -- check-windows <amd64|arm64> <exe-path>\n\
         \tcargo run -p xtask -- migrate-legacy <source.sqlite> <backup.sqlite>\n\
         \tcargo run -p xtask -- verify-kernel [--kernel <path>] [--offline|--online] [--proxy <url>] [--headless|--headed] [--out-dir <dir>] [--strict] [--json]"
    );
}

fn parse_flags(args: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(rest) = a.strip_prefix("--") {
            if let Some((k, v)) = rest.split_once('=') {
                out.insert(k.to_owned(), v.to_owned());
            } else if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                out.insert(rest.to_owned(), args[i + 1].clone());
                i += 1;
            } else {
                out.insert(rest.to_owned(), "1".to_owned());
            }
        }
        i += 1;
    }
    out
}

fn sha256_file(path: &Path) -> Result<(u64, String)> {
    let mut f = File::open(path).with_context(|| format!("打开文件失败: {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}

// ---------------------------------------------------------------------------
// 1. generate-icons: Rasterize build/logo.svg -> build/icon.png + build/icon.ico
// ---------------------------------------------------------------------------
fn render_svg_rgba(tree: &usvg::Tree, size: u32) -> Result<tiny_skia::Pixmap> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| anyhow!("无法分配 {size}x{size} 像素画布"))?;
    let src = tree.size();
    let sx = size as f32 / src.width();
    let sy = size as f32 / src.height();
    let transform = tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}

fn cmd_generate_icons(args: &[String]) -> Result<()> {
    let flags = parse_flags(args);
    let svg_path = PathBuf::from(flags.get("svg").map(String::as_str).unwrap_or("build/logo.svg"));
    let svg_bytes = fs::read(&svg_path)
        .with_context(|| format!("读取 SVG 失败: {}", svg_path.display()))?;
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(&svg_bytes, &opt).context("解析 SVG 失败")?;

    // 512x512 crisp PNG for Linux/macOS/GPUI
    let png_512 = render_svg_rgba(&tree, 512)?;
    let png_path = Path::new("build/icon.png");
    png_512.save_png(png_path).context("写入 build/icon.png 失败")?;

    // Multi-resolution Windows ICO (16, 32, 48, 64, 128, 256)
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &sz in &[16u32, 32, 48, 64, 128, 256] {
        let pm = render_svg_rgba(&tree, sz)?;
        // Un-premultiply alpha for ICO RGBA
        let mut rgba = Vec::with_capacity((sz * sz * 4) as usize);
        for px in pm.pixels() {
            let c = px.demultiply();
            rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        let image = ico::IconImage::from_rgba_data(sz, sz, rgba);
        icon_dir.add_entry(ico::IconDirEntry::encode(&image)?);
    }
    let ico_path = Path::new("build/icon.ico");
    let mut ico_file = File::create(ico_path).context("创建 build/icon.ico 失败")?;
    icon_dir.write(&mut ico_file).context("写入 build/icon.ico 失败")?;

    println!(
        "Generated icons from {} -> {} (512x512) & {} (16..256)",
        svg_path.display(),
        png_path.display(),
        ico_path.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. sign-manifest: Ed25519 keygen / sign / verify
// ---------------------------------------------------------------------------
fn cmd_sign_manifest(args: &[String]) -> Result<()> {
    let flags = parse_flags(args);
    if flags.contains_key("keygen") {
        let mut rng = rand::rngs::OsRng;
        let signing = SigningKey::generate(&mut rng);
        let pub_hex = hex::encode(signing.verifying_key().to_bytes());
        let pem = signing
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|e| anyhow!("导出 PKCS8 PEM 失败: {e}"))?
            .to_string();
        let out_json = serde_json::to_string_pretty(&json!({
            "publicKeyHex": pub_hex,
            "privateKeyPem": pem,
        }))? + "\n";
        if let Some(out) = flags.get("out") {
            if let Some(parent) = Path::new(out).parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(out, out_json)?;
        } else {
            print!("{out_json}");
        }
        return Ok(());
    }

    if flags.contains_key("sign") {
        let manifest_path = flags
            .get("manifest")
            .ok_or_else(|| anyhow!("缺少 --manifest 参数"))?;
        let key_path = flags.get("key").ok_or_else(|| anyhow!("缺少 --key 参数"))?;
        let payload = fs::read(manifest_path)?;
        let _: Value = serde_json::from_slice(&payload).context("更新清单 JSON 格式无效")?;
        let pem = fs::read_to_string(key_path)?;
        let signing = SigningKey::from_pkcs8_pem(pem.trim())
            .map_err(|e| anyhow!("解析 Ed25519 私钥 PEM 失败: {e}"))?;
        let sig: Signature = signing.sign(&payload);
        let envelope = json!({
            "payload": B64.encode(&payload),
            "signature": B64.encode(sig.to_bytes()),
            "keyId": flags.get("key-id").map(String::as_str).unwrap_or("fingerbox-release"),
        });
        let out_json = serde_json::to_string_pretty(&envelope)? + "\n";
        if let Some(out) = flags.get("out") {
            fs::write(out, out_json)?;
        } else {
            print!("{out_json}");
        }
        return Ok(());
    }

    if flags.contains_key("verify") {
        let env_path = flags
            .get("envelope")
            .ok_or_else(|| anyhow!("缺少 --envelope 参数"))?;
        let pub_hex = flags
            .get("pubkey")
            .ok_or_else(|| anyhow!("缺少 --pubkey 参数"))?;
        let env_val: Value = serde_json::from_slice(&fs::read(env_path)?)?;
        let payload = B64.decode(env_val["payload"].as_str().unwrap_or(""))?;
        let sig_bytes = B64.decode(env_val["signature"].as_str().unwrap_or(""))?;
        let raw_pub = hex::decode(pub_hex.trim())?;
        let pub_arr: [u8; 32] = raw_pub
            .try_into()
            .map_err(|_| anyhow!("Ed25519 公钥长度必须为 32 字节"))?;
        let sig_arr: [u8; 64] = sig_bytes
            .try_into()
            .map_err(|_| anyhow!("Ed25519 签名长度必须为 64 字节"))?;
        let vk = VerifyingKey::from_bytes(&pub_arr)?;
        let sig = Signature::from_bytes(&sig_arr);
        vk.verify(&payload, &sig)
            .map_err(|_| anyhow!("Ed25519 签名校验失败"))?;
        let parsed: Value = serde_json::from_slice(&payload)?;
        println!("VERIFIED: {}", parsed["version"].as_str().unwrap_or("unknown"));
        return Ok(());
    }

    bail!("请指定 --keygen、--sign 或 --verify");
}

// ---------------------------------------------------------------------------
// 3. build-manifest: Aggregate installer.json files into update-manifest.raw.json
// ---------------------------------------------------------------------------
#[derive(Serialize, Deserialize)]
struct UpdateArtifact {
    platform: String,
    arch: String,
    kind: String,
    file: String,
    url: String,
    bytes: u64,
    sha256: String,
}

fn walk_installer_manifests(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_installer_manifests(&path, out)?;
        } else if path.file_name().and_then(|n| n.to_str()) == Some("installer.json") {
            out.push(path);
        }
    }
    Ok(())
}

fn cmd_build_manifest(args: &[String]) -> Result<()> {
    let flags = parse_flags(args);
    let inputs_dir = PathBuf::from(
        flags
            .get("inputs-dir")
            .ok_or_else(|| anyhow!("缺少 --inputs-dir"))?,
    );
    let repo = flags
        .get("repo")
        .map(String::as_str)
        .unwrap_or("ShuaiLeiLu/figerbox")
        .trim();
    let tag = flags
        .get("tag")
        .ok_or_else(|| anyhow!("缺少 --tag"))?
        .trim();
    let version = flags
        .get("version")
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| tag.trim_start_matches('v').to_owned());
    let channel = flags
        .get("channel")
        .map(String::as_str)
        .unwrap_or("stable")
        .trim();
    let notes = if let Some(nf) = flags.get("notes-file") {
        fs::read_to_string(nf)?.trim().to_owned()
    } else {
        flags
            .get("notes")
            .cloned()
            .unwrap_or_else(|| format!("FingerBox v{version}"))
    };
    let out_path = PathBuf::from(
        flags
            .get("out")
            .map(String::as_str)
            .unwrap_or("manifest.raw.json"),
    );

    let mut manifests = Vec::new();
    walk_installer_manifests(&inputs_dir, &mut manifests)?;
    if manifests.is_empty() {
        bail!("未在 {} 找到任何 installer.json", inputs_dir.display());
    }

    let mut seen = HashSet::new();
    let mut artifacts: Vec<UpdateArtifact> = Vec::new();

    for mf in manifests {
        let data: Value = serde_json::from_slice(&fs::read(&mf)?)?;
        let platform = data["platform"].as_str().unwrap_or("").trim().to_owned();
        let arch = match data["architecture"].as_str().unwrap_or("").trim() {
            "x64" | "amd64" => "amd64".to_owned(),
            "arm64" => "arm64".to_owned(),
            other => bail!("不支持的架构 {other} ({})", mf.display()),
        };
        let default_kind = match platform.as_str() {
            "windows" => "zip",
            "darwin" => "dmg",
            "linux" => "tar.gz",
            other => bail!("不支持的平台 {other} ({})", mf.display()),
        };
        let kind = data["kind"]
            .as_str()
            .unwrap_or(default_kind)
            .trim()
            .to_owned();

        let mut push_one = |k: &str, meta: &Value| -> Result<()> {
            let key = format!("{platform}/{arch}/{k}");
            if !seen.insert(key.clone()) {
                bail!("重复产物条目: {key}");
            }
            let file = meta["file"].as_str().unwrap_or("").trim().to_owned();
            let bytes = meta["bytes"].as_u64().unwrap_or(0);
            let sha256 = meta["sha256"].as_str().unwrap_or("").trim().to_ascii_lowercase();
            if file.is_empty() || bytes == 0 || sha256.len() != 64 {
                bail!("无效的产物元数据 ({})", mf.display());
            }
            artifacts.push(UpdateArtifact {
                platform: platform.clone(),
                arch: arch.clone(),
                kind: k.to_owned(),
                url: format!("https://github.com/{repo}/releases/download/{tag}/{file}"),
                file,
                bytes,
                sha256,
            });
            Ok(())
        };

        if platform == "linux" && data.get("deb").is_some_and(Value::is_object) {
            push_one("deb", &data["deb"])?;
        }
        if platform == "windows" && data.get("nsis").is_some_and(Value::is_object) {
            push_one("nsis", &data["nsis"])?;
        }
        if platform == "darwin" && data.get("dmg").is_some_and(Value::is_object) {
            push_one("dmg", &data["dmg"])?;
        }
        push_one(&kind, &data)?;
    }

    let kind_priority = |k: &str| -> u8 {
        match k {
            "deb" | "nsis" | "dmg" => 0,
            "tar.gz" => 1,
            _ => 2,
        }
    };
    artifacts.sort_by(|a, b| {
        (&a.platform, &a.arch, kind_priority(&a.kind), &a.kind).cmp(&(
            &b.platform,
            &b.arch,
            kind_priority(&b.kind),
            &b.kind,
        ))
    });

    let manifest = json!({
        "version": version,
        "channel": channel,
        "publishedAt": Utc::now().to_rfc3339(),
        "notes": notes,
        "artifacts": artifacts,
    });
    if let Some(p) = out_path.parent() {
        fs::create_dir_all(p)?;
    }
    fs::write(&out_path, serde_json::to_string_pretty(&manifest)? + "\n")?;
    println!(
        "Generated update manifest v{version} ({} artifacts) -> {}",
        artifacts.len(),
        out_path.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. release-notes: Generate Chinese GitHub Release Markdown
// ---------------------------------------------------------------------------
fn run_git(args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn cmd_release_notes(args: &[String]) -> Result<()> {
    let flags = parse_flags(args);
    let tag = flags.get("tag").map(String::as_str).unwrap_or("v1.0.0");
    let chromium = flags
        .get("chromium")
        .map(String::as_str)
        .unwrap_or("148.0.7778.215");
    let assets_dir = PathBuf::from(flags.get("assets-dir").map(String::as_str).unwrap_or("."));
    let output_path = PathBuf::from(
        flags
            .get("output")
            .map(String::as_str)
            .unwrap_or("release-notes.md"),
    );
    let sha = run_git(&["rev-parse", "--short", "HEAD"]);
    let date = Utc::now().format("%Y-%m-%d").to_string();

    let mut md = String::new();
    md.push_str(&format!("# FingerBox {tag}\n\n"));
    md.push_str(&format!(
        "> **发布日期**：{date} ｜ **架构**：100% Pure Rust (GPUI) ｜ **指纹内核**：`Chromium {chromium}` ｜ **提交**：`{sha}`\n\n"
    ));

    if assets_dir.is_dir() {
        let mut files: Vec<(String, u64)> = fs::read_dir(&assets_dir)?
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                if meta.is_file() {
                    Some((e.file_name().to_string_lossy().into_owned(), meta.len()))
                } else {
                    None
                }
            })
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        if !files.is_empty() {
            md.push_str("## 📦 全平台纯 Rust 客户端产物\n\n| 文件名 | 大小 |\n| :--- | ---: |\n");
            for (name, sz) in files {
                md.push_str(&format!("| `{name}` | {} |\n", format_size(sz)));
            }
            md.push('\n');
        }
    }

    fs::write(&output_path, &md)?;
    println!("Generated release notes -> {}", output_path.display());
    Ok(())
}

// ---------------------------------------------------------------------------
// 5. check-windows: PE architecture & static CRT import check (replaces Go tool)
// ---------------------------------------------------------------------------
fn cmd_check_windows(args: &[String]) -> Result<()> {
    if args.len() != 2 {
        bail!("用法: check-windows <amd64|arm64> <exe-path>");
    }
    let arch = &args[0];
    let file = Path::new(&args[1]);
    let bytes = fs::read(file).with_context(|| format!("读取 PE 文件失败: {}", file.display()))?;
    let pe = PE::parse(&bytes).context("解析 PE 头失败")?;
    let expected_machine = match arch.as_str() {
        "amd64" => goblin::pe::header::COFF_MACHINE_X86_64,
        "arm64" => goblin::pe::header::COFF_MACHINE_ARM64,
        _ => bail!("不支持的架构: {arch}"),
    };
    if pe.header.coff_header.machine != expected_machine {
        bail!(
            "PE 架构不匹配：期望 {arch} ({expected_machine:#x})，实际 {:#x}",
            pe.header.coff_header.machine
        );
    }
    if file
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("fingerbox.exe"))
    {
        let subsystem = pe
            .header
            .optional_header
            .map(|h| h.windows_fields.subsystem)
            .unwrap_or(0);
        if subsystem != goblin::pe::subsystem::IMAGE_SUBSYSTEM_WINDOWS_GUI {
            bail!(
                "{} 的 PE Subsystem 不是 WINDOWS_GUI (2)，而是 {subsystem}，启动时会弹出黑色控制台窗口！请检查 #![windows_subsystem = \"windows\"]",
                file.display()
            );
        }
    }
    if pe.libraries.is_empty() {
        bail!("PE 导入表为空: {}", file.display());
    }
    for dll in &pe.libraries {
        let lower = dll.to_ascii_lowercase();
        let forbidden = ["vcruntime", "msvcp", "msvcr", "concrt", "vcomp"]
            .iter()
            .any(|prefix| lower.starts_with(prefix) && lower.ends_with(".dll"));
        if forbidden {
            bail!(
                "{} 动态依赖了 {dll}，请使用 +crt-static 重新编译",
                file.display()
            );
        }
    }
    println!(
        "{} ({arch}): verified PE architecture and zero VC++ redistributable imports",
        file.display()
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 6. migrate-legacy: SQLite -> PostgreSQL COPY exporter (replaces Python script)
// ---------------------------------------------------------------------------
fn pg_ident(name: &str) -> Result<String> {
    let valid = !name.is_empty()
        && name.bytes().enumerate().all(|(i, b)| {
            if i == 0 {
                b.is_ascii_lowercase() || b == b'_'
            } else {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
            }
        });
    if !valid {
        bail!("非法的数据库标识符: {name}");
    }
    Ok(format!("\"{name}\""))
}

fn pg_copy_value(v: rusqlite::types::ValueRef<'_>) -> Result<String> {
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Null => Ok("\\N".to_owned()),
        ValueRef::Integer(i) => Ok(i.to_string()),
        ValueRef::Real(f) => Ok(f.to_string()),
        ValueRef::Text(bytes) => {
            let s = std::str::from_utf8(bytes)?;
            if s.contains('\0') {
                bail!("旧数据库文本包含不支持的 NUL 字节");
            }
            Ok(s.replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\n', "\\n")
                .replace('\r', "\\r"))
        }
        ValueRef::Blob(_) => bail!("旧数据库包含不支持的 BLOB 字段"),
    }
}

fn cmd_migrate_legacy(args: &[String]) -> Result<()> {
    if args.len() != 2 {
        bail!("用法: migrate-legacy <source.sqlite> <backup.sqlite>");
    }
    let src = rusqlite::Connection::open_with_flags(
        &args[0],
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut dst = rusqlite::Connection::open(&args[1])?;
    {
        let backup = rusqlite::backup::Backup::new(&src, &mut dst)?;
        backup.run_to_completion(100, std::time::Duration::from_millis(10), None)?;
    }
    let integrity: String = dst.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        bail!("旧数据库完整性校验失败: {integrity}");
    }

    let stdout = io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "BEGIN; SET LOCAL ROLE fingerbox;")?;

    let mut stmt = dst.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND substr(name, 1, 7) != 'sqlite_' ORDER BY name",
    )?;
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;

    let mut total = 0i64;
    for name in &tables {
        let table = pg_ident(name)?;
        let count: i64 = dst.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        writeln!(
            out,
            "DO $$ BEGIN IF (SELECT COUNT(*) FROM {table}) <> 0 THEN RAISE EXCEPTION 'Unexpected row count in {table}'; END IF; END $$;"
        )?;
        if count == 0 {
            continue;
        }
        let mut q = dst.prepare(&format!("SELECT * FROM {table}"))?;
        let cols: Vec<String> = q
            .column_names()
            .into_iter()
            .map(pg_ident)
            .collect::<Result<_>>()?;
        writeln!(out, "COPY {table} ({}) FROM STDIN;", cols.join(", "))?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let mut fields = Vec::with_capacity(cols.len());
            for idx in 0..cols.len() {
                fields.push(pg_copy_value(row.get_ref(idx)?)?);
            }
            writeln!(out, "{}", fields.join("\t"))?;
        }
        writeln!(out, "\\.")?;
        writeln!(
            out,
            "DO $$ BEGIN IF (SELECT COUNT(*) FROM {table}) <> {count} THEN RAISE EXCEPTION 'Unexpected row count in {table}'; END IF; END $$;"
        )?;
        if matches!(name.as_str(), "open_logs" | "operation_logs" | "rpa_logs") {
            writeln!(
                out,
                "SELECT setval(pg_get_serial_sequence('{name}', 'id'), (SELECT MAX(id) FROM {table}));"
            )?;
        }
        total += count;
    }
    writeln!(out, "COMMIT;")?;
    eprintln!("Migrated {total} rows across {} tables.", tables.len());
    Ok(())
}

// ---------------------------------------------------------------------------
// 7. dist: Build & package pure-Rust FingerBox GPUI desktop release
// ---------------------------------------------------------------------------
fn cmd_dist(args: &[String]) -> Result<()> {
    let flags = parse_flags(args);
    let version = flags
        .get("version")
        .cloned()
        .or_else(|| env::var("FINGERBOX_VERSION_OVERRIDE").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "1.0.0".to_owned());

    let platform = match env::consts::OS {
        "windows" => "windows",
        "macos" => "darwin",
        "linux" => "linux",
        other => bail!("不支持的平台: {other}"),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => bail!("不支持的架构: {other}"),
    };

    // 1. Ensure crisp icons exist
    cmd_generate_icons(&[])?;

    // 2. Build pure-Rust desktop-app and fingerbox-host binaries (baking version into binary)
    let status = Command::new("cargo")
        .env("FINGERBOX_VERSION_OVERRIDE", &version)
        .args(["build", "--release", "-p", "fingerbox-desktop", "-p", "fingerbox-host"])
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()?;
    if !status.success() {
        bail!("cargo build --release 失败");
    }

    let out_dir = PathBuf::from(format!("release/{platform}-{arch}"));
    let stage_dir = out_dir.join(format!("fingerbox-{version}-{platform}-{arch}"));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(stage_dir.join("bin"))?;

    let exe_ext = if platform == "windows" { ".exe" } else { "" };
    let app_bin = PathBuf::from(format!("target/release/fingerbox{exe_ext}"));
    let host_bin = PathBuf::from(format!("target/release/fingerbox-host{exe_ext}"));
    fs::copy(&app_bin, stage_dir.join(format!("fingerbox{exe_ext}")))?;
    fs::copy(&host_bin, stage_dir.join("bin").join(format!("fingerbox-host{exe_ext}")))?;
    fs::copy("config/production.json", stage_dir.join("production.json"))?;
    fs::copy("build/icon.png", stage_dir.join("icon.png"))?;
    if platform == "windows" && Path::new("build/icon.ico").is_file() {
        fs::copy("build/icon.ico", stage_dir.join("icon.ico"))?;
    }

    // Package portable tar.gz archive
    let archive_name = format!("fingerbox-{version}-{platform}-{arch}.tar.gz");
    let archive_path = out_dir.join(&archive_name);
    {
        let tar_gz = File::create(&archive_path)?;
        let enc = GzEncoder::new(tar_gz, Compression::default());
        let mut tar = tar::Builder::new(enc);
        tar.append_dir_all(format!("fingerbox-{version}-{platform}-{arch}"), &stage_dir)?;
        tar.finish()?;
    }

    let (bytes, sha256) = sha256_file(&archive_path)?;
    let mut installer_json = json!({
        "version": version,
        "platform": platform,
        "architecture": arch,
        "kind": "tar.gz",
        "file": archive_name,
        "bytes": bytes,
        "sha256": sha256,
    });

    // Native platform installers compatible with v1.0.48+ in-app updaters across all OSes:
    // - Linux:   .deb (/opt/fingerbox + Ubuntu 24.04 AppArmor userns profile)
    // - Windows: NSIS .exe (supports silent `/S /D=<installDir>` upgrade from v1.0.53/54+)
    // - macOS:   .dmg with FingerBox.app bundle
    if platform == "linux" {
        let deb_meta = package_linux_deb(&stage_dir, &out_dir, &version, arch)?;
        installer_json["deb"] = deb_meta;
    } else if platform == "windows" {
        let nsis_meta = package_windows_nsis(&stage_dir, &out_dir, &version, arch)?;
        installer_json["nsis"] = nsis_meta;
    } else if platform == "darwin" {
        let dmg_meta = package_macos_dmg(&stage_dir, &out_dir, &version, arch)?;
        installer_json["dmg"] = dmg_meta;
    }

    fs::write(
        out_dir.join("installer.json"),
        serde_json::to_string_pretty(&installer_json)? + "\n",
    )?;
    println!(
        "Packaged pure-Rust release -> {} ({} bytes, sha256={sha256})",
        archive_path.display(),
        bytes
    );
    Ok(())
}

fn build_linux_apparmor_profile() -> &'static str {
    "# Allow FingerBox managed Chromium kernels to use unprivileged user\n\
     # namespaces under Ubuntu 23.10+ AppArmor restrictions.\n\
     \n\
     abi <abi/4.0>,\n\
     include <tunables/global>\n\
     \n\
     profile fingerbox-chrome /{home/*/.config/FingerBox,root/.config/FingerBox,opt/fingerbox}/**/{chrome,chromium,chrome-wrapper} flags=(unconfined) {\n\
     \x20 userns,\n\
     \n\
     \x20 include if exists <local/fingerbox-chrome>\n\
     }\n"
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size_bytes(&p);
            } else if let Ok(meta) = p.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

fn package_linux_deb(stage_dir: &Path, out_dir: &Path, version: &str, arch: &str) -> Result<Value> {
    let deb_arch = match arch {
        "amd64" | "x64" => "amd64",
        "arm64" | "aarch64" => "arm64",
        other => bail!("不支持的 Debian 架构: {other}"),
    };
    let deb_root = out_dir.join(format!(".deb-stage-{version}-{deb_arch}"));
    let _ = fs::remove_dir_all(&deb_root);

    let debian_dir = deb_root.join("DEBIAN");
    let opt_dir = deb_root.join("opt/fingerbox");
    let runtime_dir = opt_dir.join("runtime");
    let apps_dir = deb_root.join("usr/share/applications");
    let icon_dir = deb_root.join("usr/share/icons/hicolor/512x512/apps");
    let usr_bin_dir = deb_root.join("usr/bin");

    fs::create_dir_all(&debian_dir)?;
    fs::create_dir_all(&runtime_dir)?;
    fs::create_dir_all(&apps_dir)?;
    fs::create_dir_all(&icon_dir)?;
    fs::create_dir_all(&usr_bin_dir)?;

    copy_dir_all(stage_dir, &opt_dir)?;
    set_mode(&opt_dir.join("fingerbox"), 0o755)?;
    let host_bin = opt_dir.join("bin/fingerbox-host");
    if host_bin.is_file() {
        set_mode(&host_bin, 0o755)?;
    }

    let apparmor_path = runtime_dir.join("fingerbox-chrome.apparmor");
    fs::write(&apparmor_path, build_linux_apparmor_profile())?;
    set_mode(&apparmor_path, 0o644)?;

    let icon_src = stage_dir.join("icon.png");
    if icon_src.is_file() {
        fs::copy(&icon_src, icon_dir.join("fingerbox.png"))?;
        set_mode(&icon_dir.join("fingerbox.png"), 0o644)?;
    }

    let desktop_entry = "[Desktop Entry]\n\
        Type=Application\n\
        Name=FingerBox\n\
        Exec=/opt/fingerbox/fingerbox\n\
        Icon=fingerbox\n\
        Categories=Utility;\n\
        Terminal=false\n\
        StartupWMClass=fingerbox\n";
    let desktop_path = apps_dir.join("fingerbox.desktop");
    fs::write(&desktop_path, desktop_entry)?;
    set_mode(&desktop_path, 0o644)?;

    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink("/opt/fingerbox/fingerbox", usr_bin_dir.join("fingerbox"));
    }

    let installed_kb = (dir_size_bytes(&deb_root) / 1024).max(1);
    let clean_ver = version.trim().trim_start_matches('v');
    let control = format!(
        "Package: fingerbox\n\
         Version: {clean_ver}\n\
         Section: utils\n\
         Priority: optional\n\
         Architecture: {deb_arch}\n\
         Installed-Size: {installed_kb}\n\
         Maintainer: FingerBox\n\
         Depends: libc6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, xz-utils, libnss3, libgbm1, libasound2 | libasound2t64\n\
         Description: FingerBox\n\
         \x20 100% Pure Rust multi-profile anti-detect fingerprint browser.\n"
    );
    fs::write(debian_dir.join("control"), control)?;

    let postinst = "#!/bin/sh\n\
        set -e\n\
        if [ \"$1\" = \"configure\" ] && [ -e /etc/apparmor.d/abi/4.0 ] && [ -d /etc/apparmor.d ] && [ -f /opt/fingerbox/runtime/fingerbox-chrome.apparmor ]; then\n\
        \x20 install -m 0644 /opt/fingerbox/runtime/fingerbox-chrome.apparmor /etc/apparmor.d/fingerbox-chrome\n\
        \x20 if command -v apparmor_parser >/dev/null 2>&1 && [ -d /sys/kernel/security/apparmor ]; then\n\
        \x20   apparmor_parser -r -T -W /etc/apparmor.d/fingerbox-chrome || true\n\
        \x20 fi\n\
        fi\n";
    let postinst_path = debian_dir.join("postinst");
    fs::write(&postinst_path, postinst)?;
    set_mode(&postinst_path, 0o755)?;

    let postrm = "#!/bin/sh\n\
        set -e\n\
        if [ \"$1\" = \"remove\" ] || [ \"$1\" = \"purge\" ]; then\n\
        \x20 if [ -f /etc/apparmor.d/fingerbox-chrome ]; then\n\
        \x20   if command -v apparmor_parser >/dev/null 2>&1 && [ -d /sys/kernel/security/apparmor ]; then\n\
        \x20     apparmor_parser -R /etc/apparmor.d/fingerbox-chrome || true\n\
        \x20   fi\n\
        \x20   rm -f /etc/apparmor.d/fingerbox-chrome\n\
        \x20 fi\n\
        fi\n";
    let postrm_path = debian_dir.join("postrm");
    fs::write(&postrm_path, postrm)?;
    set_mode(&postrm_path, 0o755)?;

    let deb_name = format!("fingerbox-{clean_ver}-linux-{deb_arch}.deb");
    let deb_path = out_dir.join(&deb_name);
    let status = Command::new("dpkg-deb")
        .args(["--root-owner-group", "-b"])
        .arg(&deb_root)
        .arg(&deb_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("执行 dpkg-deb 打包 Linux .deb 失败")?;
    let _ = fs::remove_dir_all(&deb_root);
    if !status.success() {
        bail!("dpkg-deb 打包失败 (exit={:?})", status.code());
    }

    let (deb_bytes, deb_sha256) = sha256_file(&deb_path)?;
    println!(
        "Packaged Linux Debian installer -> {} ({} bytes, sha256={deb_sha256})",
        deb_path.display(),
        deb_bytes
    );
    Ok(json!({
        "file": deb_name,
        "bytes": deb_bytes,
        "sha256": deb_sha256,
    }))
}

fn abs_plain_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(env::current_dir()?.join(path))
    }
}

fn build_windows_nsis_script(
    version: &str,
    out_exe: &Path,
    stage_dir: &Path,
    icon_ico: Option<&Path>,
) -> String {
    let clean_ver = version.trim().trim_start_matches('v');
    let out_str = out_exe.display().to_string().replace('/', "\\");
    let stage_str = stage_dir.display().to_string().replace('/', "\\");
    let icon_line = icon_ico
        .map(|p| {
            let s = p.display().to_string().replace('/', "\\");
            format!("Icon \"{s}\"\nUninstallIcon \"{s}\"\n")
        })
        .unwrap_or_default();
    format!(
        "Unicode true\n\
         !define APP_NAME \"FingerBox\"\n\
         !define APP_VERSION \"{clean_ver}\"\n\
         Name \"${{APP_NAME}} ${{APP_VERSION}}\"\n\
         OutFile \"{out_str}\"\n\
         InstallDir \"$LOCALAPPDATA\\Programs\\FingerBox\"\n\
         InstallDirRegKey HKCU \"Software\\FingerBox\" \"InstallDir\"\n\
         RequestExecutionLevel user\n\
         SetCompressor /SOLID lzma\n\
         {icon_line}\n\
         Page directory\n\
         Page instfiles\n\
         UninstPage uninstConfirm\n\
         UninstPage instfiles\n\
         \n\
         Section \"Install\"\n\
         \x20 SetOverwrite on\n\
         \x20 SetOutPath \"$INSTDIR\"\n\
         \x20 File /r \"{stage_str}\\*.*\"\n\
         \x20 WriteRegStr HKCU \"Software\\FingerBox\" \"InstallDir\" \"$INSTDIR\"\n\
         \x20 WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\" \"DisplayName\" \"FingerBox\"\n\
         \x20 WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\" \"DisplayVersion\" \"${{APP_VERSION}}\"\n\
         \x20 WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\" \"InstallLocation\" \"$INSTDIR\"\n\
         \x20 WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\" \"UninstallString\" \"$\\\"$INSTDIR\\Uninstall.exe$\\\"\"\n\
         \x20 WriteRegStr HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\" \"DisplayIcon\" \"$INSTDIR\\icon.ico\"\n\
         \x20 WriteUninstaller \"$INSTDIR\\Uninstall.exe\"\n\
         \x20 CreateDirectory \"$SMPROGRAMS\\FingerBox\"\n\
         \x20 CreateShortcut \"$SMPROGRAMS\\FingerBox\\FingerBox.lnk\" \"$INSTDIR\\fingerbox.exe\" \"\" \"$INSTDIR\\icon.ico\"\n\
         \x20 CreateShortcut \"$DESKTOP\\FingerBox.lnk\" \"$INSTDIR\\fingerbox.exe\" \"\" \"$INSTDIR\\icon.ico\"\n\
         SectionEnd\n\
         \n\
         Section \"Uninstall\"\n\
         \x20 Delete \"$DESKTOP\\FingerBox.lnk\"\n\
         \x20 Delete \"$SMPROGRAMS\\FingerBox\\FingerBox.lnk\"\n\
         \x20 RMDir \"$SMPROGRAMS\\FingerBox\"\n\
         \x20 Delete \"$INSTDIR\\fingerbox.exe\"\n\
         \x20 Delete \"$INSTDIR\\production.json\"\n\
         \x20 Delete \"$INSTDIR\\icon.ico\"\n\
         \x20 Delete \"$INSTDIR\\Uninstall.exe\"\n\
         \x20 RMDir /r \"$INSTDIR\\bin\"\n\
         \x20 RMDir \"$INSTDIR\"\n\
         \x20 DeleteRegKey HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FingerBox\"\n\
         \x20 DeleteRegKey HKCU \"Software\\FingerBox\"\n\
         SectionEnd\n"
    )
}

fn find_makensis() -> PathBuf {
    for candidate in [
        "makensis",
        r"C:\Program Files (x86)\NSIS\makensis.exe",
        r"C:\Program Files\NSIS\makensis.exe",
    ] {
        let p = PathBuf::from(candidate);
        if candidate == "makensis" {
            if Command::new(&p).arg("/VERSION").output().is_ok_and(|o| o.status.success()) {
                return p;
            }
        } else if p.is_file() {
            return p;
        }
    }
    PathBuf::from("makensis")
}

fn package_windows_nsis(stage_dir: &Path, out_dir: &Path, version: &str, arch: &str) -> Result<Value> {
    let clean_ver = version.trim().trim_start_matches('v');
    let exe_name = format!("fingerbox-setup-{clean_ver}-{arch}.exe");
    let exe_path = abs_plain_path(&out_dir.join(&exe_name))?;
    let abs_stage = abs_plain_path(stage_dir)?;
    let icon_ico = abs_stage.join("icon.ico");
    let nsi_path = abs_plain_path(&out_dir.join(format!(".fingerbox-{clean_ver}-{arch}.nsi")))?;
    let script = build_windows_nsis_script(
        clean_ver,
        &exe_path,
        &abs_stage,
        icon_ico.is_file().then_some(icon_ico.as_path()),
    );
    fs::write(&nsi_path, script)?;

    let makensis = find_makensis();
    let status = Command::new(&makensis)
        .arg(&nsi_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("执行 makensis ({}) 打包 Windows NSIS 安装包失败", makensis.display()))?;
    let _ = fs::remove_file(&nsi_path);
    if !status.success() {
        bail!("makensis 打包失败 (exit={:?})", status.code());
    }

    let (bytes, sha256) = sha256_file(&exe_path)?;
    println!(
        "Packaged Windows NSIS installer -> {} ({} bytes, sha256={sha256})",
        exe_path.display(),
        bytes
    );
    Ok(json!({
        "file": exe_name,
        "bytes": bytes,
        "sha256": sha256,
    }))
}

fn package_macos_dmg(stage_dir: &Path, out_dir: &Path, version: &str, arch: &str) -> Result<Value> {
    let clean_ver = version.trim().trim_start_matches('v');
    let dmg_stage = out_dir.join(format!(".dmg-stage-{clean_ver}-{arch}"));
    let _ = fs::remove_dir_all(&dmg_stage);
    let app_dir = dmg_stage.join("FingerBox.app");
    let macos_dir = app_dir.join("Contents/MacOS");
    let res_dir = app_dir.join("Contents/Resources");
    fs::create_dir_all(&macos_dir)?;
    fs::create_dir_all(res_dir.join("bin"))?;

    fs::copy(stage_dir.join("fingerbox"), macos_dir.join("fingerbox"))?;
    set_mode(&macos_dir.join("fingerbox"), 0o755)?;
    let host_src = stage_dir.join("bin/fingerbox-host");
    if host_src.is_file() {
        fs::copy(&host_src, res_dir.join("bin/fingerbox-host"))?;
        set_mode(&res_dir.join("bin/fingerbox-host"), 0o755)?;
    }
    if stage_dir.join("production.json").is_file() {
        fs::copy(stage_dir.join("production.json"), res_dir.join("production.json"))?;
    }
    if stage_dir.join("icon.png").is_file() {
        fs::copy(stage_dir.join("icon.png"), res_dir.join("icon.png"))?;
    }
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>CFBundleExecutable</key><string>fingerbox</string>\n\
           <key>CFBundleIdentifier</key><string>com.fingerbox.browser</string>\n\
           <key>CFBundleName</key><string>FingerBox</string>\n\
           <key>CFBundleDisplayName</key><string>FingerBox</string>\n\
           <key>CFBundlePackageType</key><string>APPL</string>\n\
           <key>CFBundleShortVersionString</key><string>{clean_ver}</string>\n\
           <key>CFBundleVersion</key><string>{clean_ver}</string>\n\
           <key>LSMinimumSystemVersion</key><string>12.0</string>\n\
           <key>NSHighResolutionCapable</key><true/>\n\
         </dict>\n\
         </plist>\n"
    );
    fs::write(app_dir.join("Contents/Info.plist"), plist)?;

    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink("/Applications", dmg_stage.join("Applications"));
    }

    let dmg_name = format!("fingerbox-{clean_ver}-{arch}.dmg");
    let dmg_path = out_dir.join(&dmg_name);
    let _ = fs::remove_file(&dmg_path);
    let status = Command::new("hdiutil")
        .args(["create", "-volname", "FingerBox", "-srcfolder"])
        .arg(&dmg_stage)
        .args(["-ov", "-format", "UDZO"])
        .arg(&dmg_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("执行 hdiutil 打包 macOS .dmg 失败")?;
    let _ = fs::remove_dir_all(&dmg_stage);
    if !status.success() {
        bail!("hdiutil 打包 .dmg 失败 (exit={:?})", status.code());
    }

    let (bytes, sha256) = sha256_file(&dmg_path)?;
    println!(
        "Packaged macOS DMG installer -> {} ({} bytes, sha256={sha256})",
        dmg_path.display(),
        bytes
    );
    Ok(json!({
        "file": dmg_name,
        "bytes": bytes,
        "sha256": sha256,
    }))
}

// ---------------------------------------------------------------------------
// 8. verify-kernel: Pure-Rust real-browser fingerprint, stealth & security audit
// ---------------------------------------------------------------------------
fn cmd_verify_kernel(args: &[String]) -> Result<()> {
    let mut cmd = Command::new("cargo");
    cmd.args(["run", "-p", "fingerbox-host", "--bin", "fingerbox-host", "--", "--verify"]);
    cmd.args(args);
    let status = cmd
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("执行 fingerbox-host --verify 失败")?;
    if !status.success() {
        bail!("实机内核与风控验收未通过 (exit={:?})", status.code());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = env::temp_dir().join(format!(
            "fingerbox-xtask-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_flags_supports_space_equals_and_boolean_flags() {
        let args: Vec<String> = [
            "--version",
            "1.2.3",
            "--channel=beta",
            "--verify",
            "--out",
            "/tmp/out.json",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let parsed = parse_flags(&args);
        assert_eq!(parsed.get("version").map(String::as_str), Some("1.2.3"));
        assert_eq!(parsed.get("channel").map(String::as_str), Some("beta"));
        assert_eq!(parsed.get("verify").map(String::as_str), Some("1"));
        assert_eq!(parsed.get("out").map(String::as_str), Some("/tmp/out.json"));
    }

    #[test]
    fn ed25519_sign_and_verify_manifest_roundtrip_and_tamper_rejection() {
        let dir = scratch_dir("ed25519");
        let key_json = dir.join("keypair.json");
        cmd_sign_manifest(&[
            "--keygen".into(),
            "--out".into(),
            key_json.display().to_string(),
        ])
        .unwrap();

        let kp: Value = serde_json::from_slice(&fs::read(&key_json).unwrap()).unwrap();
        let pub_hex = kp["publicKeyHex"].as_str().unwrap().to_owned();
        let priv_pem = kp["privateKeyPem"].as_str().unwrap().to_owned();
        assert_eq!(pub_hex.len(), 64);

        let pem_path = dir.join("priv.pem");
        let manifest_path = dir.join("manifest.json");
        let env_path = dir.join("envelope.json");
        fs::write(&pem_path, priv_pem).unwrap();
        fs::write(
            &manifest_path,
            serde_json::to_vec(&json!({ "version": "2.0.0", "artifacts": [] })).unwrap(),
        )
        .unwrap();

        cmd_sign_manifest(&[
            "--sign".into(),
            "--manifest".into(),
            manifest_path.display().to_string(),
            "--key".into(),
            pem_path.display().to_string(),
            "--key-id".into(),
            "test-key".into(),
            "--out".into(),
            env_path.display().to_string(),
        ])
        .unwrap();

        // Valid verification succeeds
        cmd_sign_manifest(&[
            "--verify".into(),
            "--envelope".into(),
            env_path.display().to_string(),
            "--pubkey".into(),
            pub_hex.clone(),
        ])
        .unwrap();

        // Tampered payload must be rejected
        let mut tampered: Value = serde_json::from_slice(&fs::read(&env_path).unwrap()).unwrap();
        tampered["payload"] =
            json!(B64.encode(br#"{"version":"9.9.9","artifacts":[]}"#));
        let tampered_path = dir.join("tampered.json");
        fs::write(&tampered_path, serde_json::to_vec(&tampered).unwrap()).unwrap();
        assert!(cmd_sign_manifest(&[
            "--verify".into(),
            "--envelope".into(),
            tampered_path.display().to_string(),
            "--pubkey".into(),
            pub_hex,
        ])
        .is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_manifest_aggregates_installers_and_computes_urls() {
        let dir = scratch_dir("manifest");
        let sub = dir.join("linux-amd64");
        fs::create_dir_all(&sub).unwrap();
        fs::write(
            sub.join("installer.json"),
            serde_json::to_vec(&json!({
                "version": "1.2.3",
                "platform": "linux",
                "architecture": "amd64",
                "kind": "tar.gz",
                "file": "fingerbox-1.2.3-linux-amd64.tar.gz",
                "bytes": 12345,
                "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "deb": {
                    "file": "fingerbox-1.2.3-linux-amd64.deb",
                    "bytes": 23456,
                    "sha256": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let out_path = dir.join("raw-manifest.json");
        cmd_build_manifest(&[
            "--inputs-dir".into(),
            dir.display().to_string(),
            "--repo".into(),
            "ShuaiLeiLu/figerbox".into(),
            "--tag".into(),
            "v1.2.3".into(),
            "--version".into(),
            "1.2.3".into(),
            "--channel".into(),
            "stable".into(),
            "--out".into(),
            out_path.display().to_string(),
        ])
        .unwrap();

        let manifest: Value = serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();
        assert_eq!(manifest["version"], "1.2.3");
        let artifacts = manifest["artifacts"].as_array().unwrap();
        assert_eq!(artifacts.len(), 2);
        assert_eq!(artifacts[0]["kind"], "deb");
        assert_eq!(
            artifacts[0]["url"],
            "https://github.com/ShuaiLeiLu/figerbox/releases/download/v1.2.3/fingerbox-1.2.3-linux-amd64.deb"
        );
        assert_eq!(artifacts[1]["kind"], "tar.gz");
        assert_eq!(
            artifacts[1]["url"],
            "https://github.com/ShuaiLeiLu/figerbox/releases/download/v1.2.3/fingerbox-1.2.3-linux-amd64.tar.gz"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn package_linux_deb_creates_valid_debian_package() {
        if Command::new("dpkg-deb").arg("--version").output().is_err() {
            return;
        }
        let dir = scratch_dir("deb");
        let stage = dir.join("stage");
        fs::create_dir_all(stage.join("bin")).unwrap();
        fs::write(stage.join("fingerbox"), b"#!/bin/sh\necho ok\n").unwrap();
        fs::write(stage.join("bin/fingerbox-host"), b"#!/bin/sh\necho host\n").unwrap();
        fs::write(stage.join("production.json"), b"{}").unwrap();
        fs::write(stage.join("icon.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let meta = package_linux_deb(&stage, &dir, "1.0.56", "arm64").unwrap();
        assert_eq!(meta["file"], "fingerbox-1.0.56-linux-arm64.deb");
        assert!(meta["bytes"].as_u64().unwrap() > 100);
        assert_eq!(meta["sha256"].as_str().unwrap().len(), 64);

        let deb_path = dir.join("fingerbox-1.0.56-linux-arm64.deb");
        let contents = Command::new("dpkg-deb")
            .args(["-c"])
            .arg(&deb_path)
            .output()
            .unwrap();
        assert!(contents.status.success());
        let listing = String::from_utf8_lossy(&contents.stdout);
        assert!(listing.contains("./opt/fingerbox/fingerbox"));
        assert!(listing.contains("./opt/fingerbox/bin/fingerbox-host"));
        assert!(listing.contains("./opt/fingerbox/runtime/fingerbox-chrome.apparmor"));
        assert!(listing.contains("./usr/share/applications/fingerbox.desktop"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_nsis_script_and_manifest_prioritize_native_installers() {
        let script = build_windows_nsis_script(
            "1.0.58",
            Path::new("C:/out/fingerbox-setup-1.0.58-amd64.exe"),
            Path::new("C:/stage"),
            Some(Path::new("C:/stage/icon.ico")),
        );
        assert!(script.contains("Unicode true"));
        assert!(script.contains("RequestExecutionLevel user"));
        assert!(script.contains("UninstPage uninstConfirm"));
        assert!(script.contains(r#"UninstallIcon "C:\stage\icon.ico""#));
        assert!(script.contains(r#"OutFile "C:\out\fingerbox-setup-1.0.58-amd64.exe""#));
        assert!(script.contains(r#"File /r "C:\stage\*.*""#));
        assert!(script.contains("fingerbox.exe"));

        let dir = scratch_dir("manifest-win");
        let win_dir = dir.join("windows-amd64");
        fs::create_dir_all(&win_dir).unwrap();
        fs::write(
            win_dir.join("installer.json"),
            serde_json::to_vec_pretty(&json!({
                "version": "1.0.58",
                "platform": "windows",
                "architecture": "amd64",
                "kind": "tar.gz",
                "file": "fingerbox-1.0.58-windows-amd64.tar.gz",
                "bytes": 10000000,
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "nsis": {
                    "file": "fingerbox-setup-1.0.58-amd64.exe",
                    "bytes": 9500000,
                    "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let out = dir.join("raw.json");
        cmd_build_manifest(&[
            "--inputs-dir".into(),
            dir.display().to_string(),
            "--repo".into(),
            "ShuaiLeiLu/figerbox".into(),
            "--tag".into(),
            "v1.0.58".into(),
            "--version".into(),
            "1.0.58".into(),
            "--out".into(),
            out.display().to_string(),
        ])
        .unwrap();
        let m: Value = serde_json::from_slice(&fs::read(&out).unwrap()).unwrap();
        let arts = m["artifacts"].as_array().unwrap();
        assert_eq!(arts.len(), 2);
        assert_eq!(arts[0]["kind"], "nsis");
        assert_eq!(arts[1]["kind"], "tar.gz");
        let _ = fs::remove_dir_all(&dir);
    }
}
