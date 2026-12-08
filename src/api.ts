import type {
  ApiResponse,
  AppSettings,
  BrowserFingerPrint,
  BrowserProfile,
  DashboardStats,
  ExtendedSettings,
  ExtensionItem,
  FeedbackAttachment,
  FeedbackConfig,
  FeedbackEnvInfo,
  FeedbackRecord,
  FeedbackRepoCheck,
  FeedbackSyncStatesResult,
  Group,
  IpGeoResult,
  KernelStatus,
  OperationLogItem,
  PagedResult,
  ProfileShareItem,
  ProxyItem,
  RecycledProfile,
  Role,
  RpaLogItem,
  RpaTask,
  UserAccount,
  UserSecurityInfo,
  WindowTag,
  WindowTodo,
} from './types';

declare const __PRODUCTION_BACKEND_URL__: string;

const productionBackendUrl = __PRODUCTION_BACKEND_URL__;
export const isProductionBuild = Boolean(productionBackendUrl);
const localBackendUrl = 'https://47.102.96.126/fingerbox';
const TOKEN_KEY = productionBackendUrl ? 'fingerbox_production_auth_token' : 'fingerbox_auth_token';
const SERVER_URL_KEY = 'fingerbox_server_url';

let cachedBaseUrl = productionBackendUrl || localStorage.getItem(SERVER_URL_KEY) || localBackendUrl;
let cachedToken = localStorage.getItem(TOKEN_KEY) || '';
let onUnauthorizedCb: (() => void) | null = null;

export function setOnUnauthorized(cb: (() => void) | null) {
  onUnauthorizedCb = cb;
}

export function getAuthToken(): string {
  return cachedToken;
}

export async function setAuthToken(token: string): Promise<void> {
  cachedToken = token || '';
  if (cachedToken) {
    localStorage.setItem(TOKEN_KEY, cachedToken);
  } else {
    localStorage.removeItem(TOKEN_KEY);
  }
  if (window.bitElectron?.setAuthToken) {
    await window.bitElectron.setAuthToken(cachedToken).catch(() => {});
  }
}

export async function setBackendUrl(url: string): Promise<string> {
  if (productionBackendUrl) return cachedBaseUrl;
  const clean = (url || localBackendUrl).trim().replace(/\/+$/, '');
  cachedBaseUrl = clean;
  localStorage.setItem(SERVER_URL_KEY, clean);
  if (window.bitElectron?.setBackendUrl) {
    await window.bitElectron.setBackendUrl(clean).catch(() => {});
  }
  return cachedBaseUrl;
}

export async function initBackendUrl(): Promise<string> {
  if (!productionBackendUrl) {
    const saved = localStorage.getItem(SERVER_URL_KEY);
    if (saved) {
      cachedBaseUrl = saved.replace(/\/+$/, '');
      if (window.bitElectron?.setBackendUrl) {
        await window.bitElectron.setBackendUrl(cachedBaseUrl).catch(() => {});
      }
    } else if (window.bitElectron?.getBackendUrl) {
      try {
        cachedBaseUrl = await window.bitElectron.getBackendUrl();
      } catch {
        // fallback
      }
    }
  }
  if (cachedToken && window.bitElectron?.setAuthToken) {
    await window.bitElectron.setAuthToken(cachedToken).catch(() => {});
  }
  return cachedBaseUrl;
}

export function getBackendUrl(): string {
  return cachedBaseUrl;
}

async function request<T>(
  path: string,
  method: 'GET' | 'POST' = 'POST',
  body?: unknown,
  skipAuth = false
): Promise<T> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (!skipAuth && cachedToken) {
    headers['Authorization'] = `Bearer ${cachedToken}`;
  }
  const res = await fetch(`${cachedBaseUrl}${path}`, {
    method,
    headers,
    body: method === 'POST' ? JSON.stringify(body ?? {}) : undefined,
  });
  if (res.status === 401 && !skipAuth) {
    await setAuthToken('');
    if (onUnauthorizedCb) onUnauthorizedCb();
    throw new Error('登录已失效，请重新登录');
  }
  const json = (await res.json()) as ApiResponse<T>;
  if (!json.success) {
    throw new Error(json.msg || `请求失败 (${path})`);
  }
  return json.data as T;
}

export const api = {
  health: () => request<{ status: string; service: string; msg: string }>('/health', 'GET', undefined, true),
  stats: () => request<DashboardStats>('/stats', 'GET'),

  // Auth
  login: (username: string, password: string, totpCode?: string) =>
    request<{ token?: string; user?: UserAccount; require2fa?: boolean }>(
      '/auth/login',
      'POST',
      { username, password, totpCode: totpCode || undefined },
      true
    ),
  register: (username: string, password: string, name: string) =>
    request<{ token: string; user: UserAccount }>('/auth/register', 'POST', { username, password, name }, true),
  me: () => request<UserAccount>('/auth/me', 'GET'),
  logout: () => request('/auth/logout', 'POST', {}),
  changePassword: (oldPassword: string, newPassword: string) =>
    request('/auth/change-password', 'POST', { oldPassword, newPassword }),

  // Step 10: Personal Security & 2FA
  getSecurity: () => request<UserSecurityInfo>('/auth/security', 'GET'),
  updateSecurity: (payload: {
    name?: string;
    email?: string;
    requireDeletePwd?: boolean;
    requireTransferPwd?: boolean;
  }) => request('/auth/security/update', 'POST', payload),
  verifyPassword: (password: string) =>
    request<{ valid: boolean }>('/auth/verify-password', 'POST', { password }),
  setup2fa: () => request<{ secret: string; otpauthUrl: string }>('/auth/2fa/setup', 'POST', {}),
  enable2fa: (secret: string, code: string) =>
    request('/auth/2fa/enable', 'POST', { secret, code }),
  disable2fa: (password: string) =>
    request('/auth/2fa/disable', 'POST', { password }),

  // Step 10: RPA Automation & Cookie Robot
  listRpaTasks: () => request<RpaTask[]>('/rpa/list', 'POST', {}),
  saveRpaTask: (payload: Partial<RpaTask>) => request<RpaTask>('/rpa/save', 'POST', payload),
  updateRpaStatus: (id: string, status: string, touch_run = false) =>
    request('/rpa/status', 'POST', { id, status, touch_run }),
  deleteRpaTasks: (ids: string[]) => request<{ deleted: number }>('/rpa/delete', 'POST', { ids }),
  addRpaLog: (payload: {
    taskId: string;
    browserId?: string;
    browserSeq?: number;
    status?: string;
    content: string;
  }) => request('/rpa/log/add', 'POST', payload),
  listRpaLogs: (taskId: string) => request<RpaLogItem[]>('/rpa/logs', 'POST', { taskId }),

  // Step 10: Cross-Device Cloud Sync
  pushProfileSync: (profileId: string) =>
    window.bitElectron?.cloudSyncPush
      ? window.bitElectron.cloudSyncPush(profileId)
      : request<{ profileId: string; sizeBytes: number; updatedTime: string }>('/sync/profile/push', 'POST', {
          profileId,
          dataBase64: '',
        }),
  pullProfileSync: (profileId: string) =>
    window.bitElectron?.cloudSyncPull
      ? window.bitElectron.cloudSyncPull(profileId)
      : request<{ restored: number; updatedTime?: string }>('/sync/profile/pull', 'POST', { profileId }),
  clearProfileSync: (profileId?: string) =>
    request<{ cleared: number }>('/sync/profile/clear', 'POST', profileId ? { profileId } : {}),

  // Team: Employees & Roles
  listUsers: (keyword = '') => request<UserAccount[]>('/user/list', 'POST', { keyword }),
  addEmployee: (payload: {
    username: string;
    password: string;
    name: string;
    email?: string;
    tel?: string;
    userType: number;
    roleId: string;
    managerId?: string;
    authorizedGroupIds?: string[];
  }) => request<UserAccount>('/user/add', 'POST', payload),
  editEmployee: (payload: {
    id: string;
    name: string;
    email?: string;
    tel?: string;
    userType: number;
    roleId: string;
    managerId?: string;
    authorizedGroupIds?: string[];
  }) => request<UserAccount>('/user/edit', 'POST', payload),
  toggleUserStatus: (id: string, status: number) =>
    request('/user/toggle-status', 'POST', { id, status }),
  resetUserPassword: (id: string, password: string) =>
    request('/user/reset-password', 'POST', { id, password }),
  deleteEmployee: (id: string) => request('/user/delete', 'POST', { id }),

  listRoles: () => request<Role[]>('/role/list', 'POST', {}),
  addRole: (roleName: string, permissions: string[]) =>
    request<Role>('/role/add', 'POST', { roleName, permissions }),
  editRole: (id: string, roleName: string, permissions: string[]) =>
    request('/role/edit', 'POST', { id, roleName, permissions }),
  deleteRole: (id: string) => request('/role/delete', 'POST', { id }),

  // Browsers
  listBrowsers: (params: {
    page: number;
    pageSize: number;
    groupId?: string;
    ownerId?: string;
    scopeTab?: string;
    keyword?: string;
    sortBy?: string;
    sort?: string;
    opened?: boolean;
  }) => request<PagedResult<BrowserProfile>>('/browser/list', 'POST', params),

  saveBrowser: async (profile: Partial<BrowserProfile>) => {
    const localCookie = profile.cookie;
    // Policy: always sync full fingerprint to server for cross-device consistency; NEVER upload Cookie to server
    const serverPayload: Partial<BrowserProfile> = { ...profile, cookie: '' };
    const saved = await request<BrowserProfile>('/browser/update', 'POST', serverPayload);
    if (localCookie !== undefined && saved?.id && window.bitElectron?.saveLocalProfileCookie) {
      await window.bitElectron.saveLocalProfileCookie(saved.id, localCookie || '').catch(() => {});
    }
    return saved;
  },

  deleteBrowser: async (id: string) => {
    if (window.bitElectron?.closeBrowser) {
      await window.bitElectron.closeBrowser(id).catch(() => {});
      await window.bitElectron.clearCache([id], false).catch(() => {});
    }
    return request('/browser/delete', 'POST', { id });
  },
  deleteBrowsers: async (ids: string[]) => {
    if (window.bitElectron?.closeBrowser) {
      for (const id of ids) {
        await window.bitElectron.closeBrowser(id).catch(() => {});
      }
      await window.bitElectron.clearCache(ids, false).catch(() => {});
    }
    return request('/browser/delete/ids', 'POST', { ids });
  },

  recycleBrowsers: (ids: string[]) =>
    request<{ ids: string[]; count: number }>('/browser/recycle', 'POST', { ids }),

  clearBrowsersCookies: async (ids: string[]) => {
    const res = await request<{ ids: string[]; count: number }>('/browser/cookies/clear-batch', 'POST', { ids });
    if (window.bitElectron?.clearCookies) {
      await window.bitElectron.clearCookies(ids).catch(() => {});
    }
    return res;
  },

  // Recycle Bin (1:1 BitBrowser)
  listRecycle: (params: {
    page?: number;
    pageSize?: number;
    groupId?: string;
    name?: string;
    seq?: string;
    remark?: string;
    dateStart?: string;
    dateEnd?: string;
    onlySelf?: boolean;
  }) => request<PagedResult<RecycledProfile>>('/recycle/list', 'POST', params),

  recoverRecycle: (ids: string[], groupId: string) =>
    request<{ ids: string[]; count: number }>('/recycle/recover', 'POST', { ids, groupId }),

  recoverAllRecycle: (groupId: string) =>
    request<{ ids: string[]; count: number }>('/recycle/recover/all', 'POST', { groupId }),

  deleteRecycleForever: async (ids: string[]) => {
    const res = await request<{ ids: string[]; count: number }>('/recycle/delete', 'POST', { ids });
    if (window.bitElectron?.clearCache && res?.ids?.length) {
      await window.bitElectron.clearCache(res.ids, false).catch(() => {});
    }
    return res;
  },

  deleteAllRecycleForever: async () => {
    const res = await request<{ ids: string[]; count: number }>('/recycle/delete/all', 'POST', {});
    if (window.bitElectron?.clearCache && res?.ids?.length) {
      await window.bitElectron.clearCache(res.ids, false).catch(() => {});
    }
    return res;
  },

  // Operation Logs & Login Audit (1:1 BitBrowser)
  listLogs: (params: {
    page?: number;
    pageSize?: number;
    logKind?: 'action' | 'login';
    category?: string;
    userId?: string;
    content?: string;
    dateStart?: string;
    dateEnd?: string;
  }) => request<PagedResult<OperationLogItem> & { masked?: boolean }>('/logs/list', 'POST', params),

  deleteLogs: (ids: number[]) =>
    request<{ deleted: number }>('/logs/delete', 'POST', { ids }),

  maskLogs: () => request<{ masked: boolean }>('/logs/mask', 'POST', {}),

  // Extensions Center (1:1 BitBrowser)
  listExtensions: (params: { keyword?: string; status?: number | null } = {}) =>
    request<ExtensionItem[]>('/extension/list', 'POST', params),
  addExtension: (payload: {
    name: string;
    version: string;
    description: string;
    iconData?: string;
    sourceType?: string;
    storeUrl?: string;
    chromeExtId?: string;
    localPath?: string;
    packageBase64?: string;
  }) => request<ExtensionItem>('/extension/add', 'POST', payload),
  toggleExtension: (id: string, enabled: boolean) =>
    request<ExtensionItem>('/extension/toggle', 'POST', { id, enabled }),
  updateExtensionSettings: (payload: {
    id: string;
    scope: 'all' | 'selected';
    pinMode: number;
    targetBrowserIds: string[];
    targetGroupIds: string[];
  }) => request<ExtensionItem>('/extension/settings', 'POST', payload),
  deleteExtension: (id: string) => request('/extension/delete', 'POST', { id }),

  // Extended System Settings & Local API Auth (1:1 BitBrowser)
  getExtendedSettings: () => request<ExtendedSettings>('/configs/extended', 'GET'),
  saveExtendedSettings: (payload: Partial<ExtendedSettings>) =>
    request<ExtendedSettings>('/configs/extended/save', 'POST', payload),
  resetLocalApiToken: () => request<{ localApiToken: string }>('/configs/api-token/reset', 'POST', {}),
  importBookmarksHtml: (html: string, mode: 'merge' | 'replace' = 'merge') =>
    request<{ mode: string; count: number; bookmarks: { title: string; url: string; folder: string }[] }>(
      '/configs/bookmarks/import',
      'POST',
      { html, mode }
    ),

  // Batch Windows, Clone, Export/Import, Favorites, Tags, Cookie Backup (1:1 BitBrowser)
  batchCreateBrowsers: (payload: {
    count: number;
    namePrefix?: string;
    groupId?: string;
    osName?: string;
    platform?: string;
    url?: string;
    remark?: string;
    tags?: string;
    proxyMode?: string;
  }) => request<{ count: number; list: BrowserProfile[] }>('/browser/batch-add', 'POST', payload),
  cloneBrowser: (id: string, count: number, randomFingerprint: boolean) =>
    request<{ count: number; list: BrowserProfile[] }>('/browser/clone', 'POST', {
      id,
      count,
      randomFingerprint,
    }),
  setBrowsersFavorite: (ids: string[], isFavorite: boolean) =>
    request<{ updated: number }>('/browser/favorite', 'POST', { ids, isFavorite }),
  batchUpdateSort: (ids: string[], startNum: number, reverse: boolean) =>
    request<{ updated: number }>('/browser/batch-sort', 'POST', { ids, startNum, reverse }),
  batchUpdateRemarkMode: (ids: string[], remark: string, append: boolean) =>
    request<{ updated: number }>('/browser/remark/batch', 'POST', { ids, remark, append }),
  batchUpdateConfig: (ids: string[], patch: Record<string, unknown>) =>
    request<{ updated: number }>('/browser/batch-config', 'POST', { ids, patch }),
  exportBrowsers: (payload: {
    mode: 'selected' | 'seq' | 'group' | 'all';
    ids?: string[];
    groupId?: string;
    minSeq?: number;
    maxSeq?: number;
  }) => request<BrowserProfile[]>('/browser/export', 'POST', payload),
  importBrowsers: (rows: Record<string, unknown>[], updateMode = false) => {
    const sanitized = rows.map((r) => ({ ...r, cookie: '' }));
    return request<{ success: number; failed: number }>('/browser/import', 'POST', { rows: sanitized, updateMode });
  },
  exportBrowsersCookies: (payload: {
    mode: 'selected' | 'seq' | 'group' | 'all';
    ids?: string[];
    groupId?: string;
    minSeq?: number;
    maxSeq?: number;
  }) =>
    request<{ id: string; seq: number; name: string; cookie: string }[]>(
      '/browser/cookies/export',
      'POST',
      payload
    ),
  importBrowsersCookiesBatch: (items: { seq: number; cookie: string }[]) =>
    request<{ updated: number }>('/browser/cookies/import-batch', 'POST', { items }),
  backupBrowserCookie: (id: string, cookie: string) =>
    window.bitElectron?.backupLocalProfileCookie
      ? window.bitElectron.backupLocalProfileCookie(id, cookie)
      : Promise.reject(new Error('Cookie 仅支持保存在本地桌面端')),
  restoreBrowserCookie: (id: string) =>
    window.bitElectron?.restoreLocalProfileCookie
      ? window.bitElectron.restoreLocalProfileCookie(id)
      : Promise.reject(new Error('Cookie 仅支持从本地桌面端还原')),
  listTags: () => request<WindowTag[]>('/tag/list', 'POST', {}),
  addTag: (name: string, color: string) => request<WindowTag>('/tag/add', 'POST', { name, color }),
  deleteTag: (id: string) => request('/tag/delete', 'POST', { id }),
  transferGroup: (groupId: string, username: string) =>
    request('/group/transfer', 'POST', { groupId, username }),
  batchDeleteGroups: (ids: string[]) =>
    request<{ deleted: number }>('/group/delete/ids', 'POST', { ids }),

  // Step 6: Proxy Enhancements, User Quotas & Dashboard Overview
  publishProxies: (ids: string[], isPublic: boolean, allowMemberEdit = false) =>
    request<{ updated: number }>('/proxy/publish', 'POST', { ids, isPublic, allowMemberEdit }),
  checkProxyDuplicate: (payload: {
    proxyType: string;
    host: string;
    port: number;
    proxyUserName?: string;
    proxyPassword?: string;
  }) => request<{ duplicate: boolean }>('/proxy/check-duplicate', 'POST', payload),
  randomAssignProxies: (browserIds: string[], tag = '', unboundOnly = false) =>
    request<{ assigned: number }>('/proxy/random-assign', 'POST', { browserIds, tag, unboundOnly }),
  setUserQuota: (id: string, maxBrowsers: number) =>
    request('/user/quota', 'POST', { id, maxBrowsers }),
  batchToggleUsers: (ids: string[], status: number) =>
    request<{ updated: number }>('/user/batch-status', 'POST', { ids, status }),
  dashboardOverview: () =>
    request<{
      totalProfiles: number;
      openedCount: number;
      todayOpens: number;
      recycledCount: number;
      totalGroups: number;
      totalProxies: number;
      activeProxies: number;
      totalUsers: number;
      enabledUsers: number;
      enabledExtensions: number;
    }>('/dashboard/overview', 'GET'),
  generateTotp: (secret: string) =>
    request<{ code: string; remainingSeconds: number }>('/utils/totp', 'POST', { secret }),
  checkDuplicateUsername: (platform: string, username: string, excludeId = '') =>
    request<{ duplicate: boolean }>('/browser/check-duplicate-username', 'POST', {
      platform,
      username,
      excludeId,
    }),
  extractProxyApi: (extractUrl: string, protocol = 'socks5') =>
    request<{
      proxyType: string;
      host: string;
      port: number;
      proxyUserName: string;
      proxyPassword: string;
      usedBefore: boolean;
    }>('/proxy/extract-api', 'POST', { extractUrl, protocol }),
  refreshProxyUrl: (refreshUrl: string) =>
    request<{ status: number; body: string }>('/proxy/refresh-url', 'POST', { refreshUrl }),

  // Step 9: Window Todos & SmartSearch
  listTodos: (browserId = '', status = 'all') =>
    request<WindowTodo[]>('/todo/list', 'POST', { browserId, status }),
  addTodo: (browserId: string, title: string, description = '', priority = 'P1') =>
    request<WindowTodo>('/todo/add', 'POST', { browserId, title, description, priority }),
  updateTodo: (payload: {
    id: string;
    title?: string;
    description?: string;
    priority?: string;
    status?: string;
  }) => request('/todo/update', 'POST', payload),
  deleteTodo: (id: string) => request('/todo/delete', 'POST', { id }),
  smartSearchBrowsers: (
    conditions: { field: string; op?: string; value: string; valueEnd?: string }[],
    page = 0,
    pageSize = 20
  ) => request<PagedResult<BrowserProfile>>('/browser/smart-search', 'POST', { conditions, page, pageSize }),

  shareBrowser: (profileId: string, username: string, remark = '') =>
    request<ProfileShareItem>('/browser/share', 'POST', { profileId, username, remark }),
  listBrowserShares: (profileId: string) =>
    request<ProfileShareItem[]>('/browser/share/list', 'POST', { profileId }),
  removeBrowserShare: (id: string) => request('/browser/share/remove', 'POST', { id }),
  transferBrowsers: (ids: string[], username: string, groupId = '') =>
    request('/browser/transfer', 'POST', { ids, username, groupId }),

  openBrowser: (id: string, args: string[] = []) =>
    window.bitElectron?.openBrowser
      ? window.bitElectron.openBrowser(id, args)
      : request<{ id: string; seq: number; pid: number; ws: string; http: string }>('/browser/open', 'POST', { id, args }),

  batchOpenBrowsers: (ids: string[]) =>
    window.bitElectron?.batchOpenBrowsers
      ? window.bitElectron.batchOpenBrowsers(ids)
      : request('/browser/batch-open', 'POST', { ids }),

  stopOpeningBrowser: (id: string) =>
    window.bitElectron?.stopOpeningBrowser
      ? window.bitElectron.stopOpeningBrowser(id)
      : request('/browser/stop-opening', 'POST', { id }),

  closeBrowser: (id: string) =>
    window.bitElectron?.closeBrowser
      ? window.bitElectron.closeBrowser(id)
      : request('/browser/close', 'POST', { id }),

  closeAllBrowsers: () =>
    window.bitElectron?.closeAllBrowsers
      ? window.bitElectron.closeAllBrowsers()
      : request('/browser/close/all', 'POST', {}),

  bringToFront: (id: string) =>
    window.bitElectron?.bringToFront
      ? window.bitElectron.bringToFront(id)
      : request<boolean>('/browser/bring-to-front', 'POST', { id }),

  randomFingerprint: (osName?: string, browserId?: string) =>
    request<BrowserFingerPrint>('/browser/fingerprint/random', 'POST', { osName, browserId }),

  batchUpdateGroup: (ids: string[], groupId: string) =>
    request('/browser/group/update', 'POST', { ids, groupId }),

  batchUpdateProxy: (payload: {
    ids: string[];
    proxyMethod: number;
    proxyId?: string;
    proxyType: string;
    host?: string;
    port?: number;
    proxyUserName?: string;
    proxyPassword?: string;
    enableSocks5Udp?: boolean;
  }) => request('/browser/proxy/update', 'POST', payload),

  clearCache: (ids: string[], exceptExtensions = false) =>
    window.bitElectron?.clearCache
      ? window.bitElectron.clearCache(ids, exceptExtensions)
      : request<string[]>(exceptExtensions ? '/cache/clear/exceptExtensions' : '/cache/clear', 'POST', { ids }),

  // Groups
  listGroups: (params: { page?: number; pageSize?: number; keyword?: string } = {}) =>
    request<PagedResult<Group>>('/group/list', 'POST', { page: 0, pageSize: 200, ...params }),

  addGroup: (payload: { groupName: string; sortNum: number; remark: string }) =>
    request<Group>('/group/add', 'POST', payload),

  editGroup: (payload: { id: string; groupName: string; sortNum: number; remark: string }) =>
    request<Group>('/group/edit', 'POST', payload),

  deleteGroup: (id: string) => request('/group/delete', 'POST', { id }),

  // Proxies
  listProxies: (params: { page?: number; pageSize?: number; keyword?: string; proxyType?: string } = {}) =>
    request<PagedResult<ProxyItem>>('/proxy/list', 'POST', { page: 0, pageSize: 50, ...params }),

  addProxy: (item: Partial<ProxyItem>) => request<ProxyItem>('/proxy/add', 'POST', item),
  batchAddProxies: (defaultType: string, lines: string) =>
    request<{ added: number; failed: number }>('/proxy/batch-add', 'POST', { defaultType, lines }),
  updateProxy: (item: Partial<ProxyItem>) => request<ProxyItem>('/proxy/update', 'POST', item),
  deleteProxy: (id: string) => request('/proxy/delete', 'POST', { id }),
  deleteProxies: (ids: string[]) => request('/proxy/delete/ids', 'POST', { ids }),
  checkProxyById: (id: string) =>
    window.bitElectron?.checkProxyById
      ? window.bitElectron.checkProxyById(id)
      : request<ProxyItem>('/proxy/check', 'POST', { id }),
  checkAgent: (payload: {
    proxyType: string;
    host: string;
    port: number;
    proxyUserName?: string;
    proxyPassword?: string;
  }) =>
    window.bitElectron?.checkAgent
      ? window.bitElectron.checkAgent(payload)
      : request<IpGeoResult>('/checkagent', 'POST', payload),

  // Window Bounds
  arrangeFlexable: (seqlist: number[] = [], orderBy = 'asc') =>
    window.bitElectron?.arrangeFlexable
      ? window.bitElectron.arrangeFlexable(seqlist, orderBy)
      : request<{ arranged: number }>('/windowbounds/flexable', 'POST', { seqlist, orderBy }),

  arrangeCustom: (payload: {
    type: 'box' | 'diagonal';
    startX: number;
    startY: number;
    width: number;
    height: number;
    col: number;
    spaceX: number;
    spaceY: number;
    offsetX: number;
    offsetY: number;
    orderBy?: string;
  }) =>
    window.bitElectron?.arrangeCustom
      ? window.bitElectron.arrangeCustom(payload)
      : request<{ arranged: number }>('/windowbounds', 'POST', payload),

  // Kernel & Configs
  kernelStatus: () =>
    window.bitElectron?.kernelStatus
      ? window.bitElectron.kernelStatus()
      : request<KernelStatus>('/kernel/status', 'GET'),
  setKernelPath: (path: string) =>
    window.bitElectron?.setKernelPath
      ? window.bitElectron.setKernelPath(path)
      : request<KernelStatus>('/kernel/set-path', 'POST', { path }),
  downloadKernel: (version?: string) =>
    window.bitElectron?.downloadKernel
      ? window.bitElectron.downloadKernel(version)
      : request<{ started: boolean; major?: string }>('/kernel/download', 'POST', { version }),
  deleteKernel: (version: string) =>
    window.bitElectron?.deleteKernel
      ? window.bitElectron.deleteKernel(version)
      : Promise.reject(new Error('仅支持在桌面端管理本地内核')),
  getSettings: () => request<AppSettings>('/configs/all', 'GET'),
  saveSettings: (payload: Partial<AppSettings>) => request('/configs/save', 'POST', payload),

  // User Feedback & GitHub Issue Sync (Phase 1 + Phase 2)
  getFeedbackConfig: () => request<FeedbackConfig>('/feedback/config', 'GET'),
  saveFeedbackConfig: (payload: {
    enabled?: boolean;
    repo?: string;
    apiBase?: string;
    proxyUrl?: string;
    publicBaseUrl?: string;
    exposeIssueUrl?: boolean;
    githubToken?: string;
    clearGithubToken?: boolean;
    webhookSecret?: string;
    clearWebhookSecret?: boolean;
  }) => request<FeedbackConfig>('/feedback/config/save', 'POST', payload),
  testFeedbackConfig: (payload?: {
    repo?: string;
    apiBase?: string;
    proxyUrl?: string;
    githubToken?: string;
  }) => request<FeedbackRepoCheck>('/feedback/config/test', 'POST', payload || {}),
  uploadFeedbackImage: (filename: string, dataBase64: string) =>
    request<{ attachment: FeedbackAttachment; previewPath: string }>('/feedback/upload', 'POST', {
      filename,
      dataBase64,
    }),
  submitFeedback: (payload: {
    kind: 'bug' | 'feature';
    module: string;
    severity?: 'normal' | 'major' | 'blocker';
    title: string;
    description: string;
    contact?: string;
    includeEnv: boolean;
    env?: FeedbackEnvInfo;
    attachmentIds?: string[];
  }) =>
    request<{ feedback: FeedbackRecord; duplicated: boolean }>('/feedback/submit', 'POST', payload),
  listFeedbacks: (params: {
    page?: number;
    pageSize?: number;
    onlyMine?: boolean;
    kind?: string;
    syncStatus?: string;
    issueState?: string;
    keyword?: string;
  } = {}) =>
    request<{
      list: FeedbackRecord[];
      totalNum: number;
      page: number;
      pageSize: number;
      exposeIssueUrl: boolean;
    }>('/feedback/list', 'POST', { page: 0, pageSize: 20, ...params }),
  retryFeedbackSync: (id: string) =>
    request<{ feedback: FeedbackRecord }>('/feedback/retry', 'POST', { id }),
  syncFeedbackStates: () =>
    request<FeedbackSyncStatesResult>('/feedback/sync-states', 'POST', {}),
};

export function getFeedbackAttachmentUrl(id: string, accessToken: string): string {
  return `${cachedBaseUrl}/feedback/attachment/${encodeURIComponent(id)}?token=${encodeURIComponent(accessToken)}`;
}
