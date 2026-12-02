export interface ApiResponse<T = unknown> {
  success: boolean;
  data?: T;
  msg?: string;
}

export interface Group {
  id: string;
  groupName: string;
  sortNum: number;
  remark: string;
  profileCount: number;
  createdTime: string;
  updatedTime: string;
}

export interface ProxyItem {
  id: string;
  name: string;
  proxyType: 'http' | 'https' | 'socks5' | 'ssh' | string;
  host: string;
  port: number;
  proxyUserName: string;
  proxyPassword: string;
  enableSocks5Udp: boolean;
  lastIp: string;
  countryName: string;
  countryCode: string;
  city: string;
  timeZone: string;
  latitude?: number | null;
  longitude?: number | null;
  languages: string;
  latencyMs?: number | null;
  status: number; // 0=unchecked, 1=ok, 2=failed
  remark: string;
  boundCount: number;
  checkedTime: string;
  createdTime: string;
}

export interface IpGeoResult {
  ip: string;
  countryName: string;
  countryCode: string;
  city: string;
  timeZone: string;
  latitude: number;
  longitude: number;
  languages: string;
  latencyMs: number;
}

export interface BrowserFingerPrint {
  coreProduct: string;
  coreVersion: string;
  ostype: string;
  os: string;
  osName: string;
  osVersion: string;
  platformVersion: string;
  brand: string;
  brandVersion: string;
  architecture: string;
  bitness: number;
  userAgent: string;
  seed: number;
  isIpCreateTimeZone: boolean;
  timeZone: string;
  webRTC: string; // '0' | '2' | '3'
  ignoreHttpsErrors: boolean;
  position: string; // '0' | '1' | '2'
  isIpCreatePosition: boolean;
  lat: string;
  lng: string;
  precisionData: string;
  isIpCreateLanguage: boolean;
  languages: string;
  isIpCreateDisplayLanguage: boolean;
  displayLanguages: string;
  openWidth: number;
  openHeight: number;
  resolutionType: string;
  resolution: string;
  devicePixelRatio: number;
  fontType: string; // '0'=spoof, '1'=real
  canvas: string; // '0'=noise, '1'=real
  webGL: string; // '0'=noise, '1'=real
  audioContext: string; // '0'=noise, '1'=real
  clientRectNoiseEnabled: boolean;
  hardwareConcurrency: string;
  deviceMemory: string;
  doNotTrack: string;
  colorDepth: string;
  disableGpu: boolean;
  muteAudio: boolean;
  disableNotifications: boolean;
  launchArgs: string;
}

export interface BrowserProfile {
  id: string;
  seq: number;
  groupId: string;
  groupName: string;
  name: string;
  tags?: string;
  remark: string;
  platform: string;
  username?: string;
  password?: string;
  faSecretKey?: string;
  allowMultiOpen?: boolean;
  cookie?: string;
  url: string;
  proxyMethod: number; // 2=direct/custom, 3=proxy pool
  proxyId: string;
  proxyType: string; // noproxy | http | https | socks5 | ssh
  host: string;
  port: number;
  proxyUserName: string;
  proxyPassword: string;
  enableSocks5Udp: boolean;
  lastIp: string;
  lastCountry: string;
  lastCountryCode: string;
  stopWhileNetError: boolean;
  stopWhileIpChange: boolean;
  stopWhileCountryChange: boolean;
  clearCacheFilesBeforeLaunch: boolean;
  browserFingerPrint: BrowserFingerPrint;
  status: number; // 0=closed, 1=opened, 2=opening
  createdTime: string;
  lastOpenTime: string;
  ownerId?: string;
  ownerName?: string;
  isShared?: boolean;
}

export interface Role {
  id: string;
  teamId: string;
  roleName: string;
  permissions: string[];
  isSystem: boolean;
  userCount: number;
  createdTime: string;
}

export interface UserAccount {
  id: string;
  teamId: string;
  username: string;
  name: string;
  email: string;
  tel: string;
  /** 1=主账号, 2=管理员, 3=经理, 4=成员 */
  userType: number;
  roleId: string;
  roleName: string;
  managerId: string;
  managerName: string;
  authorizedGroupIds: string[];
  /** 1=启用, 0=停用 */
  status: number;
  profileCount: number;
  permissions: string[];
  createdTime: string;
  lastLoginTime: string;
}

export interface ProfileShareItem {
  id: string;
  profileId: string;
  sharedWithUserId: string;
  sharedWithUsername: string;
  sharedWithName: string;
  remark: string;
  createdTime: string;
}

export interface DashboardStats {
  totalProfiles: number;
  totalOpens: number;
  todayOpens: number;
  openedCount: number;
  totalGroups: number;
  totalProxies: number;
}

export interface KernelStatus {
  ready: boolean;
  version: string;
  executablePath: string;
  downloading: boolean;
  downloadPercent: number;
  downloadMessage: string;
}

export interface AppSettings {
  cacheDir: string;
  kernelPath: string;
  batchOpenIntervalMs: number;
  perfGuardEnabled: boolean;
  maxMemPercent: number;
  minFreeDiskGb: number;
  serverPort: number;
}

export interface PagedResult<T> {
  page: number;
  pageSize: number;
  totalNum: number;
  list: T[];
}

export type NavTab = 'browsers' | 'groups' | 'proxies' | 'employees';

declare global {
  interface Window {
    bitElectron?: {
      getBackendUrl: () => Promise<string>;
      getBackendPort: () => Promise<number>;
      setBackendUrl: (url: string) => Promise<string>;
      setAuthToken: (token: string) => Promise<boolean>;
      minimize: () => void;
      toggleMaximize: () => void;
      close: () => void;
      selectDirectory: (defaultPath?: string) => Promise<string | null>;
      selectFile: (defaultPath?: string) => Promise<string | null>;
      openBrowser: (id: string, args?: string[]) => Promise<{ id: string; seq: number; pid: number; ws: string; http: string }>;
      batchOpenBrowsers: (ids: string[]) => Promise<unknown>;
      stopOpeningBrowser: (id: string) => Promise<unknown>;
      closeBrowser: (id: string) => Promise<unknown>;
      closeAllBrowsers: () => Promise<unknown>;
      bringToFront: (id: string) => Promise<boolean>;
      clearCache: (ids: string[], exceptExtensions?: boolean) => Promise<string[]>;
      arrangeFlexable: (seqlist?: number[], orderBy?: string) => Promise<{ arranged: number }>;
      arrangeCustom: (payload: Record<string, unknown>) => Promise<{ arranged: number }>;
      kernelStatus: () => Promise<KernelStatus>;
      setKernelPath: (path: string) => Promise<KernelStatus>;
      downloadKernel: () => Promise<{ started: boolean }>;
    };
  }
}
