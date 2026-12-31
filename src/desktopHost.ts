import type { AppUpdateStatus, DesktopBridge } from './types';
type MyGo = { call: (method: string, ...args: unknown[]) => Promise<unknown> };

function mygo() {
  return (window as Window & { mygo?: MyGo }).mygo;
}

async function call<T>(method: string, ...args: unknown[]): Promise<T> {
  const bridge = mygo();
  if (!bridge) throw new Error('桌面桥接尚未就绪，请稍后重试');
  return await bridge.call(`Shell.${method}`, ...args) as T;
}

async function selectPath(method: string, defaultPath = '') {
  return (await call<string>(method, defaultPath)) || null;
}

function windowAction(method: string) {
  void call(method).catch((error: Error) => window.alert(error.message));
}

type OpenedWindow = Awaited<ReturnType<DesktopBridge['openBrowser']>>;
type OpeningProgress = { pending: string[]; messages?: Record<string, string>; done: boolean; opened?: OpenedWindow[]; errors?: { id: string; message: string; cancelled?: boolean }[] };
export type BatchOpeningResult = { opened: number; failures: {id: string; message: string}[]; cancelled: number };
const openingJobs = new Map<string, {ids: string[]; messages: Record<string, string>}>();
export function pendingNativeWindows() {
  const windows = new Map<string, string>();
  for (const {ids, messages} of openingJobs.values()) {
    for (const id of ids) windows.set(id, messages[id] || '');
  }
  return windows;
}

let session = '';
let generation = 0;
function updatePending(ticket: string, ids: string[], messages: Record<string, string> = {}) {
  if (ids.length) openingJobs.set(ticket, {ids, messages});
  else openingJobs.delete(ticket);
  window.dispatchEvent(new Event('native-opening-changed'));
}

async function queueOpen(ids: string[], args: string[] = [], ordinary = false) {
  const epoch = generation;
  const { ticket } = ordinary
    ? await call<{ticket: string}>('Invoke', 'nativeQueueOpenOrdinary', { id: ids[0] })
    : await call<{ticket: string}>('Invoke', 'nativeQueueOpen', { ids, args });
  if (epoch !== generation) throw new Error('登录会话已切换');
  updatePending(ticket, ids);
  async function finish() {
    try {
      for (;;) {
        if (epoch !== generation) throw new Error('登录会话已切换');
        const progress = await call<OpeningProgress>('Invoke', 'nativeOpeningProgress', {ticket});
        if (epoch !== generation) throw new Error('登录会话已切换');
        if (progress.done) return progress;
        updatePending(ticket, progress.pending, progress.messages);
        await new Promise(resolve => setTimeout(resolve, 300));
      }
    } finally {
      if (generation === epoch) updatePending(ticket, []);
    }
  }
  return { finish, epoch };
}

async function openOne(id: string, args: string[], ordinary = false) {
  const job = await queueOpen([id], args, ordinary);
  const result = await job.finish();
  const opened = result.opened?.find(window => window.id === id);
  if (!opened) throw new Error(result.errors?.[0]?.message || '未确认窗口启动');
  return opened;
}

export function openMyGoOrdinaryWindow(id: string) {
  return openOne(id, [], true);
}

function createMyGoBridge(): DesktopBridge {
  const methods: Partial<DesktopBridge> = {
    getBackendUrl: () => call('GetBackendUrl'),
    getLocalApiStatus: () => call('Invoke', 'getLocalApiStatus', {}),
    mcpInfo: () => call('Invoke', 'mcpInfo', {}),
    mcpListTools: (toolset) => call('Invoke', 'mcpListTools', toolset ? { toolset } : {}),
    mcpCallTool: (name, args) => call('Invoke', 'mcpCallTool', { name, arguments: args }),
    mcpDetectClients: () => call('Invoke', 'mcpDetectClients', {}),
    mcpInstallClients: (opts) => call('Invoke', 'mcpInstallClients', opts),
    mcpUninstallClient: (clientId) => call('Invoke', 'mcpUninstallClient', { clientId }),
    agentGetConfig: () => call('Invoke', 'agentGetConfig', {}),
    agentSaveConfig: (patch) => call('Invoke', 'agentSaveConfig', patch),
    agentListThreads: () => call('Invoke', 'agentListThreads', {}),
    agentGetThread: (threadId) => call('Invoke', 'agentGetThread', { threadId }),
    agentDeleteThread: (threadId) => call('Invoke', 'agentDeleteThread', { threadId }),
    agentGetMemory: (windowId) => call('Invoke', 'agentGetMemory', { windowId }),
    agentSaveMemory: (patch) => call('Invoke', 'agentSaveMemory', patch),
    agentClearMemory: (windowId) => call('Invoke', 'agentClearMemory', { windowId }),
    agentListMemories: () => call('Invoke', 'agentListMemories', {}),
    agentStartTurn: (opts) => call('Invoke', 'agentStartTurn', opts),
    agentPollRun: (runId, cursor) => call('Invoke', 'agentPollRun', { runId, cursor }),
    agentRespondGate: (opts) => call('Invoke', 'agentRespondGate', opts),
    agentStopRun: (runId) => call('Invoke', 'agentStopRun', { runId }),
    getBackendPort: () => call('GetBackendPort'),
    setBackendUrl: (url) => call('SetBackendUrl', url),
    checkAgent: payload => call('Invoke', 'checkAgent', payload),
    checkProxyById: id => call('Invoke', 'checkProxyById', {id}),
    cloudSyncPull: id => call('Invoke', 'cloudSyncPull', {id}),
    clearAllLocalCache: () => call('Invoke', 'clearAllLocalCache', {}),
    autoCleanOldCache: days => call('Invoke', 'autoCleanOldCache', {days}),
    clearCache: async (ids, exceptExtensions = false) => (await call<{ids: string[]}>('Invoke','clearCache',{ids,exceptExtensions})).ids,
    clearCookies: async ids => (await call<{ids: string[]}>('Invoke','clearCookies',{ids})).ids,
    getLocalProfileCookie: async id => (await call<{cookie: string}>('Invoke','getLocalProfileCookie',{id})).cookie || '',
    saveLocalProfileCookie: async (id, cookieStr) => Boolean((await call<{ok: boolean}>('Invoke','saveLocalProfileCookie',{id, cookie: cookieStr})).ok),
    backupLocalProfileCookie: (id, cookieStr) => call('Invoke','backupLocalProfileCookie',{id, cookie: cookieStr}),
    restoreLocalProfileCookie: id => call('Invoke','restoreLocalProfileCookie',{id}),
    cloudSyncPush: id => call('Invoke', 'cloudSyncPush', {id}),
    fetchExternalLocalApi: async options => (await call<{items: Awaited<ReturnType<DesktopBridge['fetchExternalLocalApi']>>}>('Invoke','fetchExternalLocalApi',options)).items,
    deepCaptureExternalProfiles: async options => (await call<{items: Awaited<ReturnType<DesktopBridge['deepCaptureExternalProfiles']>>}>('Invoke','deepCaptureExternalProfiles',options)).items,
    detectExternalBrowsers: () => call('Invoke', 'detectExternalBrowsers', {}),
    syncStatus: () => call('Invoke', 'syncStatus', {}),
    syncStart: opts => call('Invoke', 'syncStart', opts),
    syncStop: () => call('Invoke', 'syncStop', {}),
    syncPause: paused => call('Invoke', 'syncPause', { paused }),
    syncInputText: opts => call('Invoke', 'syncInputText', opts),
    syncTabsAction: opts => call('Invoke', 'syncTabsAction', opts),
    runRpaTask: task => call('Invoke', 'runRpaTask', { task }),
    stopRpaTask: taskId => call('Invoke', 'stopRpaTask', { taskId }),
    setAuthToken: async token => {
      if (session !== token) {
        session = token;
        generation++;
        openingJobs.clear();
        window.dispatchEvent(new Event('native-opening-changed'));
      }
      return call('SetAuthToken', token);
    },
    kernelStatus: () => call('Invoke', 'kernelStatus', {}),
    setKernelPath: (kernelPath) => call('Invoke', 'setKernelPath', { kernelPath }),
    downloadKernel: (version = '148') => call('Invoke', 'downloadKernel', { version }),
    deleteKernel: (version) => call('Invoke', 'deleteKernel', { version }),
    selectFile: (path) => selectPath('OpenFile', path),
    selectDirectory: async (path, purpose) => purpose === 'cache'
      ? (await call<string>('ChooseCacheDirectory')) || null
      : selectPath('OpenDirectory', path),
    inspectExtensionDir: (path) => call('InspectExtensionDir', path),
    fetchStoreExtension: (url) => call('Invoke', 'fetchStoreExtension', { url }),
    minimize: () => windowAction('Minimize'),
    toggleMaximize: () => windowAction('ToggleMaximize'),
    close: () => windowAction('Close'),
    getAppMeta: () => call('AppMeta'),
    openExternal: (url) => call('OpenExternal',url),
    applyAppSettings: (settings) => call('ApplySettings',settings),
  };
  methods.openBrowser = (id, args = []) => openOne(id, args);
  methods.batchOpenBrowsers = async ids => {
    const job = await queueOpen(ids);
    void job.finish().then(result => {
      if (job.epoch !== generation) return;
      const errors = result.errors ?? [];
      const failures = errors.filter(error => !error.cancelled);
      const detail: BatchOpeningResult = {opened: result.opened?.length ?? 0, failures, cancelled: errors.length - failures.length};
      window.dispatchEvent(new CustomEvent('native-batch-opening-result', {detail}));
    }).catch(error => {
      if (job.epoch === generation) window.dispatchEvent(new CustomEvent('native-opening-error', {detail: String(error)}));
    });
    return {};
  };
  methods.stopOpeningBrowser = id => call('Invoke', 'nativeStopOpening', {id});

  methods.syncOpenedWindows = async () => (await call<{windows: Awaited<ReturnType<DesktopBridge['syncOpenedWindows']>>}>('Invoke', 'nativeListOpened', {})).windows;
  methods.closeBrowser = id => call('Invoke', 'nativeCloseWindow', { id });
  methods.closeAllBrowsers = () => call('Invoke', 'nativeCloseAllWindows', {});
  methods.bringToFront = async id => (await call<{focused: boolean}>('Invoke', 'nativeBringToFront', { id })).focused;
  methods.arrangeFlexable = (seqlist = [], orderBy = 'asc') => call('Invoke','arrangeFlexable',{seqlist,orderBy});
  methods.arrangeCustom = payload => call('Invoke','arrangeCustom',payload);
  // The web entry point intentionally uses remote fallbacks. A desktop operation
  // must stay local even while its native implementation is being migrated.
  return new Proxy(methods as DesktopBridge, {
    get(target, key) {
      if (typeof key !== 'string' || key === 'then') return undefined;
      if (Object.hasOwn(target,key)) return Reflect.get(target,key);
      return () => Promise.reject(new Error(`当前桌面端尚未支持此操作（${key}）`));
    },
  });
}

export const isMyGoDesktop = location.protocol === 'mygo:' ||
  location.hostname === 'mygo.localhost' || Boolean(mygo());
export const desktopHost = isMyGoDesktop ? createMyGoBridge() : undefined;

type NativeSyncStatus = Pick<Awaited<ReturnType<DesktopBridge['syncStatus']>>, 'active' | 'paused' | 'masterId' | 'followerIds'> & {
  arrangeWarning?: string;
  syncScroll?: boolean;
  scrollWarning?: string;
};

export function getMyGoSyncGroup() {
  return call<NativeSyncStatus>('Invoke', 'nativeSyncStatus', {});
}

export function startMyGoSyncGroup(masterId: string, followerIds: string[], autoArrange: boolean, syncScroll?: boolean) {
  return call<NativeSyncStatus>('Invoke', 'nativeStartSync', {masterId, followerIds, autoArrange, syncScroll});
}

export function stopMyGoSyncGroup() {
  return call<NativeSyncStatus>('Invoke', 'nativeStopSync', {});
}

export function pauseMyGoSyncGroup(paused: boolean) {
  return call<NativeSyncStatus>('Invoke', 'nativePauseSync', {paused});
}

export function arrangeMyGoSyncWindows(requireGroup: boolean) {
  return call<{ arranged: number }>('Invoke', 'nativeArrangeSyncTargets', {requireGroup});
}

export function activateMyGoWindows(requireGroup: boolean) {
  return call<{ activated: number; failed: number }>('Invoke', 'nativeActivateOpened', {requireGroup});
}

export function openMyGoWindowUrls(urls: string[], requireGroup: boolean) {
  return call<{ confirmed: number; failed: number; firstFailure: string | null }>('Invoke', 'nativeOpenUrls', {urls, requireGroup});
}

type ManualTabsRequest = {
  action: 'close_others' | 'close_blank' | 'open_urls';
  urls?: string[];
  openFirstInCurrent?: boolean;
  requireGroup: boolean;
};

export type ManualTabsResult = {
  confirmed: number;
  failed: number;
  completed: number;
  unconfirmed: number;
  firstFailure: string | null;
};

export function manageMyGoWindowTabs(request: ManualTabsRequest) {
  return call<ManualTabsResult>('Invoke', 'nativeManualTabs', request);
}

export function previewMyGoMasterTab(masterId: string | undefined, requireGroup: boolean) {
  return call<{ address: string; ticket: string; targets: number }>(
    'Invoke', 'nativePreviewMasterTab', { masterId, requireGroup },
  );
}

export function applyMyGoMasterTab(ticket: string) {
  return call<ManualTabsResult>('Invoke', 'nativeApplyMasterTab', { ticket });
}

type ManualTextRequest = {
  mode: 'unified' | 'diff';
  text?: string;
  lines?: string[];
  clearBefore: boolean;
  requireGroup: boolean;
};

export function insertMyGoSyncText(request: ManualTextRequest) {
  return call<ManualTabsResult>('Invoke', 'nativeInsertSyncText', request);
}

export type MyGoRpaProgress = {
  taskId: string;
  runId: string;
  done: boolean;
  step: number;
  total: number;
  completedWindows?: number;
  failedWindows?: number;
  stoppedWindows?: number;
  result: 'success' | 'stopped' | 'error' | null;
  message: string;
  finishPending: boolean;
};

export function startMyGoRpa(id: string, browserIds: string[]) {
  return call<MyGoRpaProgress>('Invoke', 'nativeRunRpa', {id, browserIds});
}

export function getMyGoRpaProgress(id: string, runId: string) {
  return call<MyGoRpaProgress>('Invoke', 'nativeRpaProgress', {id, runId});
}

export function stopMyGoRpa(id: string) {
  return call<MyGoRpaProgress>('Invoke', 'nativeStopRpa', {id});
}

export async function deleteMyGoProfiles(ids: string[], method: 'deleteProfiles' | 'deleteRecycledProfiles' | 'emptyRecycleBin' = 'deleteProfiles') {
  return call<{ ids: string[]; cacheWarning?: string }>('Invoke', method, { ids });
}

export function getMyGoAppUpdateStatus() {
  return call<AppUpdateStatus>('GetAppUpdateStatus');
}

export function checkMyGoAppUpdate() {
  return call<AppUpdateStatus>('CheckAppUpdate');
}

export function downloadMyGoAppUpdate() {
  return call<AppUpdateStatus>('DownloadAppUpdate');
}

export function applyMyGoAppUpdate(force = false) {
  return call<AppUpdateStatus>('ApplyAppUpdate', force);
}

export function deferMyGoAppUpdate() {
  return call<AppUpdateStatus>('DeferAppUpdate');
}

// Operations that also change remote records must check their local half
// before submitting. An unsupported action cannot be rolled back by the UI.
export function requireLocalFeatures(label: string, ...methods: (keyof DesktopBridge)[]) {
  if (isMyGoDesktop && methods.some(method => !Object.hasOwn(desktopHost!, method))) {
    throw new Error(`请在桌面客户端完成“${label}”。`);
  }
}
