package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func signTestManifest(t *testing.T, priv ed25519.PrivateKey, m updateManifest) []byte {
	t.Helper()
	payload, err := json.Marshal(m)
	if err != nil {
		t.Fatal(err)
	}
	sig := ed25519.Sign(priv, payload)
	env := signedUpdateEnvelope{
		Payload:   base64.StdEncoding.EncodeToString(payload),
		Signature: base64.StdEncoding.EncodeToString(sig),
		KeyID:     "qa-test-key",
	}
	raw, err := json.Marshal(env)
	if err != nil {
		t.Fatal(err)
	}
	return raw
}

func makeTestTarGz(t *testing.T, files map[string][]byte) []byte {
	t.Helper()
	var buf bytes.Buffer
	gw := gzip.NewWriter(&buf)
	tw := tar.NewWriter(gw)
	for name, data := range files {
		hdr := &tar.Header{
			Name: name,
			Mode: 0o755,
			Size: int64(len(data)),
		}
		if err := tw.WriteHeader(hdr); err != nil {
			t.Fatal(err)
		}
		if _, err := tw.Write(data); err != nil {
			t.Fatal(err)
		}
	}
	if err := tw.Close(); err != nil {
		t.Fatal(err)
	}
	if err := gw.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func TestAppUpdaterFullMatrix(t *testing.T) {
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	_, otherPriv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	pubHex := hex.EncodeToString(pub)

	pkgBytes := makeTestTarGz(t, map[string][]byte{
		"fingerbox": []byte("#!/bin/sh\necho 1.0.1\n"),
	})
	sum := sha256.Sum256(pkgBytes)
	pkgSHA := hex.EncodeToString(sum[:])

	var manifestBytes []byte
	var artifactBytes = pkgBytes
	var failArtifactOnce atomic.Bool
	var failManifestOnce atomic.Bool

	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/manifest.json":
			if failManifestOnce.Swap(false) {
				http.Error(w, "temporary outage", http.StatusServiceUnavailable)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write(manifestBytes)
		case "/pkg":
			if failArtifactOnce.Swap(false) {
				http.Error(w, "network blip", http.StatusServiceUnavailable)
				return
			}
			w.Header().Set("Content-Type", "application/octet-stream")
			_, _ = w.Write(artifactBytes)
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	kind := "tar.gz"
	if runtime.GOOS == "windows" {
		kind = "nsis"
	} else if runtime.GOOS == "darwin" {
		kind = "dmg"
	}

	t.Setenv("FINGERBOX_UPDATE_MANIFEST_URL", srv.URL+"/manifest.json")
	t.Setenv("FINGERBOX_UPDATE_PUBLIC_KEY", pubHex)
	t.Setenv("FINGERBOX_UPDATE_CHANNEL", "stable")

	tmp := t.TempDir()
	userData := filepath.Join(tmp, "user-data")
	installDir := filepath.Join(tmp, "app-1.0.0")
	if err := os.MkdirAll(installDir, 0o755); err != nil {
		t.Fatal(err)
	}
	exePath := filepath.Join(installDir, "fingerbox")
	if err := os.WriteFile(exePath, []byte("old-1.0.0"), 0o755); err != nil {
		t.Fatal(err)
	}

	u := newAppUpdater("1.0.0", "", userData, exePath)
	if !u.getStatus(0).Configured {
		t.Fatal("expected updater to be configured")
	}

	// 1. Already latest
	manifestBytes = signTestManifest(t, priv, updateManifest{
		Version: "1.0.0",
		Channel: "stable",
		Notes:   "current release",
	})
	st, err := u.check(0)
	if err != nil || st.State != "up_to_date" {
		t.Fatalf("expected up_to_date, got state=%q err=%v", st.State, err)
	}

	// 2. Wrong signature (signed by wrong private key)
	manifestBytes = signTestManifest(t, otherPriv, updateManifest{
		Version: "1.0.1",
		Channel: "stable",
		Artifacts: []updateArtifact{{
			Platform: runtime.GOOS, Arch: runtime.GOARCH, Kind: kind,
			File: "pkg.tar.gz", URL: srv.URL + "/pkg", Bytes: int64(len(pkgBytes)), SHA256: pkgSHA,
		}},
	})
	st, err = u.check(0)
	if err == nil || st.State != "error" || !strings.Contains(st.Message, "签名校验失败") {
		t.Fatalf("expected signature rejection, got state=%q msg=%q err=%v", st.State, st.Message, err)
	}

	// 3. Wrong channel
	manifestBytes = signTestManifest(t, priv, updateManifest{
		Version: "1.0.1",
		Channel: "beta",
		Artifacts: []updateArtifact{{
			Platform: runtime.GOOS, Arch: runtime.GOARCH, Kind: kind,
			File: "pkg.tar.gz", URL: srv.URL + "/pkg", Bytes: int64(len(pkgBytes)), SHA256: pkgSHA,
		}},
	})
	st, err = u.check(0)
	if err == nil || !strings.Contains(st.Message, "渠道不匹配") {
		t.Fatalf("expected channel mismatch error, got %q %v", st.Message, err)
	}

	// 4. Wrong arch / platform
	manifestBytes = signTestManifest(t, priv, updateManifest{
		Version: "1.0.1",
		Channel: "stable",
		Artifacts: []updateArtifact{{
			Platform: "plan9", Arch: "mips64", Kind: kind,
			File: "pkg.tar.gz", URL: srv.URL + "/pkg", Bytes: int64(len(pkgBytes)), SHA256: pkgSHA,
		}},
	})
	st, err = u.check(0)
	if err == nil || !strings.Contains(st.Message, "缺少适配当前系统与架构") {
		t.Fatalf("expected arch mismatch error, got %q %v", st.Message, err)
	}

	// 5. Network failure then retry succeeds
	manifestBytes = signTestManifest(t, priv, updateManifest{
		Version: "1.0.1",
		Channel: "stable",
		Notes:   "新增客户端内一键更新",
		Artifacts: []updateArtifact{{
			Platform: runtime.GOOS, Arch: runtime.GOARCH, Kind: kind,
			File: "fingerbox-1.0.1.tar.gz", URL: srv.URL + "/pkg", Bytes: int64(len(pkgBytes)), SHA256: pkgSHA,
		}},
	})
	failManifestOnce.Store(true)
	if _, err = u.check(0); err == nil {
		t.Fatal("expected first manifest check to fail on 503")
	}
	st, err = u.check(0)
	if err != nil || st.State != "available" || st.AvailableVersion != "1.0.1" {
		t.Fatalf("expected retry check to succeed, got state=%q ver=%q err=%v", st.State, st.AvailableVersion, err)
	}

	// 6. Corrupted download (bad SHA-256) rejected and cleaned up, then network failure, then retry succeeds
	artifactBytes = append(append([]byte{}, pkgBytes[:len(pkgBytes)-1]...), pkgBytes[len(pkgBytes)-1]^0xff)
	st, err = u.download(0)
	if err == nil || st.State != "error" || !strings.Contains(st.Message, "SHA-256") {
		t.Fatalf("expected SHA-256 failure, got state=%q msg=%q err=%v", st.State, st.Message, err)
	}
	artifactBytes = pkgBytes
	failArtifactOnce.Store(true)
	if _, err = u.download(0); err == nil {
		t.Fatal("expected download to fail on 503")
	}
	st, err = u.download(0)
	if err != nil || st.State != "ready" || st.DownloadPercent != 100 {
		t.Fatalf("expected retry download to succeed, got state=%q pct=%d err=%v", st.State, st.DownloadPercent, err)
	}

	// 7. Running browser warning & defer
	st, err = u.apply(2, false)
	if err == nil || !strings.Contains(st.Message, "2 个浏览器窗口正在运行") {
		t.Fatalf("expected running browser warning, got msg=%q err=%v", st.Message, err)
	}
	st = u.deferInstall(2)
	if st.State != "deferred" {
		t.Fatalf("expected deferred state, got %q", st.State)
	}

	// 8. Surface previous install error on next startup
	errFile := filepath.Join(userData, "updates", "last-install-error.txt")
	if err := os.WriteFile(errFile, []byte("权限不足"), 0o600); err != nil {
		t.Fatal(err)
	}
	u2 := newAppUpdater("1.0.0", "", userData, exePath)
	st2 := u2.getStatus(0)
	if st2.State != "error" || !strings.Contains(st2.Message, "已保留当前可用版本") {
		t.Fatalf("expected prior install failure surfaced, got state=%q msg=%q", st2.State, st2.Message)
	}
	if _, err := os.Stat(errFile); !os.IsNotExist(err) {
		t.Fatal("expected last-install-error.txt to be consumed after surfacing")
	}
}

func TestAppUpdaterRedirectPolicy(t *testing.T) {
	client := newUpdateHTTPClient(5 * time.Second)
	mustReq := func(raw string) *http.Request {
		req, err := http.NewRequest(http.MethodGet, raw, nil)
		if err != nil {
			t.Fatal(err)
		}
		return req
	}
	// GitHub Releases HTTPS -> objects.githubusercontent.com HTTPS redirect is allowed.
	if err := client.CheckRedirect(
		mustReq("https://objects.githubusercontent.com/github-production-release-asset/12345"),
		[]*http.Request{mustReq("https://github.com/ShuaiLeiLu/figerbox/releases/latest/download/update-manifest.json")},
	); err != nil {
		t.Fatalf("expected HTTPS->HTTPS redirect to be allowed, got: %v", err)
	}
	// HTTPS -> HTTP downgrade must be rejected.
	if err := client.CheckRedirect(
		mustReq("http://127.0.0.1:8080/update-manifest.json"),
		[]*http.Request{mustReq("https://github.com/ShuaiLeiLu/figerbox/releases/latest/download/update-manifest.json")},
	); err == nil {
		t.Fatal("expected HTTPS->HTTP redirect downgrade to be rejected")
	}
	// Non-loopback plain HTTP must be rejected.
	if err := client.CheckRedirect(
		mustReq("http://example.invalid/update-manifest.json"),
		[]*http.Request{mustReq("http://127.0.0.1:8080/start")},
	); err == nil {
		t.Fatal("expected non-loopback HTTP redirect to be rejected")
	}
}

func TestSelectArtifactLinuxDebAndTarGz(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("linux-only artifact selection test")
	}
	sha := strings.Repeat("a", 64)
	manifest := &updateManifest{
		Version: "1.0.48",
		Channel: "stable",
		Artifacts: []updateArtifact{
			{
				Platform: "linux", Arch: runtime.GOARCH, Kind: "deb",
				File: "fingerbox_1.0.48_arm64.deb", URL: "https://example.com/fingerbox.deb", Bytes: 1024, SHA256: sha,
			},
			{
				Platform: "linux", Arch: runtime.GOARCH, Kind: "tar.gz",
				File: "fingerbox-1.0.48-linux-arm64.tar.gz", URL: "https://example.com/fingerbox.tar.gz", Bytes: 1024, SHA256: sha,
			},
		},
	}

	// Writable portable install selects tar.gz even when deb appears first.
	portableDir := filepath.Join(t.TempDir(), "fingerbox")
	if err := os.MkdirAll(portableDir, 0o755); err != nil {
		t.Fatal(err)
	}
	portableUpdater := &appUpdater{
		config:     updateConfig{Channel: "stable"},
		platform:   "linux",
		arch:       runtime.GOARCH,
		installDir: portableDir,
		exePath:    filepath.Join(portableDir, "fingerbox"),
	}
	art, err := portableUpdater.selectArtifact(manifest)
	if err != nil || art.Kind != "tar.gz" {
		t.Fatalf("expected portable install to select tar.gz, got art=%+v err=%v", art, err)
	}

	// Non-writable system install (e.g. /opt/fingerbox) selects deb.
	systemUpdater := &appUpdater{
		config:     updateConfig{Channel: "stable"},
		platform:   "linux",
		arch:       runtime.GOARCH,
		installDir: "/nonexistent-root-owned/fingerbox",
		exePath:    "/nonexistent-root-owned/fingerbox/fingerbox",
	}
	art, err = systemUpdater.selectArtifact(manifest)
	if err != nil || art.Kind != "deb" {
		t.Fatalf("expected system install to select deb, got art=%+v err=%v", art, err)
	}
}
