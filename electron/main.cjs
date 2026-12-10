const { app, BrowserWindow, ipcMain, dialog, screen, Tray, Menu, shell } = require('electron');
const path = require('path');
const fs = require('fs');
const os = require('os');
const http = require('http');
const https = require('https');
const { HostBrowserManager } = require('./host-browser.cjs');
const { DesktopBridge } = require('./desktop-bridge.cjs');
const { DesktopLocalApiServer } = require('./local-api.cjs');
const {
  detectExternalBrowsers,
  fetchExternalLocalApi,
  deepCaptureExternalProfiles,
} = require('./external-import.cjs');
const production = app.isPackaged
  ? require('../dist-renderer/production.json')
  : require('../config/production.json');

const APP_ROOT = path.resolve(__dirname, '..');
const BACKEND_URL = (
  app.isPackaged
    ? production.backendUrl
    : process.env.BIT_BACKEND_URL || production.backendUrl
).replace(/\/+$/, '');

let mainWindow = null;
let tray = null;
let closeAction = 'exit'; // 'exit' | 'tray'
let hostBrowser = null;
let desktopBridge = null;
let localApiServer = null;
let isQuitting = false;

function ensureTray() {
  if (tray || process.platform !== 'win32') return;
  const iconPath = path.join(APP_ROOT, 'build', 'icon.ico');
  if (!fs.existsSync(iconPath)) return;
  tray = new Tray(iconPath);
  tray.setToolTip('智纹浏览器 FingerBox');
  const menu = Menu.buildFromTemplate([
    {
      label: '显示主窗口',
      click: () => {
        if (mainWindow) {
          mainWindow.show();
          mainWindow.focus();
        }
      },
    },
    {
      label: '退出',
      click: () => {
        isQuitting = true;
        app.quit();
      },
    },
  ]);
  tray.setContextMenu(menu);
  tray.on('double-click', () => {
    if (mainWindow) {
      mainWindow.show();
      mainWindow.focus();
    }
  });
}

const userDataDir = app.commandLine.getSwitchValue('user-data-dir');
app.setPath('userData', userDataDir ? path.resolve(userDataDir) : path.join(app.getPath('appData'), 'FingerBox'));

function checkDockerBackendHealth() {
  return new Promise((resolve) => {
    const transport = BACKEND_URL.startsWith('https:') ? https : http;
    const req = transport.get(`${BACKEND_URL}/health`, { timeout: 2000 }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        if (res.statusCode !== 200) return resolve(false);
        try {
          const parsed = JSON.parse(Buffer.concat(chunks).toString('utf8'));
          resolve(Boolean(parsed.success && parsed.data && parsed.data.service === 'bitbrowser-lite-rust'));
        } catch {
          resolve(false);
        }
      });
    });
    req.on('error', () => resolve(false));
    req.on('timeout', () => {
      req.destroy();
      resolve(false);
    });
  });
}

async function waitForDockerBackend(maxWaitMs = 8000) {
  const deadline = Date.now() + maxWaitMs;
  while (Date.now() < deadline) {
    if (await checkDockerBackendHealth()) return true;
    await new Promise((r) => setTimeout(r, 500));
  }
  return false;
}

function createMainWindow() {
  // Mirror BitBrowser XA() exact window geometry
  const workArea = screen.getPrimaryDisplay().workAreaSize;
  const width = Math.min(1360, workArea.width - 80);
  const height = Math.min(840, workArea.height - 40);

  const iconFile = process.platform === 'win32' ? 'icon.ico' : 'icon.png';
  const iconCandidate = path.join(APP_ROOT, 'build', iconFile);
  const iconPath = fs.existsSync(iconCandidate)
    ? iconCandidate
    : fs.existsSync(path.join(APP_ROOT, 'build', 'icon.ico'))
    ? path.join(APP_ROOT, 'build', 'icon.ico')
    : undefined;

  mainWindow = new BrowserWindow({
    title: '智纹浏览器',
    width,
    height,
    minWidth: 900,
    minHeight: 560,
    useContentSize: true,
    frame: false,
    icon: iconPath,
    backgroundColor: '#f5f5f7',
    show: false,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false,
      preload: path.join(__dirname, 'preload.cjs'),
    },
  });

  const devUrl = app.isPackaged ? undefined : process.env.VITE_DEV_SERVER_URL;
  if (devUrl) {
    mainWindow.loadURL(devUrl);
  } else {
    mainWindow.loadFile(path.join(APP_ROOT, 'dist-renderer', 'index.html'));
  }

  mainWindow.once('ready-to-show', () => {
    mainWindow.show();
  });

  mainWindow.on('closed', () => {
    mainWindow = null;
  });
}

let currentBackendUrl = BACKEND_URL;

function setupIpc() {
  ipcMain.handle('get-backend-url', () => currentBackendUrl);
  ipcMain.handle('get-backend-port', () => {
    const { port, protocol } = new URL(currentBackendUrl);
    return Number(port || (protocol === 'https:' ? 443 : 80));
  });
  ipcMain.handle('set-backend-url', (_e, url) => {
    if (!app.isPackaged && url && typeof url === 'string') {
      const nextUrl = url.replace(/\/+$/, '');
      if (nextUrl !== currentBackendUrl) desktopBridge?.stop();
      currentBackendUrl = nextUrl;
      hostBrowser && hostBrowser.setBackendUrl(currentBackendUrl);
    }
    return currentBackendUrl;
  });
  ipcMain.handle('set-auth-token', (_e, token, switchingAccount) => {
    const activatingSession = token && token !== hostBrowser?.authToken;
    if ((switchingAccount || activatingSession) && (hostBrowser?.opening.size || hostBrowser?.running.size || hostBrowser?.closing.size)) {
      throw new Error('请先关闭本机浏览器窗口，待窗口操作结束后再切换账号');
    }
    hostBrowser && hostBrowser.setAuthToken(token || '');
    desktopBridge?.update(currentBackendUrl, hostBrowser.authToken);
    return true;
  });

  // Window chrome controls
  ipcMain.on('win-minimize', () => mainWindow && mainWindow.minimize());
  ipcMain.on('win-toggle-maximize', () => {
    if (!mainWindow) return;
    if (mainWindow.isMaximized()) mainWindow.unmaximize();
    else mainWindow.maximize();
  });
  ipcMain.on('win-close', () => {
    if (closeAction === 'tray' && mainWindow) {
      ensureTray();
      mainWindow.hide();
    } else {
      isQuitting = true;
      app.quit();
    }
  });

  // File/dir dialogs
  ipcMain.handle('select-directory', async (_e, defaultPath) => {
    const res = await dialog.showOpenDialog(mainWindow, {
      properties: ['openDirectory'],
      defaultPath: defaultPath || undefined,
    });
    return res.canceled ? null : res.filePaths[0];
  });
  ipcMain.handle('select-file', async (_e, defaultPath) => {
    const res = await dialog.showOpenDialog(mainWindow, {
      properties: ['openFile'],
      filters: [{ name: 'Chromium Executable', extensions: ['exe'] }],
      defaultPath: defaultPath || undefined,
    });
    return res.canceled ? null : res.filePaths[0];
  });

  // Host-side Chromium 148 GUI operations (all data/fingerprint/CRUD lives in Docker Rust backend)
  ipcMain.handle('host-open-browser', (_e, id, args) => hostBrowser.openBrowser(id, args || []));
  ipcMain.handle('host-batch-open-browsers', (_e, ids) => hostBrowser.batchOpenBrowsers(ids || []));
  ipcMain.handle('host-stop-opening-browser', (_e, id) => hostBrowser.stopOpeningBrowser(id));
  ipcMain.handle('host-close-browser', (_e, id) => hostBrowser.closeBrowser(id));
  ipcMain.handle('host-close-all-browsers', () => hostBrowser.closeAllBrowsers());
  ipcMain.handle('host-bring-to-front', (_e, id) => hostBrowser.bringToFront(id));
  ipcMain.handle('host-clear-cache', (_e, ids, exceptExtensions) =>
    hostBrowser.clearCache(ids || [], Boolean(exceptExtensions))
  );
  ipcMain.handle('host-clear-cookies', (_e, ids) => hostBrowser.clearCookies(ids || []));
  ipcMain.handle('host-arrange-flexable', (_e, seqlist, orderBy) =>
    hostBrowser.arrangeFlexable(seqlist || [], orderBy || 'asc')
  );
  ipcMain.handle('host-arrange-custom', (_e, payload) => hostBrowser.arrangeCustom(payload || {}));
  ipcMain.handle('host-kernel-status', () => hostBrowser.getKernelStatus());
  ipcMain.handle('host-kernel-set-path', (_e, p) => hostBrowser.setKernelPath(p));
  ipcMain.handle('host-kernel-download', (_e, version) => hostBrowser.startDownloadKernel(version));
  ipcMain.handle('host-kernel-delete', (_e, version) => hostBrowser.deleteKernelVersion(version));
  ipcMain.handle('host-inspect-extension-dir', (_e, dirPath) => hostBrowser.inspectLocalExtensionDir(dirPath));
  ipcMain.handle('host-fetch-store-extension', (_e, url) => hostBrowser.fetchChromeStoreExtension(url));
  ipcMain.handle('apply-app-settings', (_e, cfg) => {
    if (cfg && typeof cfg.openAtLogin === 'boolean') {
      try {
        app.setLoginItemSettings({ openAtLogin: cfg.openAtLogin });
      } catch {}
    }
    if (cfg && (cfg.closeAction === 'tray' || cfg.closeAction === 'exit')) {
      closeAction = cfg.closeAction;
      if (closeAction === 'tray') ensureTray();
    }
    return true;
  });
  ipcMain.handle('host-clear-all-cache', () => hostBrowser.clearAllLocalCache());
  ipcMain.handle('host-auto-clean-cache', (_e, days) => hostBrowser.autoCleanOldCache(Number(days) || 0));
  // 1-to-N Window Synchronizer IPC
  ipcMain.handle('sync-opened-windows', () => hostBrowser.getOpenedWindows());
  ipcMain.handle('sync-status', () => hostBrowser.getSyncStatus());
  ipcMain.handle('sync-start', (_e, opts) => hostBrowser.startSync(opts || {}));
  ipcMain.handle('sync-stop', () => hostBrowser.stopSync());
  ipcMain.handle('sync-pause', (_e, paused) => hostBrowser.togglePauseSync(Boolean(paused)));
  ipcMain.handle('sync-input-text', (_e, opts) => hostBrowser.syncInputText(opts || {}));
  ipcMain.handle('sync-tabs-action', (_e, opts) => hostBrowser.syncTabsAction(opts || {}));
  // Step 10: RPA & Profile Cloud Sync IPC
  ipcMain.handle('rpa-run-task', (_e, task) => hostBrowser.runRpaTask(task));
  ipcMain.handle('rpa-stop-task', (_e, taskId) => hostBrowser.stopRpaTask(taskId));
  ipcMain.handle('cloud-sync-push', (_e, profileId) => hostBrowser.pushProfileSync(profileId));
  ipcMain.handle('cloud-sync-pull', (_e, profileId) => hostBrowser.pullProfileSync(profileId));
  // Host-side proxy connectivity & GeoIP check (supports local 127.0.0.1:7890 / Clash / LAN proxies)
  ipcMain.handle('host-check-agent', (_e, payload) => hostBrowser.checkProxyHost(payload || {}));
  ipcMain.handle('host-check-proxy-by-id', (_e, id) => hostBrowser.checkProxyByIdHost(id));
  // External fingerprint browser detection & Local API migration
  ipcMain.handle('external-detect-browsers', () => detectExternalBrowsers());
  ipcMain.handle('external-fetch-local-api', (_e, opts) => fetchExternalLocalApi(opts || {}));
  ipcMain.handle('external-deep-capture', (_e, opts) => deepCaptureExternalProfiles(opts || {}));
  // Local-only Cookie storage (never uploaded to remote server)
  ipcMain.handle('local-cookie-save', (_e, id, cookieStr) => hostBrowser.saveLocalProfileCookie(id, cookieStr));
  ipcMain.handle('local-cookie-get', (_e, id) => hostBrowser.getLocalProfileCookie(id));
  ipcMain.handle('local-cookie-backup', (_e, id, cookieStr) => hostBrowser.backupLocalProfileCookie(id, cookieStr));
  ipcMain.handle('local-cookie-restore', (_e, id) => hostBrowser.restoreLocalProfileCookie(id));
  ipcMain.handle('local-api-status', () =>
    localApiServer ? localApiServer.getStatus() : { port: 54345, listening: false, error: '' }
  );
  ipcMain.handle('get-app-meta', () => ({
    version: app.getVersion(),
    platform: process.platform,
    arch: process.arch,
    osRelease: os.release(),
    electronVersion: process.versions.electron || '',
  }));
  ipcMain.handle('open-external', async (_e, rawUrl) => {
    if (typeof rawUrl !== 'string' || !rawUrl.trim()) return false;
    try {
      const parsed = new URL(rawUrl.trim());
      if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return false;
      await shell.openExternal(parsed.toString());
      return true;
    } catch {
      return false;
    }
  });
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (mainWindow) {
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.show();
      mainWindow.focus();
    }
  });

  app.whenReady().then(async () => {
    hostBrowser = new HostBrowserManager(APP_ROOT, app.getPath('userData'), currentBackendUrl);
    desktopBridge = new DesktopBridge(hostBrowser);
    localApiServer = new DesktopLocalApiServer(hostBrowser);
    setupIpc();
    // Start BitBrowser-compatible desktop Local API on 127.0.0.1:54345 (zero-token localhost reuse of logged-in desktop session)
    await localApiServer.start();
    // Open the login screen even if the API is still starting.
    await waitForDockerBackend(2500);
    createMainWindow();
  });

  app.on('before-quit', async (e) => {
    localApiServer?.stop();
    desktopBridge?.stop();
    const hasWindows = hostBrowser && (hostBrowser.running.size > 0 || hostBrowser.opening.size > 0);
    if (hasWindows && !isQuitting) {
      e.preventDefault();
      isQuitting = true;
      await hostBrowser.closeAllBrowsers().catch(() => {});
      app.quit();
    } else if (hasWindows) {
      e.preventDefault();
      await hostBrowser.closeAllBrowsers().catch(() => {});
      app.exit(0);
    }
  });

  app.on('activate', () => {
    if (mainWindow) {
      mainWindow.show();
      mainWindow.focus();
    } else {
      createMainWindow();
    }
  });

  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') {
      app.quit();
    }
  });
}
