package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/egoist/mygo"
)

// The sidecar receives one request at a time over private pipes. Download
// requests return immediately so status queries can report their progress.
type cacheDirectoryGrant struct{ token, directory string }

type hostClient struct {
	cacheGrant      atomic.Pointer[cacheDirectoryGrant]
	backend         string
	token           atomic.Value
	mu              sync.Mutex
	cmd             *exec.Cmd
	input           io.WriteCloser
	replies         *json.Decoder
	serial          uint64
	closed          atomic.Bool
	hasNativeLaunch atomic.Bool
	preparingQuit   atomic.Bool
	active          atomic.Pointer[os.Process]
}

const localAPIPortEnv = "FINGERBOX_LOCAL_API_PORT"

func localAPIPortSetting() string {
	if port, configured := os.LookupEnv(localAPIPortEnv); configured {
		return port
	}
	return "54345"
}

func localAPICanListen(setting string) bool {
	port, err := strconv.ParseUint(strings.TrimPrefix(setting, "+"), 10, 16)
	return err == nil && port != 0
}

// Electron shortcuts may specify the app data root that contains BrowserCache.
func browserDataDirectory(args []string) (string, error) {
	var override string
	for i := 0; i < len(args); i++ {
		arg := args[i]
		if arg == "--" {
			break
		}
		if value, ok := strings.CutPrefix(arg, "--user-data-dir="); ok {
			override = value
		} else if arg == "--user-data-dir" {
			if i+1 >= len(args) || strings.HasPrefix(args[i+1], "--") {
				return "", errors.New("启动参数 --user-data-dir 缺少目录")
			}
			i++
			override = args[i]
		} else {
			continue
		}
		if override == "" {
			return "", errors.New("启动参数 --user-data-dir 缺少目录")
		}
	}
	if override != "" {
		return filepath.Abs(override)
	}
	dir, err := os.UserConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "FingerBox"), nil
}

func (h *hostClient) start() error {
	resources, err := mygo.App.Path(mygo.PathResources)
	if err != nil {
		return err
	}
	data, err := browserDataDirectory(os.Args[1:])
	if err != nil {
		return err
	}
	name := "fingerbox-host"
	if runtime.GOOS == "windows" {
		name += ".exe"
	}
	cmd := exec.Command(filepath.Join(resources, "bin", name))
	configureChild(cmd)
	cmd.Env = append(os.Environ(), "FINGERBOX_RESOURCES_DIR="+resources, "FINGERBOX_DATA_DIR="+data)
	cmd.Env = append(cmd.Env, "FINGERBOX_BACKEND_URL="+h.backend)
	cmd.Stderr = os.Stderr
	input, err := cmd.StdinPipe()
	if err != nil {
		return err
	}
	output, err := cmd.StdoutPipe()
	if err != nil {
		input.Close()
		return err
	}
	if err = cmd.Start(); err != nil {
		input.Close()
		output.Close()
		return err
	}
	h.cmd, h.input, h.replies = cmd, input, json.NewDecoder(output)
	return nil
}
func (h *hostClient) stop() {
	if h.cmd == nil {
		return
	}
	h.input.Close()
	cmd := h.cmd
	timer := time.AfterFunc(3*time.Second, func() { _ = cmd.Process.Kill() })
	_ = cmd.Wait()
	timer.Stop()
	h.cmd = nil
}

const hostShutdownGrace = 3 * time.Second

func (h *hostClient) close() {
	h.closed.Store(true)
	// A request can be blocked reading a reply while holding mu. Give it
	// time to finish, then interrupt only our own child so the read returns.
	timer := time.AfterFunc(hostShutdownGrace, func() {
		if process := h.active.Load(); process != nil {
			_ = process.Kill()
		}
	})
	defer timer.Stop()
	h.mu.Lock()
	defer h.mu.Unlock()
	h.stop()
}
func (h *hostClient) invoke(method string, params map[string]any) (map[string]any, error) {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.closed.Load() {
		return nil, errors.New("本机后台正在退出")
	}
	switch method {
	case "nativeOpenExisting", "nativeQueueOpen", "nativeQueueOpenOrdinary", "nativeRunRpa":
		if h.preparingQuit.Load() {
			return nil, errors.New("客户端正在关闭浏览器窗口")
		}
		h.hasNativeLaunch.Store(true)
	}
	if h.cmd == nil {
		if err := h.start(); err != nil {
			return nil, fmt.Errorf("本机后台启动失败: %w", err)
		}
	}
	h.active.Store(h.cmd.Process)
	defer h.active.Store(nil)
	// close may have started during child creation.
	if h.closed.Load() {
		return nil, errors.New("本机后台正在退出")
	}
	h.serial++
	id := strconv.FormatUint(h.serial, 10)
	cmd := h.cmd
	timeout := 30 * time.Second
	token, _ := h.token.Load().(string)
	request := map[string]any{"id": id, "method": method, "params": params, "logged_in": token != "", "session": token}
	if grant := h.cacheGrant.Load(); grant != nil && grant.token == token {
		request["cache_grant"] = grant.directory
	}
	switch method {
	case "nativePrepareQuit":
		timeout = 0 // Rust closes the owned processes and confirms their exits.
	case "nativeResetOpening":
		timeout = 0 // Reconnecting windows uses the Rust service request deadlines.
	case "fetchExternalLocalApi", "deepCaptureExternalProfiles", "checkAgent", "checkProxyById":
		timeout = 0 // The Rust diagnostic and each HTTP request have their own deadlines.
	case "syncStatus", "syncStart", "syncStop", "syncPause", "syncInputText", "syncTabsAction", "runRpaTask", "stopRpaTask":
		timeout = 0 // CDP sync and RPA commands manage their own deadlines.
	case "nativeRunRpa", "nativeRpaProgress", "nativeStopRpa", "nativeManualTabs",
		"nativePreviewMasterTab", "nativeApplyMasterTab", "nativeInsertSyncText":
		timeout = 0 // Each Rust service request has its own deadline.
	case "nativeQueueOpenOrdinary":
		timeout = 0 // Same cancellation and backend deadlines as the regular opening queue.
	case "nativeListOpened", "nativeActivateOpened", "nativeOpenUrls", "nativeSyncStatus", "nativeStartSync", "nativeStopSync", "nativePauseSync", "nativeArrangeSyncTargets", "cloudSyncPush", "cloudSyncPull", "nativeQueueOpen", "nativeOpeningProgress", "nativeStopOpening", "nativeOpenExisting", "nativeCloseWindow", "nativeCloseAllWindows", "nativeBringToFront", "arrangeFlexable", "arrangeCustom", "exportLiveCookies":
		timeout = 0 // Each native operation bounds its wait; a timeout here would orphan other running windows.
	case "fetchStoreExtension", "inspectExtensionDir":
		timeout = 2 * time.Minute
	case "clearCache", "clearAllLocalCache", "autoCleanOldCache", "deleteProfiles", "deleteRecycledProfiles", "emptyRecycleBin":
		// A cache operation may walk a large tree. Closing the shell still
		// terminates the child, but a request deadline must not interrupt it.
		timeout = 0
	}
	if timeout > 0 {
		timer := time.AfterFunc(timeout, func() { _ = cmd.Process.Kill() })
		defer timer.Stop()
	}
	if err := json.NewEncoder(h.input).Encode(request); err != nil {
		h.stop()
		return nil, err
	}
	var response struct {
		ID     string         `json:"id"`
		Result map[string]any `json:"result"`
		Error  *struct {
			Message string `json:"message"`
		} `json:"error"`
	}
	if err := h.replies.Decode(&response); err != nil {
		h.stop()
		return nil, fmt.Errorf("本机后台连接中断: %w", err)
	}
	if response.ID != id {
		h.stop()
		return nil, errors.New("本机后台响应序号不匹配")
	}
	if response.Error != nil {
		return nil, errors.New(response.Error.Message)
	}
	return response.Result, nil
}
