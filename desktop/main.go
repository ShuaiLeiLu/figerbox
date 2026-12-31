package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/egoist/mygo"
)

type Shell struct {
	host            hostClient
	updaterMu       sync.Mutex
	updater         *appUpdater
	authMu          sync.RWMutex
	authGeneration  uint64
	chosenCacheDir  string
	pickedFile      string
	trayAction      atomic.Bool
	tray            *mygo.Tray // main thread only
	settingsMu      sync.Mutex
	windowBehavior  windowBehavior
	pickerMu        sync.Mutex
	pickedDirectory string
	rpaSchedMu      sync.Mutex
	rpaSchedCancel  context.CancelFunc
}

func (s *Shell) GetBackendUrl() string         { return s.host.backend }
func (s *Shell) SetBackendUrl(_ string) string { return s.host.backend }
func (s *Shell) GetBackendPort() (int, error) {
	u, err := url.Parse(s.host.backend)
	if err != nil || u.Host == "" {
		return 0, errors.New("服务地址无效")
	}
	if u.Port() != "" {
		return strconv.Atoi(u.Port())
	}
	if u.Scheme == "https" {
		return 443, nil
	}
	return 80, nil
}
func (s *Shell) SetAuthToken(token string) (bool, error) {
	s.authMu.Lock()
	defer s.authMu.Unlock()
	previous, _ := s.host.token.Load().(string)
	changed := previous != token
	if changed {
		s.authGeneration++
		s.chosenCacheDir = ""
		s.host.cacheGrant.Store(nil)
		s.pickedFile = ""
	}
	s.host.token.Store(token)
	if changed && s.host.hasNativeLaunch.Load() {
		if _, err := s.host.invoke("nativeResetOpening", nil); err != nil {
			return false, err
		}
	}
	if localAPIPortSetting() != "0" {
		_, err := s.host.invoke("getLocalApiStatus", nil)
		return err == nil, err
	}
	return true, nil
}

func backendAddress() (string, error) {
	resources, err := mygo.App.Path(mygo.PathResources)
	if err != nil {
		return "", err
	}
	data, err := os.ReadFile(filepath.Join(resources, "production.json"))
	if err != nil {
		return "", err
	}
	var config struct {
		BackendURL string `json:"backendUrl"`
	}
	if err = json.Unmarshal(data, &config); err != nil {
		return "", err
	}
	u, err := url.Parse(config.BackendURL)
	if err != nil || u.Host == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || (u.Scheme != "http" && u.Scheme != "https") {
		return "", errors.New("安装包中的服务地址无效")
	}
	return strings.TrimRight(u.String(), "/"), nil
}

func (s *Shell) Minimize(ctx context.Context)       { mygo.CallerWindow(ctx).Minimize() }
func (s *Shell) ToggleMaximize(ctx context.Context) { mygo.CallerWindow(ctx).ToggleMaximize() }
func (s *Shell) Close(ctx context.Context) {
	if runtime.GOOS == "darwin" && !s.trayAction.Load() {
		mygo.App.Quit()
		return
	}
	mygo.CallerWindow(ctx).Close()
}

func pick(ctx context.Context, path string, directory bool) (string, error) {
	paths, err := mygo.Dialog.Open(mygo.OpenDialogOptions{Parent: mygo.CallerWindow(ctx), DefaultPath: path, Directory: directory})
	if err != nil || len(paths) == 0 {
		return "", err
	}
	return paths[0], nil
}
func (s *Shell) OpenDirectory(ctx context.Context, path string) (string, error) {
	selected, err := pick(ctx, path, true)
	s.pickerMu.Lock()
	s.pickedDirectory = selected
	s.pickerMu.Unlock()
	return selected, err
}

func (s *Shell) ChooseCacheDirectory(ctx context.Context) (string, error) {
	s.authMu.RLock()
	generation, previous := s.authGeneration, s.chosenCacheDir
	s.authMu.RUnlock()
	// The initial location is local picker history, never a remote team setting.
	selected, err := pick(ctx, previous, true)
	if err != nil || selected == "" {
		return "", err
	}
	s.authMu.Lock()
	defer s.authMu.Unlock()
	if generation != s.authGeneration {
		return "", errors.New("会话已切换，请重新选择缓存目录")
	}
	s.chosenCacheDir = selected
	token, _ := s.host.token.Load().(string)
	s.host.cacheGrant.Store(&cacheDirectoryGrant{token: token, directory: selected})
	if localAPICanListen(localAPIPortSetting()) {
		if _, err := s.host.invoke("getLocalApiStatus", nil); err != nil {
			return "", err
		}
	}
	return selected, nil
}
func (s *Shell) InspectExtensionDir(path string) (map[string]any, error) {
	s.pickerMu.Lock()
	allowed := path != "" && path == s.pickedDirectory
	s.pickedDirectory = ""
	s.pickerMu.Unlock()
	if !allowed {
		return nil, errors.New("请在文件选择器中重新选择扩展目录")
	}
	return s.host.invoke("inspectExtensionDir", map[string]any{"path": path})
}
func (s *Shell) OpenFile(ctx context.Context, path string) (string, error) {
	s.authMu.RLock()
	generation := s.authGeneration
	s.authMu.RUnlock()
	selected, err := pick(ctx, path, false)
	s.authMu.Lock()
	defer s.authMu.Unlock()
	if generation != s.authGeneration {
		return "", errors.New("登录会话已切换，请重新选择文件")
	}
	s.pickedFile = selected
	return selected, err
}
func (s *Shell) AppMeta() map[string]string {
	platform, arch := runtime.GOOS, runtime.GOARCH
	if platform == "windows" {
		platform = "win32"
	}
	if arch == "amd64" {
		arch = "x64"
	}
	return map[string]string{"version": mygo.App.Version(), "platform": platform, "arch": arch, "osRelease": osRelease(), "electronVersion": ""}
}
func (s *Shell) OpenExternal(raw string) (bool, error) {
	u, err := url.Parse(raw)
	if err != nil || u.Host == "" || (u.Scheme != "https" && u.Scheme != "http") {
		return false, nil
	}
	err = mygo.Shell.OpenExternal(u.String())
	return err == nil, err
}

type Settings struct {
	OpenAtLogin    *bool  `json:"openAtLogin"`
	CloseAction    string `json:"closeAction"`
	SoftwareLaunch string `json:"softwareLaunch"`
}

func (s *Shell) ApplySettings(ctx context.Context, cfg Settings) (bool, error) {
	s.settingsMu.Lock()
	defer s.settingsMu.Unlock()
	next, err := s.windowBehavior.updated(cfg)
	if err != nil {
		return false, err
	}
	if cfg.OpenAtLogin != nil && mygo.App.OpenAtLogin() != *cfg.OpenAtLogin {
		if err := mygo.App.SetOpenAtLogin(*cfg.OpenAtLogin); err != nil {
			return false, err
		}
	}
	if next != s.windowBehavior {
		dir, err := mygo.App.Path(mygo.PathUserData)
		if err != nil {
			return false, err
		}
		if err := next.save(dir); err != nil {
			return false, err
		}
		s.windowBehavior = next
		s.trayAction.Store(next.CloseAction == "tray")
	}
	if cfg.CloseAction == "tray" && runtime.GOOS == "windows" {
		win := mygo.CallerWindow(ctx)
		mygo.RunOnMain(func() { s.ensureTray(win) })
	}
	return true, nil
}

func showWindow(win *mygo.Window) {
	if win.IsMinimized() {
		win.Restore()
	}
	win.Show()
	win.Focus()
}

func (s *Shell) ensureTray(win *mygo.Window) bool {
	if s.tray != nil {
		return true
	}
	dir, _ := mygo.App.Path(mygo.PathResources)
	icon, _ := os.ReadFile(filepath.Join(dir, "icon.png"))
	show := func() { showWindow(win) }
	tray, err := mygo.NewTray(mygo.TrayOptions{
		ToolTip: "智纹浏览器 FingerBox", Icon: icon,
		Menu: mygo.NewMenu([]*mygo.MenuItem{
			{Label: "显示主窗口", Click: func(*mygo.MenuItem, *mygo.Window) { show() }},
			{Label: "退出", Role: mygo.RoleQuit},
		}),
	})
	if err != nil {
		log.Printf("系统托盘不可用: %v", err)
		return false
	}
	s.tray = tray
	bindTrayActivation(tray, show)
	return true
}
func (s *Shell) Invoke(method string, params map[string]any) (map[string]any, error) {
	switch method {
	case "fetchExternalLocalApi", "deepCaptureExternalProfiles", "detectExternalBrowsers", "checkAgent", "checkProxyById", "nativeListOpened", "nativeActivateOpened", "nativeOpenUrls", "nativeSyncStatus", "nativeStartSync", "nativeStopSync", "nativePauseSync", "nativeArrangeSyncTargets", "arrangeFlexable", "arrangeCustom", "getLocalProfileCookie", "saveLocalProfileCookie", "backupLocalProfileCookie", "restoreLocalProfileCookie", "exportLiveCookies", "syncStatus", "syncStart", "syncStop", "syncPause", "syncInputText", "syncTabsAction", "stopRpaTask":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, params)
	case "runRpaTask":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		merged := map[string]any{"task": params["task"], "chosenCacheDir": s.chosenCacheDir}
		return s.host.invoke(method, merged)
	case "mcpCallTool":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		merged := map[string]any{
			"name":           params["name"],
			"arguments":      params["arguments"],
			"chosenCacheDir": s.chosenCacheDir,
		}
		return s.host.invoke(method, merged)
	case "agentStartTurn":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		merged := map[string]any{
			"prompt":         params["prompt"],
			"threadId":       params["threadId"],
			"windowIds":      params["windowIds"],
			"chosenCacheDir": s.chosenCacheDir,
		}
		return s.host.invoke(method, merged)
	case "nativeRunRpa", "nativeRpaProgress", "nativeStopRpa":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, map[string]any{"id": params["id"], "runId": params["runId"], "browserIds": params["browserIds"], "chosenCacheDir": s.chosenCacheDir})
	case "nativeManualTabs", "nativePreviewMasterTab", "nativeApplyMasterTab", "nativeInsertSyncText":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, params)
	case "nativeQueueOpenOrdinary":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, map[string]any{"id": params["id"]})
	case "clearCookies", "cloudSyncPush", "cloudSyncPull", "nativeQueueOpen", "nativeOpeningProgress", "nativeStopOpening", "nativeOpenExisting", "nativeCloseWindow", "nativeCloseAllWindows", "nativeBringToFront":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, map[string]any{"id": params["id"], "ids": params["ids"], "ticket": params["ticket"], "args": params["args"], "chosenCacheDir": s.chosenCacheDir})
	case "clearCache", "clearAllLocalCache", "autoCleanOldCache", "deleteProfiles", "deleteRecycledProfiles", "emptyRecycleBin":
		s.authMu.RLock()
		defer s.authMu.RUnlock()
		return s.host.invoke(method, map[string]any{"ids": params["ids"], "exceptExtensions": params["exceptExtensions"], "days": params["days"], "chosenCacheDir": s.chosenCacheDir})
	case "setKernelPath":
		s.authMu.Lock()
		defer s.authMu.Unlock()
		path, _ := params["kernelPath"].(string)
		result, err := s.host.invoke(method, map[string]any{"kernelPath": path, "picked": path != "" && path == s.pickedFile})
		if err == nil {
			s.pickedFile = ""
		}
		return result, err
	case "kernelStatus", "downloadKernel", "deleteKernel", "fetchStoreExtension", "getLocalApiStatus", "mcpInfo", "mcpListTools", "mcpDetectClients", "mcpInstallClients", "mcpUninstallClient", "agentGetConfig", "agentSaveConfig", "agentListThreads", "agentGetThread", "agentDeleteThread", "agentGetMemory", "agentSaveMemory", "agentClearMemory", "agentListMemories", "agentPollRun", "agentRespondGate", "agentStopRun":
		return s.host.invoke(method, params)
	default:
		return nil, errors.New("本机后台尚未支持此操作")
	}
}

func (s *Shell) ensureUpdater() *appUpdater {
	s.updaterMu.Lock()
	defer s.updaterMu.Unlock()
	if s.updater != nil {
		return s.updater
	}
	resources, _ := mygo.App.Path(mygo.PathResources)
	userData, _ := mygo.App.Path(mygo.PathUserData)
	exePath, _ := os.Executable()
	if resolved, err := filepath.EvalSymlinks(exePath); err == nil {
		exePath = resolved
	}
	s.updater = newAppUpdater(mygo.App.Version(), resources, userData, exePath)
	return s.updater
}

func (s *Shell) runningBrowsersCount() int {
	token, _ := s.host.token.Load().(string)
	if token == "" || !s.host.hasNativeLaunch.Load() {
		return 0
	}
	res, err := s.host.invoke("nativeListOpened", nil)
	if err != nil {
		return 0
	}
	if list, ok := res["windows"].([]any); ok {
		return len(list)
	}
	return 0
}

func (s *Shell) GetAppUpdateStatus() AppUpdateStatus {
	return s.ensureUpdater().getStatus(s.runningBrowsersCount())
}

func (s *Shell) CheckAppUpdate() (AppUpdateStatus, error) {
	return s.ensureUpdater().check(s.runningBrowsersCount())
}

func (s *Shell) DownloadAppUpdate() (AppUpdateStatus, error) {
	return s.ensureUpdater().download(s.runningBrowsersCount())
}

func (s *Shell) ApplyAppUpdate(force bool) (AppUpdateStatus, error) {
	return s.ensureUpdater().apply(s.runningBrowsersCount(), force)
}

func (s *Shell) DeferAppUpdate() AppUpdateStatus {
	return s.ensureUpdater().deferInstall(s.runningBrowsersCount())
}

func runUpdaterCLIIfRequested() bool {
	if len(os.Args) < 2 {
		return false
	}
	switch os.Args[1] {
	case "--version":
		fmt.Println(mygo.App.Version())
		return true
	case "--check-update-json", "--apply-update-json":
		exePath, _ := os.Executable()
		if resolved, err := filepath.EvalSymlinks(exePath); err == nil {
			exePath = resolved
		}
		resources := filepath.Dir(exePath)
		if runtime.GOOS == "darwin" {
			candidate := filepath.Clean(filepath.Join(filepath.Dir(exePath), "..", "Resources"))
			if info, err := os.Stat(candidate); err == nil && info.IsDir() {
				resources = candidate
			}
		}
		userData := os.Getenv("FINGERBOX_UPDATE_DATA_DIR")
		if userData == "" {
			if dir, err := os.UserConfigDir(); err == nil {
				userData = filepath.Join(dir, "FingerBox")
			}
		}
		u := newAppUpdater(mygo.App.Version(), resources, userData, exePath)
		status, err := u.check(0)
		if err == nil && os.Args[1] == "--apply-update-json" && (status.State == "available" || status.State == "ready") {
			status, err = u.download(0)
			if err == nil {
				status, err = u.apply(0, true)
			}
		}
		out := map[string]any{"status": status}
		if err != nil {
			out["error"] = err.Error()
		}
		_ = json.NewEncoder(os.Stdout).Encode(out)
		if err != nil {
			os.Exit(1)
		}
		return true
	default:
		return false
	}
}

func main() {
	if runUpdaterCLIIfRequested() {
		return
	}
	if !mygo.App.RequestSingleInstanceLock() {
		return
	}
	shell := &Shell{}
	mygo.Bind(shell)
	var quitting atomic.Bool
	mygo.App.OnBeforeQuit(func(event *mygo.QuitEvent) {
		if event.SessionEnding {
			quitting.Store(true)
			return
		}
		if quitting.Load() || !shell.host.hasNativeLaunch.Load() {
			quitting.Store(true)
			return
		}
		event.PreventDefault()
		if !shell.host.preparingQuit.CompareAndSwap(false, true) {
			return
		}
		go func() {
			if _, err := shell.host.invoke("nativePrepareQuit", nil); err != nil {
				shell.host.preparingQuit.Store(false)
				mygo.Dialog.Error("未能确认所有窗口已关闭", err.Error())
				return
			}
			quitting.Store(true)
			mygo.App.Quit()
		}()
	})
	mygo.App.OnQuit(func() {
		shell.stopRpaScheduler()
		shell.host.close()
	})
	mygo.App.WhenReady(func() {
		if !mygo.WebViewAvailable() {
			var recovery string
			switch runtime.GOOS {
			case "windows":
				recovery = "请安装或修复 Microsoft Edge WebView2 Runtime，再重新打开客户端。离线环境可使用管理员提供的独立安装包。"
			case "linux":
				recovery = "请安装 WebKitGTK 4.1 运行库，再重新打开客户端。"
			default:
				recovery = "请检查系统的 WKWebView 组件并更新或修复 macOS，再重新打开客户端。"
			}
			mygo.Dialog.Error("无法启动管理界面", recovery)
			mygo.App.Quit()
			return
		}
		backend, err := backendAddress()
		if err != nil {
			log.Printf("无法读取服务配置：%v", err)
			mygo.Dialog.Error("无法读取安装包中的服务配置", "请重新安装完整的客户端后重试。")
			mygo.App.Quit()
			return
		}
		shell.host.backend = backend
		shell.startRpaScheduler()
		if setting := localAPIPortSetting(); setting != "0" {
			if localAPICanListen(setting) {
				shell.host.hasNativeLaunch.Store(true)
			}
			go func() {
				if _, err := shell.host.invoke("getLocalApiStatus", nil); err != nil {
					log.Printf("本机状态服务启动失败：%v", err)
				}
			}()
		}
		var behavior windowBehavior
		if dir, err := mygo.App.Path(mygo.PathUserData); err == nil {
			if behavior, err = loadWindowBehavior(dir); err != nil {
				log.Printf("无法读取本机窗口设置：%v", err)
			}
		}
		shell.windowBehavior = behavior
		shell.trayAction.Store(behavior.CloseAction == "tray")
		startHidden := behavior.SoftwareLaunch == "tray"
		workArea := mygo.Screen.PrimaryDisplay().WorkArea
		win := mygo.NewWindow(mygo.WindowOptions{
			Title: "智纹浏览器", URL: "/?host=mygo",
			Width: max(900, min(1360, workArea.Width-80)), Height: max(560, min(840, workArea.Height-40)),
			MinWidth: 900, MinHeight: 560, UseContentSize: true,
			TitleBarStyle: mygo.TitleBarHidden, TitleBarHeight: 46,
			Hidden: true, Maximized: behavior.SoftwareLaunch == "maximized",
		})
		if !startHidden {
			win.OnReadyToShow(func() {
				if !quitting.Load() && !win.IsDestroyed() {
					win.Show()
				}
			})
		}
		win.Page().OnWillNavigate(func(e *mygo.NavigateEvent) {
			u, err := url.Parse(e.URL)
			if err != nil || !(u.Scheme == "mygo" && u.Host == "localhost" || u.Scheme == "http" && u.Host == "mygo.localhost") {
				e.PreventDefault()
			}
		})
		win.Page().SetWindowOpenHandler(func(request mygo.WindowOpenRequest) *mygo.WindowOptions {
			if request.UserInitiated {
				go shell.OpenExternal(request.URL)
			}
			return nil
		})
		mygo.App.OnSecondInstance(func([]string, string) { showWindow(win) })
		if runtime.GOOS == "darwin" {
			mygo.App.OnActivate(func(visible bool) {
				if !visible && !quitting.Load() && !win.IsDestroyed() {
					showWindow(win)
				}
			})
		}
		if runtime.GOOS != "windows" || startHidden || shell.trayAction.Load() {
			if !shell.ensureTray(win) && startHidden {
				win.Show()
			}
		}
		win.OnClose(func(e *mygo.CloseEvent) {
			if quitting.Load() {
				return
			}
			if runtime.GOOS == "darwin" || (shell.trayAction.Load() && shell.ensureTray(win)) {
				e.PreventDefault()
				win.Hide()
			} else if shell.host.hasNativeLaunch.Load() {
				e.PreventDefault()
				mygo.App.Quit()
			}
		})
	})
	if err := mygo.App.Run(); err != nil {
		log.Fatal(err)
	}
}
