package main

import (
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/egoist/mygo"
)

const (
	maxManifestBytes = 1024 * 1024        // 1 MiB
	maxArtifactBytes = 512 * 1024 * 1024  // 512 MiB
	defaultChannel   = "stable"
)

// Build-time overrides for release builds; runtime env vars allow isolated QA testing.
var (
	defaultUpdateManifestURL = ""
	defaultUpdatePublicKey   = ""
	defaultUpdateChannel     = defaultChannel
)

type updateConfig struct {
	ManifestURL string `json:"updateManifestUrl"`
	PublicKey   string `json:"updatePublicKey"`
	Channel     string `json:"updateChannel"`
}

type signedUpdateEnvelope struct {
	Payload   string `json:"payload"`
	Signature string `json:"signature"`
	KeyID     string `json:"keyId,omitempty"`
}

type updateManifest struct {
	Version     string           `json:"version"`
	Channel     string           `json:"channel"`
	PublishedAt string           `json:"publishedAt,omitempty"`
	Notes       string           `json:"notes,omitempty"`
	Artifacts   []updateArtifact `json:"artifacts"`
}

type updateArtifact struct {
	Platform string `json:"platform"`
	Arch     string `json:"arch"`
	Kind     string `json:"kind"` // nsis | tar.gz | dmg | deb
	File     string `json:"file"`
	URL      string `json:"url"`
	Bytes    int64  `json:"bytes"`
	SHA256   string `json:"sha256"`
}

// AppUpdateStatus is exposed to the React UI through Shell bindings.
type AppUpdateStatus struct {
	State            string `json:"state"` // idle | checking | up_to_date | available | downloading | ready | installing | deferred | error | unconfigured
	CurrentVersion   string `json:"currentVersion"`
	AvailableVersion string `json:"availableVersion,omitempty"`
	Channel          string `json:"channel"`
	Platform         string `json:"platform"`
	Arch             string `json:"arch"`
	ReleaseNotes     string `json:"releaseNotes,omitempty"`
	PublishedAt      string `json:"publishedAt,omitempty"`
	DownloadBytes    int64  `json:"downloadBytes,omitempty"`
	TotalBytes       int64  `json:"totalBytes,omitempty"`
	DownloadPercent  int    `json:"downloadPercent"`
	RunningBrowsers  int    `json:"runningBrowsers"`
	Message          string `json:"message,omitempty"`
	StagedFile       string `json:"stagedFile,omitempty"`
	Configured       bool   `json:"configured"`
}

type appUpdater struct {
	mu           sync.Mutex
	status       AppUpdateStatus
	manifest     *updateManifest
	artifact     *updateArtifact
	stagedPath   string
	downloading  bool
	config       updateConfig
	httpClient   *http.Client
	currentVer   string
	platform     string
	arch         string
	userDataDir  string
	installDir   string
	exePath      string
	lastCheckErr string
}

func newAppUpdater(currentVersion, resourcesDir, userDataDir, exePath string) *appUpdater {
	cfg := resolveUpdateConfig(resourcesDir)
	installDir := ""
	if exePath != "" {
		installDir = filepath.Dir(exePath)
	}
	configured := cfg.ManifestURL != "" && cfg.PublicKey != ""
	initialState := "idle"
	initialMsg := ""
	if !configured {
		initialState = "unconfigured"
		initialMsg = "当前版本尚未配置签名更新源"
	}
	u := &appUpdater{
		status: AppUpdateStatus{
			State:          initialState,
			CurrentVersion: currentVersion,
			Channel:        cfg.Channel,
			Platform:       runtime.GOOS,
			Arch:           runtime.GOARCH,
			Message:        initialMsg,
			Configured:     configured,
		},
		config:      cfg,
		httpClient:  newUpdateHTTPClient(30 * time.Second),
		currentVer:  currentVersion,
		platform:    runtime.GOOS,
		arch:        runtime.GOARCH,
		userDataDir: userDataDir,
		installDir:  installDir,
		exePath:     exePath,
	}
	// Surface any installer failure recorded by a prior restart handoff.
	if userDataDir != "" {
		errFile := filepath.Join(userDataDir, "updates", "last-install-error.txt")
		if raw, err := os.ReadFile(errFile); err == nil {
			msg := strings.TrimSpace(string(raw))
			_ = os.Remove(errFile)
			if msg != "" {
				u.status.State = "error"
				u.status.Message = fmt.Sprintf("上次更新安装未完成，已保留当前可用版本：%s", msg)
			}
		}
	}
	return u
}

func resolveUpdateConfig(resourcesDir string) updateConfig {
	cfg := updateConfig{
		ManifestURL: strings.TrimSpace(defaultUpdateManifestURL),
		PublicKey:   strings.TrimSpace(defaultUpdatePublicKey),
		Channel:     strings.TrimSpace(defaultUpdateChannel),
	}
	if resourcesDir != "" {
		if raw, err := os.ReadFile(filepath.Join(resourcesDir, "production.json")); err == nil {
			var fileCfg updateConfig
			if json.Unmarshal(raw, &fileCfg) == nil {
				if strings.TrimSpace(fileCfg.ManifestURL) != "" {
					cfg.ManifestURL = strings.TrimSpace(fileCfg.ManifestURL)
				}
				if strings.TrimSpace(fileCfg.PublicKey) != "" {
					cfg.PublicKey = strings.TrimSpace(fileCfg.PublicKey)
				}
				if strings.TrimSpace(fileCfg.Channel) != "" {
					cfg.Channel = strings.TrimSpace(fileCfg.Channel)
				}
			}
		}
	}
	// Isolated QA / self-hosted enterprise update source overrides.
	if v := strings.TrimSpace(os.Getenv("FINGERBOX_UPDATE_MANIFEST_URL")); v != "" {
		cfg.ManifestURL = v
	}
	if v := strings.TrimSpace(os.Getenv("FINGERBOX_UPDATE_PUBLIC_KEY")); v != "" {
		cfg.PublicKey = v
	}
	if v := strings.TrimSpace(os.Getenv("FINGERBOX_UPDATE_CHANNEL")); v != "" {
		cfg.Channel = v
	}
	if cfg.Channel == "" {
		cfg.Channel = defaultChannel
	}
	return cfg
}

func parseEd25519PublicKey(encoded string) (ed25519.PublicKey, error) {
	trimmed := strings.TrimSpace(encoded)
	if trimmed == "" {
		return nil, errors.New("缺少发行验签公钥")
	}
	if len(trimmed) == ed25519.PublicKeySize*2 {
		if raw, err := hex.DecodeString(trimmed); err == nil && len(raw) == ed25519.PublicKeySize {
			return ed25519.PublicKey(raw), nil
		}
	}
	for _, dec := range []*base64.Encoding{base64.StdEncoding, base64.RawStdEncoding, base64.RawURLEncoding} {
		if raw, err := dec.DecodeString(trimmed); err == nil && len(raw) == ed25519.PublicKeySize {
			return ed25519.PublicKey(raw), nil
		}
	}
	return nil, errors.New("发行验签公钥格式无效")
}

func verifySignedManifest(raw []byte, pubKey ed25519.PublicKey) (*updateManifest, error) {
	var env signedUpdateEnvelope
	if err := json.Unmarshal(raw, &env); err != nil {
		return nil, errors.New("更新清单格式无效")
	}
	if env.Payload == "" || env.Signature == "" {
		return nil, errors.New("更新清单缺少签名信息")
	}
	payload, err := base64.StdEncoding.DecodeString(env.Payload)
	if err != nil {
		return nil, errors.New("更新清单载荷编码无效")
	}
	sig, err := base64.StdEncoding.DecodeString(env.Signature)
	if err != nil || len(sig) != ed25519.SignatureSize {
		return nil, errors.New("更新清单签名格式无效")
	}
	if !ed25519.Verify(pubKey, payload, sig) {
		return nil, errors.New("更新清单签名校验失败，已拒绝安装")
	}
	var manifest updateManifest
	if err := json.Unmarshal(payload, &manifest); err != nil {
		return nil, errors.New("更新清单内容解析失败")
	}
	if _, err := parseSemver(manifest.Version); err != nil {
		return nil, fmt.Errorf("更新清单版本号无效：%w", err)
	}
	if strings.TrimSpace(manifest.Channel) == "" {
		return nil, errors.New("更新清单缺少发布渠道")
	}
	return &manifest, nil
}

func parseSemver(v string) ([3]int, error) {
	clean := strings.TrimPrefix(strings.TrimSpace(v), "v")
	if idx := strings.IndexAny(clean, "-+"); idx != -1 {
		clean = clean[:idx]
	}
	parts := strings.Split(clean, ".")
	if len(parts) != 3 {
		return [3]int{}, fmt.Errorf("版本号 %q 不是三段式语义版本", v)
	}
	var out [3]int
	for i, part := range parts {
		n, err := strconv.Atoi(part)
		if err != nil || n < 0 {
			return [3]int{}, fmt.Errorf("版本号 %q 格式无效", v)
		}
		out[i] = n
	}
	return out, nil
}

func compareSemver(a, b string) (int, error) {
	va, err := parseSemver(a)
	if err != nil {
		return 0, err
	}
	vb, err := parseSemver(b)
	if err != nil {
		return 0, err
	}
	for i := 0; i < 3; i++ {
		if va[i] < vb[i] {
			return -1, nil
		}
		if va[i] > vb[i] {
			return 1, nil
		}
	}
	return 0, nil
}

func validateUpdateURL(raw string) (*url.URL, error) {
	u, err := url.Parse(strings.TrimSpace(raw))
	if err != nil || u.Host == "" || u.User != nil {
		return nil, errors.New("更新地址无效")
	}
	if u.Scheme == "https" {
		return u, nil
	}
	// Permit plain HTTP only on explicit loopback addresses for isolated QA servers.
	host := u.Hostname()
	if u.Scheme == "http" && (host == "127.0.0.1" || host == "localhost" || host == "::1") {
		return u, nil
	}
	return nil, errors.New("正式更新源必须使用 HTTPS 地址")
}

func newUpdateHTTPClient(timeout time.Duration) *http.Client {
	return &http.Client{
		Timeout: timeout,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if len(via) >= 10 {
				return errors.New("更新地址重定向次数过多")
			}
			if _, err := validateUpdateURL(req.URL.String()); err != nil {
				return err
			}
			// Never allow an HTTPS request (e.g. GitHub Releases) to downgrade to plain HTTP.
			if len(via) > 0 && via[0].URL.Scheme == "https" && req.URL.Scheme != "https" {
				return errors.New("更新地址重定向不允许降级为非 HTTPS")
			}
			return nil
		},
	}
}

func isDirWritableForUpdate(dir string) bool {
	if dir == "" {
		return false
	}
	probe, err := os.CreateTemp(dir, ".fingerbox-write-check-*")
	if err != nil {
		return false
	}
	name := probe.Name()
	_ = probe.Close()
	_ = os.Remove(name)
	return true
}

func isLinuxDebManaged(exePath string) bool {
	if exePath == "" {
		return false
	}
	raw, err := os.ReadFile("/var/lib/dpkg/info/fingerbox.list")
	if err != nil {
		return false
	}
	clean := filepath.Clean(exePath)
	for _, line := range strings.Split(string(raw), "\n") {
		if strings.TrimSpace(line) == clean {
			return true
		}
	}
	return false
}

func (u *appUpdater) preferredArtifactKind() string {
	if u.platform != "linux" {
		return ""
	}
	if isLinuxDebManaged(u.exePath) {
		return "deb"
	}
	if u.installDir != "" && isDirWritableForUpdate(filepath.Dir(u.installDir)) && isDirWritableForUpdate(u.installDir) {
		return "tar.gz"
	}
	return "deb"
}

func (u *appUpdater) selectArtifact(manifest *updateManifest) (*updateArtifact, error) {
	if manifest.Channel != u.config.Channel {
		return nil, fmt.Errorf("更新渠道不匹配（期望 %s，清单为 %s）", u.config.Channel, manifest.Channel)
	}
	preferred := u.preferredArtifactKind()
	var fallback *updateArtifact
	for i := range manifest.Artifacts {
		a := &manifest.Artifacts[i]
		if a.Platform == u.platform && a.Arch == u.arch {
			if a.File == "" || filepath.Base(a.File) != a.File || strings.ContainsAny(a.File, `/\`) {
				return nil, errors.New("更新包文件名无效")
			}
			if a.Bytes <= 0 || a.Bytes > maxArtifactBytes {
				return nil, errors.New("更新包大小超出允许范围")
			}
			hash := strings.ToLower(strings.TrimSpace(a.SHA256))
			if len(hash) != 64 {
				return nil, errors.New("更新包缺少有效的 SHA-256 摘要")
			}
			if _, err := hex.DecodeString(hash); err != nil {
				return nil, errors.New("更新包 SHA-256 摘要格式无效")
			}
			if _, err := validateUpdateURL(a.URL); err != nil {
				return nil, err
			}
			copyArt := *a
			copyArt.SHA256 = hash
			if preferred != "" && copyArt.Kind == preferred {
				return &copyArt, nil
			}
			if fallback == nil {
				fallback = &copyArt
			}
		}
	}
	if fallback != nil {
		return fallback, nil
	}
	return nil, fmt.Errorf("更新源中缺少适配当前系统与架构的安装包（%s/%s）", u.platform, u.arch)
}

func (u *appUpdater) getStatus(runningBrowsers int) AppUpdateStatus {
	u.mu.Lock()
	defer u.mu.Unlock()
	st := u.status
	st.RunningBrowsers = runningBrowsers
	return st
}

func (u *appUpdater) check(runningBrowsers int) (AppUpdateStatus, error) {
	u.mu.Lock()
	if !u.status.Configured {
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, errors.New("当前尚未配置签名更新源")
	}
	if u.downloading {
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, nil
	}
	u.status.State = "checking"
	u.status.Message = "正在检查更新..."
	cfg := u.config
	u.mu.Unlock()

	pubKey, err := parseEd25519PublicKey(cfg.PublicKey)
	if err != nil {
		return u.failCheck(err, runningBrowsers)
	}
	manifestURL, err := validateUpdateURL(cfg.ManifestURL)
	if err != nil {
		return u.failCheck(err, runningBrowsers)
	}
	resp, err := u.httpClient.Get(manifestURL.String())
	if err != nil {
		return u.failCheck(fmt.Errorf("无法连接更新源，请检查网络后重试：%v", err), runningBrowsers)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return u.failCheck(fmt.Errorf("更新源返回异常状态（HTTP %d），请稍后重试", resp.StatusCode), runningBrowsers)
	}
	raw, err := io.ReadAll(io.LimitReader(resp.Body, maxManifestBytes+1))
	if err != nil {
		return u.failCheck(fmt.Errorf("读取更新清单失败：%v", err), runningBrowsers)
	}
	if len(raw) > maxManifestBytes {
		return u.failCheck(errors.New("更新清单体积超过限制"), runningBrowsers)
	}
	manifest, err := verifySignedManifest(raw, pubKey)
	if err != nil {
		return u.failCheck(err, runningBrowsers)
	}
	cmp, err := compareSemver(manifest.Version, u.currentVer)
	if err != nil {
		return u.failCheck(err, runningBrowsers)
	}
	if cmp <= 0 {
		u.mu.Lock()
		u.manifest = manifest
		u.artifact = nil
		u.status.State = "up_to_date"
		u.status.AvailableVersion = manifest.Version
		u.status.ReleaseNotes = manifest.Notes
		u.status.PublishedAt = manifest.PublishedAt
		u.status.DownloadBytes = 0
		u.status.TotalBytes = 0
		u.status.DownloadPercent = 0
		u.status.Message = fmt.Sprintf("当前已是最新版本 v%s", u.currentVer)
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, nil
	}
	art, err := u.selectArtifact(manifest)
	if err != nil {
		return u.failCheck(err, runningBrowsers)
	}

	u.mu.Lock()
	u.manifest = manifest
	u.artifact = art
	alreadyStaged := u.stagedPath != "" && verifyFileSHA256(u.stagedPath, art.Bytes, art.SHA256) == nil
	if alreadyStaged {
		u.status.State = "ready"
		u.status.DownloadBytes = art.Bytes
		u.status.DownloadPercent = 100
		u.status.StagedFile = art.File
		u.status.Message = fmt.Sprintf("v%s 已下载并校验通过，可立即重启更新", manifest.Version)
	} else {
		u.stagedPath = ""
		u.status.State = "available"
		u.status.DownloadBytes = 0
		u.status.DownloadPercent = 0
		u.status.StagedFile = ""
		u.status.Message = fmt.Sprintf("发现新版本 v%s", manifest.Version)
	}
	u.status.AvailableVersion = manifest.Version
	u.status.ReleaseNotes = manifest.Notes
	u.status.PublishedAt = manifest.PublishedAt
	u.status.TotalBytes = art.Bytes
	st := u.status
	st.RunningBrowsers = runningBrowsers
	u.mu.Unlock()
	return st, nil
}

func (u *appUpdater) failCheck(err error, runningBrowsers int) (AppUpdateStatus, error) {
	u.mu.Lock()
	u.status.State = "error"
	u.status.Message = err.Error()
	u.lastCheckErr = err.Error()
	st := u.status
	st.RunningBrowsers = runningBrowsers
	u.mu.Unlock()
	return st, err
}

func (u *appUpdater) download(runningBrowsers int) (AppUpdateStatus, error) {
	u.mu.Lock()
	if u.downloading {
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, nil
	}
	if u.manifest == nil || u.artifact == nil {
		u.mu.Unlock()
		if _, err := u.check(runningBrowsers); err != nil {
			return u.getStatus(runningBrowsers), err
		}
		u.mu.Lock()
	}
	if u.manifest == nil || u.artifact == nil {
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, errors.New("当前没有可下载的更新")
	}
	art := *u.artifact
	ver := u.manifest.Version
	if u.stagedPath != "" && verifyFileSHA256(u.stagedPath, art.Bytes, art.SHA256) == nil {
		u.status.State = "ready"
		u.status.DownloadBytes = art.Bytes
		u.status.TotalBytes = art.Bytes
		u.status.DownloadPercent = 100
		u.status.StagedFile = art.File
		u.status.Message = fmt.Sprintf("v%s 已校验通过，可立即重启更新", ver)
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, nil
	}
	u.downloading = true
	u.status.State = "downloading"
	u.status.DownloadBytes = 0
	u.status.TotalBytes = art.Bytes
	u.status.DownloadPercent = 0
	u.status.Message = fmt.Sprintf("正在下载 v%s...", ver)
	u.mu.Unlock()

	defer func() {
		u.mu.Lock()
		u.downloading = false
		u.mu.Unlock()
	}()

	stageDir := filepath.Join(u.userDataDir, "updates", ver)
	if err := os.MkdirAll(stageDir, 0o700); err != nil {
		return u.failDownload(fmt.Errorf("无法创建更新缓存目录：%v", err), runningBrowsers)
	}
	targetPath := filepath.Join(stageDir, art.File)
	if verifyFileSHA256(targetPath, art.Bytes, art.SHA256) == nil {
		return u.markReady(ver, art, targetPath, runningBrowsers), nil
	}
	partPath := targetPath + ".part"
	_ = os.Remove(partPath)

	dlClient := newUpdateHTTPClient(10 * time.Minute)
	resp, err := dlClient.Get(art.URL)
	if err != nil {
		return u.failDownload(fmt.Errorf("下载更新包失败，请检查网络后重试：%v", err), runningBrowsers)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return u.failDownload(fmt.Errorf("更新包下载返回异常状态（HTTP %d），请重试", resp.StatusCode), runningBrowsers)
	}
	out, err := os.OpenFile(partPath, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o600)
	if err != nil {
		return u.failDownload(fmt.Errorf("无法写入更新包临时文件：%v", err), runningBrowsers)
	}
	hasher := sha256.New()
	buf := make([]byte, 64*1024)
	var written int64
	for {
		n, readErr := resp.Body.Read(buf)
		if n > 0 {
			written += int64(n)
			if written > art.Bytes {
				out.Close()
				_ = os.Remove(partPath)
				return u.failDownload(errors.New("更新包实际大小超过签名清单声明，已中止"), runningBrowsers)
			}
			if _, wErr := out.Write(buf[:n]); wErr != nil {
				out.Close()
				_ = os.Remove(partPath)
				return u.failDownload(fmt.Errorf("写入更新包失败：%v", wErr), runningBrowsers)
			}
			hasher.Write(buf[:n])
			pct := int((written * 100) / art.Bytes)
			if pct > 99 {
				pct = 99
			}
			u.mu.Lock()
			u.status.DownloadBytes = written
			u.status.DownloadPercent = pct
			u.status.Message = fmt.Sprintf("正在下载 v%s · %d%%", ver, pct)
			u.mu.Unlock()
		}
		if readErr == io.EOF {
			break
		}
		if readErr != nil {
			out.Close()
			_ = os.Remove(partPath)
			return u.failDownload(fmt.Errorf("下载中断，可重试：%v", readErr), runningBrowsers)
		}
	}
	if err := out.Sync(); err != nil {
		out.Close()
		_ = os.Remove(partPath)
		return u.failDownload(fmt.Errorf("保存更新包失败：%v", err), runningBrowsers)
	}
	if err := out.Close(); err != nil {
		_ = os.Remove(partPath)
		return u.failDownload(fmt.Errorf("关闭更新包文件失败：%v", err), runningBrowsers)
	}
	if written != art.Bytes {
		_ = os.Remove(partPath)
		return u.failDownload(fmt.Errorf("更新包大小不匹配（期望 %d 字节，实际 %d 字节）", art.Bytes, written), runningBrowsers)
	}
	actualHash := hex.EncodeToString(hasher.Sum(nil))
	if actualHash != art.SHA256 {
		_ = os.Remove(partPath)
		return u.failDownload(errors.New("更新包 SHA-256 完整性校验失败，已保留当前版本"), runningBrowsers)
	}
	if err := os.Rename(partPath, targetPath); err != nil {
		_ = os.Remove(partPath)
		return u.failDownload(fmt.Errorf("保存已校验的更新包失败：%v", err), runningBrowsers)
	}
	return u.markReady(ver, art, targetPath, runningBrowsers), nil
}

func (u *appUpdater) markReady(ver string, art updateArtifact, targetPath string, runningBrowsers int) AppUpdateStatus {
	u.mu.Lock()
	u.stagedPath = targetPath
	u.status.State = "ready"
	u.status.DownloadBytes = art.Bytes
	u.status.TotalBytes = art.Bytes
	u.status.DownloadPercent = 100
	u.status.StagedFile = art.File
	u.status.Message = fmt.Sprintf("v%s 已下载并校验通过，请点击“立即重启并更新”", ver)
	st := u.status
	st.RunningBrowsers = runningBrowsers
	u.mu.Unlock()
	return st
}

func (u *appUpdater) failDownload(err error, runningBrowsers int) (AppUpdateStatus, error) {
	u.mu.Lock()
	u.stagedPath = ""
	u.status.State = "error"
	u.status.DownloadBytes = 0
	u.status.DownloadPercent = 0
	u.status.StagedFile = ""
	u.status.Message = err.Error()
	st := u.status
	st.RunningBrowsers = runningBrowsers
	u.mu.Unlock()
	return st, err
}

func (u *appUpdater) deferInstall(runningBrowsers int) AppUpdateStatus {
	u.mu.Lock()
	defer u.mu.Unlock()
	if u.stagedPath != "" {
		u.status.State = "deferred"
		u.status.Message = fmt.Sprintf("已推迟安装 v%s，可随时在设置或顶栏重新启动更新", u.status.AvailableVersion)
	}
	st := u.status
	st.RunningBrowsers = runningBrowsers
	return st
}

func (u *appUpdater) apply(runningBrowsers int, force bool) (AppUpdateStatus, error) {
	u.mu.Lock()
	if u.artifact == nil || u.manifest == nil || u.stagedPath == "" {
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, errors.New("请先下载并校验更新包")
	}
	art := *u.artifact
	ver := u.manifest.Version
	staged := u.stagedPath
	installDir := u.installDir
	exePath := u.exePath
	userDataDir := u.userDataDir
	u.mu.Unlock()

	if runningBrowsers > 0 && !force {
		u.mu.Lock()
		u.status.State = "ready"
		u.status.Message = fmt.Sprintf("当前有 %d 个浏览器窗口正在运行，请先保存网页工作后确认更新，或选择“稍后”推迟安装", runningBrowsers)
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, errors.New(st.Message)
	}
	if err := verifyFileSHA256(staged, art.Bytes, art.SHA256); err != nil {
		return u.failDownload(fmt.Errorf("安装前复核更新包摘要失败：%v", err), runningBrowsers)
	}
	errLogPath := filepath.Join(userDataDir, "updates", "last-install-error.txt")
	_ = os.Remove(errLogPath)
	if err := launchPlatformUpdater(staged, art.Kind, installDir, exePath, os.Getpid(), errLogPath); err != nil {
		u.mu.Lock()
		u.status.State = "error"
		u.status.Message = fmt.Sprintf("启动更新安装程序失败，已保留当前可用版本：%v", err)
		st := u.status
		st.RunningBrowsers = runningBrowsers
		u.mu.Unlock()
		return st, err
	}
	u.mu.Lock()
	u.status.State = "installing"
	u.status.Message = fmt.Sprintf("正在退出并安装 v%s，稍后自动重启...", ver)
	st := u.status
	st.RunningBrowsers = runningBrowsers
	u.mu.Unlock()
	go func() {
		time.Sleep(150 * time.Millisecond)
		mygo.App.Quit()
	}()
	return st, nil
}

func verifyFileSHA256(filePath string, expectedBytes int64, expectedHex string) error {
	info, err := os.Stat(filePath)
	if err != nil {
		return err
	}
	if !info.Mode().IsRegular() || info.Size() != expectedBytes {
		return errors.New("更新包文件大小不匹配")
	}
	f, err := os.Open(filePath)
	if err != nil {
		return err
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return err
	}
	if hex.EncodeToString(h.Sum(nil)) != strings.ToLower(expectedHex) {
		return errors.New("更新包 SHA-256 摘要不匹配")
	}
	return nil
}
