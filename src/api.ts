import { deleteMyGoProfiles, desktopHost, isMyGoDesktop, requireLocalFeatures } from './desktopHost';
import type {
  ApiResponse,
  AppSettings,
  BookmarkItem,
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
let cachedToken = sessionStorage.getItem(TOKEN_KEY) || localStorage.getItem(TOKEN_KEY) || '';
let onUnauthorizedCb: (() => void) | null = null;

export function setOnUnauthorized(cb: (() => void) | null) {
  onUnauthorizedCb = cb;
}

export function getAuthToken(): string {
  return cachedToken;
}

export function isRememberedLogin() {
  return Boolean(localStorage.getItem(TOKEN_KEY));
}

export async function setAuthToken(token: string, { remember = true, switchingAccount = false } = {}): Promise<void> {
  if (desktopHost && !(await desktopHost.setAuthToken(token, switchingAccount))) {
    throw new Error('桌面端未能切换登录会话，请重试');
  }
  cachedToken = token;
  localStorage.removeItem(TOKEN_KEY);
  sessionStorage.removeItem(TOKEN_KEY);
  if (token) (remember ? localStorage : sessionStorage).setItem(TOKEN_KEY, token);
}

export async function initBackendUrl(): Promise<string> {
  if (!productionBackendUrl) {
    const saved = localStorage.getItem(SERVER_URL_KEY);
    if (saved) {
      cachedBaseUrl = saved.replace(/\/+$/, '');
      if (desktopHost?.setBackendUrl) {
        await desktopHost.setBackendUrl(cachedBaseUrl).catch(() => {});
      }
    } else if (desktopHost?.getBackendUrl) {
      try {
        cachedBaseUrl = await desktopHost.getBackendUrl();
      } catch {
        // fallback
      }
    }
  }
  if (cachedToken && desktopHost?.setAuthToken) {
    if (!(await desktopHost.setAuthToken(cachedToken))) throw new Error('桌面登录会话同步失败');
  }
  return cachedBaseUrl;
}

export function getBackendUrl(): string {
  return cachedBaseUrl;
}

export class ExpiredSessionError extends Error {}

function canRetryNetwork(path: string, method: 'GET' | 'POST'): boolean {
  if (method === 'GET') return true;
  return (
    path === '/auth/me' ||
    path === '/health' ||
    path === '/stats' ||
    path.endsWith('/list') ||
    path === '/configs/bookmarks' ||
    path === '/configs/extended'
  );
}

async function fetchWithRetry(
  url: string,
  init: RequestInit,
  retryable: boolean
): Promise<Response> {
  const delays = retryable ? [0, 450, 1100] : [0];
  let lastError: unknown;
  for (let i = 0; i < delays.length; i++) {
    if (delays[i] > 0) {
      await new Promise((resolve) => setTimeout(resolve, delays[i]));
    }
    try {
      return await fetch(url, init);
    } catch (err) {
      lastError = err;
    }
  }
  throw lastError;
}

async function request<T>(
  path: string,
  method: 'GET' | 'POST' = 'POST',
  body?: unknown,
  skipAuth = false,
  candidateToken?: string
): Promise<T> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  const requestToken = candidateToken ?? cachedToken;
  if (!skipAuth && requestToken) {
    headers['Authorization'] = `Bearer ${requestToken}`;
  }
  const res = await fetchWithRetry(
    `${cachedBaseUrl}${path}`,
    {
      method,
      headers,
      body: method === 'POST' ? JSON.stringify(body ?? {}) : undefined,
    },
    canRetryNetwork(path, method)
  ).catch(() => { throw new Error('无法连接服务端，请检查网络或服务地址后重试'); });
  if (res.status === 401 && !skipAuth) {
    if (candidateToken === undefined && cachedToken === requestToken) {
      await setAuthToken('');
      if (onUnauthorizedCb) onUnauthorizedCb();
    }
    throw new ExpiredSessionError('登录已失效，请重新登录');
  }
  if (res.status === 404 && isMyGoDesktop && path.endsWith('/ordinary') &&
      !res.headers.get('content-type')?.startsWith('application/json')) {
    throw new Error('当前服务端尚未支持此操作，请升级服务端后重试');
  }
  const json = (await res.json()) as ApiResponse<T>;
  if (!json.success) {
    throw new Error(json.msg || `请求失败 (${path})`);
  }
  return json.data as T;
}

async function deleteRecycled(ids?: string[]) {
  const bulk = ids === undefined;
  if (isMyGoDesktop) {
    const receipt = await deleteMyGoProfiles(ids ?? [], bulk ? 'emptyRecycleBin' : 'deleteRecycledProfiles');
    return { ids: receipt.ids, count: receipt.ids.length, cacheWarning: receipt.cacheWarning ?? '' };
  }
  const session = getAuthToken();
  const server = getBackendUrl();
  const selected = ids && new Set(ids);
  const receipt = await request<{ ids: string[]; count: number }>(
    bulk ? '/recycle/delete/all' : '/recycle/delete', 'POST', bulk ? {} : { ids }
  );
  let cacheWarning = '';
  if (desktopHost) {
    if (session !== getAuthToken() || server !== getBackendUrl()) {
      cacheWarning = '会话已切换，已保留本机缓存。';
    } else if (!Array.isArray(receipt?.ids) || receipt.count !== receipt.ids.length ||
        receipt.ids.some(id => typeof id !== 'string' || (selected && !selected.has(id)))) {
      cacheWarning = '服务端返回的删除清单异常，已保留本机缓存。';
    } else if (receipt.ids.length) {
      try {
        await desktopHost.clearCache(receipt.ids, false);
      } catch (err) {
        cacheWarning = '本机缓存清理未完成。' + (err instanceof Error ? err.message : String(err));
      }
    }
  }
  return { ...receipt, cacheWarning };
}

export const api = {
  health: () => request<{ status: string; service: string; msg: string; capabilities?: { deletedProfileIds?: boolean } }>('/health', 'GET', undefined, true),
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
  me: (token?: string) => request<UserAccount>('/auth/me', 'GET', undefined, false, token),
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
    desktopHost?.cloudSyncPush
      ? desktopHost.cloudSyncPush(profileId)
      : Promise.reject(new Error('请在桌面客户端上传本机窗口快照')),
  pullProfileSync: (profileId: string) =>
    desktopHost?.cloudSyncPull
      ? desktopHost.cloudSyncPull(profileId)
      : Promise.reject(new Error('请在桌面客户端将快照恢复到本机窗口')),
  clearProfileSync: (profileId?: string) =>
    request<{ cleared: number }>('/sync/profile/clear', 'POST', { profileId }),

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

  saveBrowser: async (profile: Partial<BrowserProfile>): Promise<BrowserProfile & { localSaveWarning?: string }> => {
    const session = getAuthToken();
    const server = getBackendUrl();
    const localCookie = profile.cookie;
    const needsLocalSave = localCookie !== undefined && Boolean(localCookie || profile.id);
    if (needsLocalSave) requireLocalFeatures('保存本地 Cookie', 'saveLocalProfileCookie');
    // Policy: always sync full fingerprint to server for cross-device consistency; NEVER upload Cookie to server
    const serverPayload: Partial<BrowserProfile> = { ...profile, cookie: '' };
    const saved = await request<BrowserProfile>('/browser/update', 'POST', serverPayload);
    if (needsLocalSave) {
      const unconfirmed = { ...saved, localSaveWarning: '窗口配置已保存，本机 Cookie 写入未确认。可在已保存的窗口中重新编辑。' };
      if (!saved?.id || (profile.id && profile.id !== saved.id) || session !== getAuthToken() || server !== getBackendUrl() || !desktopHost?.saveLocalProfileCookie) return unconfirmed;
      try {
        if (!await desktopHost.saveLocalProfileCookie(saved.id, localCookie || '')) return unconfirmed;
      } catch { return unconfirmed; }
    }
    return saved;
  },

  deleteBrowser: async (id: string) => {
    if (isMyGoDesktop) {
      const result = await deleteMyGoProfiles([id]);
      if (!result.ids.includes(id)) throw new Error('服务端未确认删除该窗口');
      if (result.cacheWarning) throw new Error('窗口已删除。' + result.cacheWarning);
      return null;
    }
    const token = getAuthToken();
    const server = getBackendUrl();
    const res = await request('/browser/delete', 'POST', { id });
    if (getAuthToken() !== token || getBackendUrl() !== server) throw new Error('会话已切换，本机缓存已保留');
    if (desktopHost) {
      try {
        await desktopHost.clearCache([id], false);
      } catch (e) {
        throw new Error('服务端已删除该窗口，本机缓存清理未完成。' + (e instanceof Error ? e.message : String(e)));
      }
    }
    return res;
  },
  deleteBrowsers: async (ids: string[]): Promise<{ ids: string[]; cacheWarning?: string } | null> => {
    if (isMyGoDesktop) return deleteMyGoProfiles(ids);
    const selected = new Set(ids);
    if (!selected.size) return { ids: [] };
    if (!desktopHost) return request('/browser/delete/ids', 'POST', { ids, includeDeletedIds: true });
    const token = getAuthToken();
    const server = getBackendUrl();
    const checkSession = () => {
      if (getAuthToken() !== token || getBackendUrl() !== server) throw new Error('会话已切换，批量删除已停止');
    };
    const health = await api.health();
    checkSession();
    if (!health.capabilities?.deletedProfileIds) {
      // Older servers authorize single deletes, but their bulk response does
      // not identify which profiles the caller had permission to delete.
      const removed: string[] = [];
      for (const id of selected) {
        try {
          checkSession();
          await api.deleteBrowser(id);
        } catch (e) {
          if (!removed.length) throw e;
          throw new Error(`此前已删除 ${removed.length} 个窗口，批量删除已停止。${e instanceof Error ? e.message : String(e)}`);
        }
        removed.push(id);
      }
      return { ids: removed };
    }
    const result = await request<{ ids: string[] }>('/browser/delete/ids', 'POST', { ids, includeDeletedIds: true });
    if (!Array.isArray(result?.ids) || new Set(result.ids).size !== result.ids.length || !result.ids.every(id => selected.has(id))) {
      throw new Error('服务端未确认已删除的窗口，本机缓存已保留');
    }
    if (getAuthToken() !== token || getBackendUrl() !== server) {
      return { ids: result.ids, cacheWarning: '会话已切换，本机缓存已保留。' };
    }
    if (result.ids.length) {
      try {
        await desktopHost.clearCache(result.ids, false);
      } catch (e) {
        return { ids: result.ids, cacheWarning: '本机缓存清理未完成。' + (e instanceof Error ? e.message : String(e)) };
      }
    }
    return result;
  },

  recycleBrowsers: (ids: string[]) =>
    request<{ ids: string[]; count: number }>('/browser/recycle', 'POST', { ids }),

  clearBrowsersCookies: async (ids: string[]) => {
    requireLocalFeatures('清理 Cookie', 'clearCookies');
    if (isMyGoDesktop && desktopHost) {
      const confirmed = await desktopHost.clearCookies(ids);
      return { ids: confirmed, count: confirmed.length };
    }
    const session = getAuthToken();
    const server = getBackendUrl();
    const selected = new Set(ids);
    const res = await request<{ ids: string[]; count: number }>('/browser/cookies/clear-batch', 'POST', { ids });
    if (desktopHost?.clearCookies) {
      if (getAuthToken() !== session || getBackendUrl() !== server) {
        throw new Error('会话已切换，已保留本机 Cookie');
      }
      if (!Array.isArray(res?.ids) || res.count !== res.ids.length || res.ids.some(id => !selected.has(id))) {
        throw new Error('服务端返回的窗口清单异常，已保留本机 Cookie');
      }
      const confirmed = [...new Set(res.ids)];
      if (confirmed.length) {
        const cleared = new Set(await desktopHost.clearCookies(confirmed));
        if (confirmed.some(id => !cleared.has(id))) throw new Error('部分窗口状态已变更，请关闭窗口后重试本机清理');
      }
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

  deleteRecycleForever: (ids: string[]) => deleteRecycled(ids),
  deleteAllRecycleForever: () => deleteRecycled(),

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
  getBookmarks: () =>
    request<{ mode: 'merge' | 'replace' | string; count: number; bookmarks: BookmarkItem[] }>(
      '/configs/bookmarks',
      'GET'
    ),
  saveBookmarks: (payload: { bookmarks: BookmarkItem[]; mode?: 'merge' | 'replace' }) =>
    request<{ mode: 'merge' | 'replace' | string; count: number; bookmarks: BookmarkItem[] }>(
      '/configs/bookmarks/save',
      'POST',
      payload
    ),
  importBookmarksHtml: (
    html: string,
    mode: 'merge' | 'replace' = 'merge',
    showOnBookmarkBar = false
  ) =>
    request<{ mode: string; count: number; bookmarks: BookmarkItem[] }>(
      '/configs/bookmarks/import',
      'POST',
      { html, mode, showOnBookmarkBar }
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
    proxyId?: string;
  }) => request<{ count: number; list: Pick<BrowserProfile, 'id' | 'seq' | 'name' | 'groupId'>[] }>(
    '/browser/batch-add', 'POST', payload
  ),
  cloneBrowser: (id: string, count: number, randomFingerprint: boolean) =>
    request<{ count: number; list: BrowserProfile[] }>('/browser/clone', 'POST', {
      id, count, randomFingerprint,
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
    return request<{ success: number; failed: number }>('/browser/import', 'POST', {
      rows: sanitized,
      updateMode,
    });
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
    desktopHost?.backupLocalProfileCookie
      ? desktopHost.backupLocalProfileCookie(id, cookie)
      : Promise.reject(new Error('Cookie 仅支持保存在本地桌面端')),
  restoreBrowserCookie: (id: string) =>
    desktopHost?.restoreLocalProfileCookie
      ? desktopHost.restoreLocalProfileCookie(id)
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
  giftBrowsers: (ids: string[], username: string) =>
    request<{ count: number; username: string }>('/browser/gift', 'POST', { ids, username }),

  openBrowser: (id: string, args: string[] = []) =>
    desktopHost?.openBrowser
      ? desktopHost.openBrowser(id, args)
      : request<{ id: string; seq: number; pid: number; ws: string; http: string }>('/browser/open', 'POST', { id, args }),

  batchOpenBrowsers: (ids: string[]) =>
    desktopHost?.batchOpenBrowsers
      ? desktopHost.batchOpenBrowsers(ids)
      : request('/browser/batch-open', 'POST', { ids }),

  stopOpeningBrowser: (id: string) =>
    desktopHost?.stopOpeningBrowser
      ? desktopHost.stopOpeningBrowser(id)
      : request('/browser/stop-opening', 'POST', { id }),

  closeBrowser: (id: string) =>
    desktopHost?.closeBrowser
      ? desktopHost.closeBrowser(id)
      : request('/browser/close', 'POST', { id }),

  closeSelectedBrowsers: async (ids: string[]) => {
    requireLocalFeatures('批量关闭窗口', 'closeBrowser');
    const session = getAuthToken();
    const server = getBackendUrl();
    const confirmed: string[] = [];
    const failed: string[] = [];
    let firstError = '';
    for (const id of new Set(ids)) {
      try {
        await api.closeBrowser(id);
        confirmed.push(id);
      } catch (e) {
        failed.push(id);
        if (!firstError) firstError = e instanceof Error ? e.message : String(e);
      }
      if (session !== getAuthToken() || server !== getBackendUrl()) {
        throw new Error(`登录会话已切换，批量操作已停止。已确认关闭 ${confirmed.length} 个窗口。`);
      }
    }
    return { confirmed, failed, firstError };
  },

  restartSelectedBrowsers: async (ids: string[]) => {
    requireLocalFeatures('批量重启窗口', 'closeBrowser', 'batchOpenBrowsers');
    const session = getAuthToken();
    const server = getBackendUrl();
    const result = await api.closeSelectedBrowsers(ids);
    if (session !== getAuthToken() || server !== getBackendUrl()) throw new Error('登录会话已切换，重启已停止');
    if (result.confirmed.length) {
      try {
        await api.batchOpenBrowsers(result.confirmed);
      } catch (e) {
        throw new Error(`已确认关闭 ${result.confirmed.length} 个窗口，未能确认启动队列。${e instanceof Error ? e.message : String(e)}`);
      }
    }
    return result;
  },

  closeAllBrowsers: () =>
    desktopHost?.closeAllBrowsers
      ? desktopHost.closeAllBrowsers()
      : request('/browser/close/all', 'POST', {}),

  bringToFront: (id: string) =>
    desktopHost?.bringToFront
      ? desktopHost.bringToFront(id)
      : request<boolean>('/browser/bring-to-front', 'POST', { id }),

  randomFingerprint: (osName?: string, browserId?: string, noiseMode?: 'stealth' | 'isolation') =>
    request<BrowserFingerPrint>('/browser/fingerprint/random', 'POST', { osName, browserId, noiseMode }),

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
    desktopHost?.clearCache
      ? desktopHost.clearCache(ids, exceptExtensions)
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
    desktopHost?.checkProxyById
      ? desktopHost.checkProxyById(id)
      : request<ProxyItem>('/proxy/check', 'POST', { id }),
  checkAgent: (payload: {
    proxyType: string;
    host: string;
    port: number;
    proxyUserName?: string;
    proxyPassword?: string;
  }) =>
    desktopHost?.checkAgent
      ? desktopHost.checkAgent(payload)
      : request<IpGeoResult>('/checkagent', 'POST', payload),

  // Window Bounds
  arrangeFlexable: (seqlist: number[] = [], orderBy = 'asc') =>
    desktopHost?.arrangeFlexable
      ? desktopHost.arrangeFlexable(seqlist, orderBy)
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
    desktopHost?.arrangeCustom
      ? desktopHost.arrangeCustom(payload)
      : request<{ arranged: number }>('/windowbounds', 'POST', payload),

  // Kernel & Configs
  kernelStatus: () => desktopHost?.kernelStatus
    ? desktopHost.kernelStatus() : request<KernelStatus>('/kernel/status', 'GET'),
  setKernelPath: (path: string) => desktopHost?.setKernelPath
    ? desktopHost.setKernelPath(path) : request<KernelStatus>('/kernel/set-path', 'POST', { path }),
  downloadKernel: (version?: string) =>
    desktopHost?.downloadKernel
      ? desktopHost.downloadKernel(version)
      : request<{ started: boolean; major?: string }>('/kernel/download', 'POST', { version }),
  deleteKernel: (version: string) =>
    desktopHost?.deleteKernel
      ? desktopHost.deleteKernel(version)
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
