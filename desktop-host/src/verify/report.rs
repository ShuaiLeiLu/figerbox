use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CheckStatus {
    Pass,
    Fail,
    Warn,
    Unsupported,
    Skipped,
}

impl CheckStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Warn => "WARN",
            Self::Unsupported => "UNSUPPORTED",
            Self::Skipped => "SKIPPED",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Pass => "✅",
            Self::Fail => "❌",
            Self::Warn => "⚠️",
            Self::Unsupported => "➖",
            Self::Skipped => "⏭️",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub id: String,
    pub suite: String,
    pub name: String,
    pub status: CheckStatus,
    pub detail: String,
    pub duration_ms: u64,
    #[serde(default)]
    pub evidence: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportSummary {
    pub total: usize,
    pub pass: usize,
    pub fail: usize,
    pub warn: usize,
    pub unsupported: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotArtifact {
    pub site: String,
    pub url: String,
    pub file_name: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub schema_version: String,
    pub generated_at_unix: u64,
    pub host_os: String,
    pub host_arch: String,
    pub mode: String,
    pub headless: bool,
    pub kernel_path: String,
    pub kernel_version: String,
    pub kernel_kind: String,
    pub summary: ReportSummary,
    pub checks: Vec<CheckResult>,
    pub screenshots: Vec<ScreenshotArtifact>,
}

impl VerifyReport {
    pub fn new(
        mode: &str,
        headless: bool,
        kernel_path: &Path,
        kernel_version: &str,
        kernel_kind: &str,
    ) -> Self {
        let generated_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            schema_version: "1.0".into(),
            generated_at_unix,
            host_os: std::env::consts::OS.into(),
            host_arch: std::env::consts::ARCH.into(),
            mode: mode.into(),
            headless,
            kernel_path: kernel_path.display().to_string(),
            kernel_version: kernel_version.into(),
            kernel_kind: kernel_kind.into(),
            summary: ReportSummary::default(),
            checks: Vec::new(),
            screenshots: Vec::new(),
        }
    }

    pub fn push(&mut self, check: CheckResult) {
        self.checks.push(check);
        self.recompute_summary();
    }

    pub fn recompute_summary(&mut self) {
        let mut s = ReportSummary::default();
        s.total = self.checks.len();
        for c in &self.checks {
            match c.status {
                CheckStatus::Pass => s.pass += 1,
                CheckStatus::Fail => s.fail += 1,
                CheckStatus::Warn => s.warn += 1,
                CheckStatus::Unsupported => s.unsupported += 1,
                CheckStatus::Skipped => s.skipped += 1,
            }
        }
        self.summary = s;
    }

    pub fn has_failures(&self, strict: bool) -> bool {
        if self.summary.fail > 0 {
            return true;
        }
        strict && self.summary.warn > 0
    }

    pub fn render_terminal_summary(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "\n=== FingerBox Kernel & Stealth Verification ({}) ===\n",
            self.mode
        ));
        out.push_str(&format!(
            "Host: {}/{} | Headless: {} | Kernel: {} ({})\nPath: {}\n\n",
            self.host_os,
            self.host_arch,
            self.headless,
            self.kernel_version,
            self.kernel_kind,
            self.kernel_path
        ));
        for c in &self.checks {
            out.push_str(&format!(
                "[{:<11}] {:<38} {:>5}ms  {}\n",
                c.status.label(),
                c.id,
                c.duration_ms,
                c.detail
            ));
        }
        out.push_str(&format!(
            "\nSummary: total={} pass={} fail={} warn={} unsupported={} skipped={}\n",
            self.summary.total,
            self.summary.pass,
            self.summary.fail,
            self.summary.warn,
            self.summary.unsupported,
            self.summary.skipped
        ));
        out
    }

    pub fn render_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str("# FingerBox Real-Browser Verification Report\n\n");
        md.push_str("| Field | Value |\n| :--- | :--- |\n");
        md.push_str(&format!("| **Mode** | `{}` (headless: `{}`) |\n", self.mode, self.headless));
        md.push_str(&format!("| **Host** | `{}/{}` |\n", self.host_os, self.host_arch));
        md.push_str(&format!("| **Kernel Kind** | `{}` |\n", self.kernel_kind));
        md.push_str(&format!("| **Kernel Version** | `{}` |\n", self.kernel_version));
        md.push_str(&format!("| **Kernel Path** | `{}` |\n", self.kernel_path));
        md.push_str(&format!(
            "| **Summary** | ✅ Pass: **{}** · ❌ Fail: **{}** · ⚠️ Warn: **{}** · ➖ Unsupported: **{}** · ⏭️ Skipped: **{}** (Total: {}) |\n\n",
            self.summary.pass,
            self.summary.fail,
            self.summary.warn,
            self.summary.unsupported,
            self.summary.skipped,
            self.summary.total
        ));

        let suites = [
            ("fingerprint", "Suite 1 (P0): Fingerprint Coherence & Multi-Profile Isolation"),
            ("stealth", "Suite 2 (P0): CDP Stealth, Zero-Leak & Extension Audit"),
            ("network", "Suite 3 (P0): Proxy Relay Auth Redaction & WebRTC Protection"),
            ("behavior", "Suite 4 (P1): Biomechanical Input Telemetry"),
            ("security", "Suite 5 (P1): MCP & Local API Security Boundaries"),
            ("online", "Suite 6 (P2): Public Anti-Bot & Fingerprint Detectors"),
        ];

        for (key, title) in suites {
            let items: Vec<&CheckResult> = self.checks.iter().filter(|c| c.suite == key).collect();
            if items.is_empty() {
                continue;
            }
            md.push_str(&format!("## {title}\n\n"));
            md.push_str("| Status | Check ID | Check | Duration | Detail |\n");
            md.push_str("| :---: | :--- | :--- | ---: | :--- |\n");
            for c in items {
                let escaped_detail = c.detail.replace('|', "\\|").replace('\n', " ");
                md.push_str(&format!(
                    "| {} `{}` | `{}` | {} | {} ms | {} |\n",
                    c.status.icon(),
                    c.status.label(),
                    c.id,
                    c.name,
                    c.duration_ms,
                    escaped_detail
                ));
            }
            md.push('\n');
        }

        if !self.screenshots.is_empty() {
            md.push_str("## Captured Screenshots\n\n");
            md.push_str("| Site | URL | File | Size |\n| :--- | :--- | :--- | ---: |\n");
            for shot in &self.screenshots {
                md.push_str(&format!(
                    "| {} | {} | `screenshots/{}` | {} B |\n",
                    shot.site, shot.url, shot.file_name, shot.bytes
                ));
            }
            md.push('\n');
        }

        md
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> io::Result<(PathBuf, PathBuf)> {
        fs::create_dir_all(out_dir)?;
        let md_path = out_dir.join("verify-report.md");
        let json_path = out_dir.join("verify-report.json");
        fs::write(&md_path, self.render_markdown())?;
        let json_str = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(&json_path, json_str)?;
        Ok((md_path, json_path))
    }

    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_summary_and_strict_mode_behave_accurately() {
        let mut report = VerifyReport::new(
            "offline",
            true,
            Path::new("/opt/chrome"),
            "Chromium 148.0.7778.215",
            "fingerprint-chromium",
        );
        report.push(CheckResult {
            id: "fp.ua".into(),
            suite: "fingerprint".into(),
            name: "UA parity".into(),
            status: CheckStatus::Pass,
            detail: "matched".into(),
            duration_ms: 12,
            evidence: json!({}),
        });
        report.push(CheckResult {
            id: "stealth.flags".into(),
            suite: "stealth".into(),
            name: "Flag audit".into(),
            status: CheckStatus::Warn,
            detail: "remote-allow-origins=* enabled".into(),
            duration_ms: 3,
            evidence: json!({}),
        });
        report.push(CheckResult {
            id: "fp.webgl_meta".into(),
            suite: "fingerprint".into(),
            name: "WebGL metadata".into(),
            status: CheckStatus::Unsupported,
            detail: "upstream kernel limit on non-Linux".into(),
            duration_ms: 5,
            evidence: json!({}),
        });

        assert_eq!(report.summary.total, 3);
        assert_eq!(report.summary.pass, 1);
        assert_eq!(report.summary.warn, 1);
        assert_eq!(report.summary.unsupported, 1);
        assert!(!report.has_failures(false));
        assert!(report.has_failures(true));

        let md = report.render_markdown();
        assert!(md.contains("FingerBox Real-Browser Verification Report"));
        assert!(md.contains("fp.ua"));
        assert!(md.contains("UNSUPPORTED"));
    }
}
