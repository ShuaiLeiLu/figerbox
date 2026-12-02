import type {
  ApiResponse,
  AppSettings,
  BrowserFingerPrint,
  BrowserProfile,
  DashboardStats,
  Group,
  IpGeoResult,
  KernelStatus,
  PagedResult,
  ProfileShareItem,
  ProxyItem,
  Role,
  UserAccount,
} from './types';

const TOKEN_KEY = 'fingerbox_auth_token';
const SERVER_URL_KEY = 'fingerbox_server_url';

let cachedBaseUrl = localStorage.getItem(SERVER_URL_KEY) || 'http://127.0.0.1:54545';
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
  const clean = (url || 'http://127.0.0.1:54545').trim().replace(/\/+$/, '');
  cachedBaseUrl = clean;
  localStorage.setItem(SERVER_URL_KEY, clean);
  if (window.bitElectron?.setBackendUrl) {
    await window.bitElectron.setBackendUrl(clean).catch(() => {});
  }
  return cachedBaseUrl;
}

export async function initBackendUrl(): Promise<string> {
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
  login: (username: string, password: string) =>
    request<{ token: string; user: UserAccount }>('/auth/login', 'POST', { username, password }, true),
  register: (username: string, password: string, name: string) =>
    request<{ token: string; user: UserAccount }>('/auth/register', 'POST', { username, password, name }, true),
  me: () => request<UserAccount>('/auth/me', 'GET'),
  logout: () => request('/auth/logout', 'POST', {}),
  changePassword: (oldPassword: string, newPassword: string) =>
    request('/auth/change-password', 'POST', { oldPassword, newPassword }),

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

  saveBrowser: (profile: Partial<BrowserProfile>) =>
    request<BrowserProfile>('/browser/update', 'POST', profile),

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
  checkProxyById: (id: string) => request<ProxyItem>('/proxy/check', 'POST', { id }),
  checkAgent: (payload: {
    proxyType: string;
    host: string;
    port: number;
    proxyUserName?: string;
    proxyPassword?: string;
  }) => request<IpGeoResult>('/checkagent', 'POST', payload),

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
  downloadKernel: () =>
    window.bitElectron?.downloadKernel
      ? window.bitElectron.downloadKernel()
      : request<{ started: boolean }>('/kernel/download', 'POST', {}),
  getSettings: () => request<AppSettings>('/configs/all', 'GET'),
  saveSettings: (payload: Partial<AppSettings>) => request('/configs/save', 'POST', payload),
};
