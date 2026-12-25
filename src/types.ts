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
  isPublic?: boolean;
  allowMemberEdit?: boolean;
  tags?: string;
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
  webGl: string; // Rust serializes web_gl as webGl
  audioContext: string; // '0'=noise, '1'=real
  clientRectNoiseEnabled: boolean;
  hardwareConcurrency: string;
  deviceMemory: string;
  doNotTrack: string;
  colorDepth: string;
  disableGpu: boolean;
  muteAudio: boolean;
  disableNotifications: boolean;
  abortImage?: boolean;
  abortImageMaxSize?: number;
  abortMedia?: boolean;
  disableTranslatePopup?: boolean;
  credentialsEnableService?: boolean;
  disableClipboard?: boolean;
  memorySaver?: boolean;
  enableBackgroundMode?: boolean;
  clearCookiesBeforeLaunch?: boolean;
  clearHistoriesBeforeLaunch?: boolean;
  randomFingerprintOnLaunch?: boolean;
  webglMetaMode?: string;
  webglVendor?: string;
  webglRenderer?: string;
  mediaDevice?: string;
  speechVoices?: string;
  deviceInfoMode?: string;
  computerName?: string;
  macAddress?: string;
  portScanProtect?: boolean;
  portScanWhitelist?: string;
  sslDisableFeatures?: string;
  customFonts?: string;
  customPlugins?: string;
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
  isFavorite?: boolean;
  sortNum?: number;
}

export interface WindowTag {
  id: string;
  teamId: string;
  name: string;
  color: string;
  createdTime: string;
}

export interface WindowTodo {
  id: string;
  teamId: string;
  browserId: string;
  browserName: string;
  browserSeq: number;
  title: string;
  description: string;
  priority: 'P0' | 'P1' | 'P2' | string;
  status: 'pending' | 'done' | string;
  createdBy: string;
  createdTime: string;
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
  maxBrowsers?: number;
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

export interface RecycledProfile {
  id: string;
  seq: number;
  groupId: string;
  groupName: string;
  name: string;
  remark: string;
  ownerId: string;
  ownerName: string;
  deletedBy: string;
  deletedByName: string;
  deletedTime: string;
  createdTime: string;
}

export interface OperationLogItem {
  id: number;
  teamId: string;
  userId: string;
  username: string;
  logKind: 'action' | 'login' | string;
  category: string;
  action: string;
  targetId: string;
  content: string;
  ipAddr: string;
  createdTime: string;
}

export interface ExtensionItem {
  id: string;
  teamId: string;
  name: string;
  version: string;
  description: string;
  iconData: string;
  sourceType: 'local' | 'store' | string;
  storeUrl: string;
  chromeExtId: string;
  localPath: string;
  hasPackage: boolean;
  enabled: boolean;
  scope: 'all' | 'selected' | string;
  pinMode: number; // 0=default, 1=always pin, 2=never pin
  targetBrowserIds: string[];
  targetGroupIds: string[];
  uploaderId: string;
  uploaderName: string;
  createdTime: string;
  updatedTime: string;
}

export interface DashboardStats {
  totalProfiles: number;
  totalOpens: number;
  todayOpens: number;
  openedCount: number;
  totalGroups: number;
  totalProxies: number;
}

export interface KernelVersionItem {
  major: string;
  version: string;
  sizeMb: number;
  downloadable: boolean;
  offlineAvailable?: boolean;
  installed: boolean;
  executablePath: string;
  source: 'bundled' | 'downloaded' | 'custom' | '' | string;
  downloading: boolean;
  downloadFailed?: boolean;
  downloadPercent: number;
  downloadMessage: string;
}

export interface KernelStatus {
  ready: boolean;
  version: string;
  executablePath: string;
  downloading: boolean;
  downloadingMajor?: string;
  downloadPercent: number;
  downloadMessage: string;
  installedCount?: number;
  installedVersions?: string[];
  kernels?: KernelVersionItem[];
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

export interface BookmarkItem {
  id?: string;
  title: string;
  url: string;
  folder: string;
  showOnBookmarkBar?: boolean;
  remark?: string;
}

export interface AutoFillCredential {
  id: string;
  url: string;
  username: string;
  password: string;
}

export interface ExtendedSettings {
  openAtLogin: boolean;
  softwareLaunch: 'normal' | 'maximized' | 'tray' | string;
  closeAction: 'exit' | 'tray' | string;
  badgeMode: 'none' | 'seq' | 'name' | 'remark' | 'id' | string;
  browserOpenForm: 'remember' | 'position' | 'maximize' | 'minimize' | string;
  pageZoom: number;
  cacheDir: string;
  autoDeleteCacheDays: number;
  downloadDir: string;
  downloadMode: 'per_window' | 'same_dir' | string;
  promptForDownload: boolean;
  batchOpenIntervalMs: number;
  perfGuardEnabled: boolean;
  maxMemPercent: number;
  minFreeDiskGb: number;
  processProtectMinutes: number;
  autoPasteDelayMs: number;
  sysProxyMode: 'auto' | 'none' | 'custom' | string;
  sysProxyPort: number;
  extractWaitingMs: number;
  localApiPort: number;
  localApiAuthEnabled: boolean;
  localApiToken: string;
  defaultWindowPrefs: {
    stopWhileNetError: boolean;
    stopWhileIpChange: boolean;
    stopWhileCountryChange: boolean;
    clearCacheFilesBeforeLaunch: boolean;
    muteAudio: boolean;
    disableNotifications: boolean;
    disableGpu: boolean;
    defaultOs: string;
    defaultResolution: string;
    defaultWebRTC: string;
    defaultCanvas: string;
    defaultWebGL: string;
    defaultAudio: string;
  };
  bookmarksMode: 'merge' | 'replace' | string;
  bookmarks: BookmarkItem[];
  autoFillCredentials: AutoFillCredential[];
  proxyBlacklist: string;
  staticNoProxyRules: { host: string; types: string[] }[];
}

export interface RpaStep {
  type: 'open_url' | 'delay' | 'scroll' | 'click' | 'input' | 'eval' | string;
  url?: string;
  ms?: number;
  pixels?: number;
  selector?: string;
  text?: string;
  script?: string;
  waitMs?: number;
}

export interface RpaTask {
  id: string;
  teamId: string;
  name: string;
  taskType: 'rpa' | 'cookie_robot' | string;
  browserIds: string[];
  steps: RpaStep[];
  frequency: 'once' | 'daily' | 'weekly' | 'cron' | string;
  cronExpr: string;
  concurrency: number;
  timeoutSec: number;
  status: 'idle' | 'running' | 'paused' | string;
  lastRunTime: string;
  createdBy: string;
  createdTime: string;
}

export interface RpaLogItem {
  id: number;
  taskId: string;
  browserId: string;
  browserSeq: number;
  status: string;
  content: string;
  createdTime: string;
}

export interface UserSecurityInfo {
  id: string;
  username: string;
  name: string;
  email: string;
  twoFactorEnabled: boolean;
  requireDeletePwd: boolean;
  requireTransferPwd: boolean;
}

export interface ExternalProviderStatus {
  id: string;
  name: string;
  defaultUrl: string;
  activeUrl: string;
  port: number;
  online: boolean;
  hint: string;
}

export interface ExternalInstallationInfo {
  provider: string;
  name: string;
  dataPath: string;
  profileDirCount: number;
  note: string;
}

export interface ExternalBrowserDetection {
  providers: ExternalProviderStatus[];
  installations: ExternalInstallationInfo[];
}

export interface NormalizedExternalProfile {
  source: string;
  sourceId: string;
  name: string;
  groupName: string;
  platform: string;
  url: string;
  username: string;
  password: string;
  faSecretKey: string;
  remark: string;
  tags: string;
  cookie: string;
  proxyType: string;
  host: string;
  port: number;
  proxyUserName: string;
  proxyPassword: string;
  fingerprint: Partial<BrowserFingerPrint>;
}

export interface PagedResult<T> {
  page: number;
  pageSize: number;
  totalNum: number;
  list: T[];
}

export interface AppMeta {
  version: string;
  platform: string;
  arch: string;
  osRelease: string;
  electronVersion: string;
}

export interface FeedbackEnvInfo {
  appVersion: string;
  platform: string;
  arch: string;
  osRelease: string;
  kernelVersion: string;
  activeTab: string;
}

export interface FeedbackAttachment {
  id: string;
  feedbackId: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
  accessToken: string;
  createdTime: string;
}

export interface FeedbackRecord {
  id: string;
  teamId: string;
  userId: string;
  username: string;
  roleName: string;
  kind: 'bug' | 'feature' | string;
  module: string;
  severity: 'normal' | 'major' | 'blocker' | string;
  title: string;
  description: string;
  contact: string;
  env: FeedbackEnvInfo;
  attachments: FeedbackAttachment[];
  syncStatus: 'pending' | 'synced' | 'failed' | 'disabled' | string;
  githubRepo: string;
  githubIssueNumber: number;
  githubIssueUrl: string;
  githubIssueState: '' | 'open' | 'closed' | string;
  syncError: string;
  retryCount: number;
  lastSyncTime: string;
  createdTime: string;
  updatedTime: string;
}

export interface FeedbackConfig {
  enabled: boolean;
  configured: boolean;
  exposeIssueUrl: boolean;
  maxAttachments: number;
  maxImageSizeBytes: number;
  canManageConfig: boolean;
  // Admin-only fields
  repo?: string;
  apiBase?: string;
  proxyUrl?: string;
  publicBaseUrl?: string;
  hasToken?: boolean;
  tokenHint?: string;
  tokenSource?: 'env' | 'db' | 'none' | string;
  hasWebhookSecret?: boolean;
  webhookSecretHint?: string;
  webhookSecretSource?: 'env' | 'db' | 'none' | string;
  repoLockedByEnv?: boolean;
  webhookPath?: string;
}

export interface FeedbackRepoCheck {
  fullName: string;
  private: boolean;
  hasIssues: boolean;
  htmlUrl: string;
}

export interface FeedbackSyncStatesResult {
  checked: number;
  updated: number;
  failed: number;
}

export type NavTab =
  | 'dashboard'
  | 'browsers'
  | 'synchronizer'
  | 'rpa'
  | 'groups'
  | 'proxies'
  | 'extensions'
  | 'bookmarks'
  | 'employees'
  | 'recycle'
  | 'logs'
  | 'settings';

export interface DesktopBridge {
  getBackendUrl: () => Promise<string>;
  getBackendPort: () => Promise<number>;
  setBackendUrl: (url: string) => Promise<string>;
  setAuthToken: (token: string, switchingAccount?: boolean) => Promise<boolean>;
  minimize: () => void;
  toggleMaximize: () => void;
  close: () => void;
  selectDirectory: (defaultPath?: string, purpose?: 'cache') => Promise<string | null>;
  selectFile: (defaultPath?: string) => Promise<string | null>;
  openBrowser: (id: string, args?: string[]) => Promise<{ id: string; seq: number; pid: number; ws?: string; http?: string }>;
  batchOpenBrowsers: (ids: string[]) => Promise<unknown>;
  stopOpeningBrowser: (id: string) => Promise<unknown>;
  closeBrowser: (id: string) => Promise<unknown>;
  closeAllBrowsers: () => Promise<unknown>;
  bringToFront: (id: string) => Promise<boolean>;
  clearCache: (ids: string[], exceptExtensions?: boolean) => Promise<string[]>;
  clearCookies: (ids: string[]) => Promise<string[]>;
  arrangeFlexable: (seqlist?: number[], orderBy?: string) => Promise<{ arranged: number }>;
  arrangeCustom: (payload: Record<string, unknown>) => Promise<{ arranged: number }>;
  kernelStatus: () => Promise<KernelStatus>;
  setKernelPath: (path: string) => Promise<KernelStatus>;
  downloadKernel: (version?: string) => Promise<{ started: boolean; major?: string }>;
  deleteKernel: (version: string) => Promise<KernelStatus>;
  inspectExtensionDir: (dirPath: string) => Promise<{
    name: string;
    version: string;
    description: string;
    iconData: string;
    sourceType: string;
    localPath: string;
    chromeExtId: string;
    packageBase64: string;
  }>;
  fetchStoreExtension: (url: string) => Promise<{
    name: string;
    version: string;
    description: string;
    iconData: string;
    sourceType: string;
    storeUrl: string;
    chromeExtId: string;
    localPath: string;
    packageBase64: string;
  }>;
  applyAppSettings: (cfg: { openAtLogin?: boolean; closeAction?: string; softwareLaunch?: string }) => Promise<boolean>;
  clearAllLocalCache: () => Promise<{ cleared: number }>;
  autoCleanOldCache: (days: number) => Promise<{ cleared: number }>;
  syncOpenedWindows: () => Promise<{ id: string; seq: number; pid: number; http: string; ws: string }[]>;
  syncStatus: () => Promise<{
    active: boolean;
    paused: boolean;
    masterId: string;
    followerIds: string[];
    clickDelayMin: number;
    clickDelayMax: number;
    typingDelayMs: number;
  }>;
  syncStart: (opts: {
    masterId: string;
    followerIds: string[];
    clickDelayMin?: number;
    clickDelayMax?: number;
    typingDelayMs?: number;
    autoArrange?: boolean;
  }) => Promise<unknown>;
  syncStop: () => Promise<unknown>;
  syncPause: (paused: boolean) => Promise<unknown>;
  syncInputText: (opts: {
    mode: 'unified' | 'diff';
    text?: string;
    lines?: string[];
    clearBefore?: boolean;
  }) => Promise<{ count: number }>;
  syncTabsAction: (opts: {
    action: 'sync_from_master' | 'open_urls' | 'close_others' | 'close_blank' | 'activate_all';
    urls?: string[];
    openFirstInCurrent?: boolean;
  }) => Promise<unknown>;
  runRpaTask: (task: RpaTask) => Promise<{ taskId: string; total: number }>;
  stopRpaTask: (taskId: string) => Promise<{ stopped: boolean }>;
  cloudSyncPush: (profileId: string) => Promise<{ profileId: string; sizeBytes: number; updatedTime: string }>;
  cloudSyncPull: (profileId: string) => Promise<{ restored: number; updatedTime?: string }>;
  checkAgent: (payload: {
    proxyType: string;
    host: string;
    port: number;
    proxyUserName?: string;
    proxyPassword?: string;
  }) => Promise<IpGeoResult>;
  checkProxyById: (id: string) => Promise<ProxyItem>;
  detectExternalBrowsers: () => Promise<ExternalBrowserDetection>;
  fetchExternalLocalApi: (opts: {
    provider: string;
    baseUrl: string;
    apiKey?: string;
    method?: string;
    maxCount?: number;
  }) => Promise<NormalizedExternalProfile[]>;
  deepCaptureExternalProfiles: (opts: {
    provider: string;
    baseUrl: string;
    apiKey?: string;
    items: NormalizedExternalProfile[];
  }) => Promise<NormalizedExternalProfile[]>;
  saveLocalProfileCookie: (id: string, cookieStr: string) => Promise<boolean>;
  getLocalProfileCookie: (id: string) => Promise<string>;
  backupLocalProfileCookie: (id: string, cookieStr: string) => Promise<{ id: string; createdTime: string }>;
  restoreLocalProfileCookie: (id: string) => Promise<{ cookiesJson: string; createdTime: string }>;
  getLocalApiStatus?: () => Promise<{ port: number; listening: boolean; error: string }>;
  getAppMeta?: () => Promise<AppMeta>;
  openExternal?: (url: string) => Promise<boolean>;
}

export interface AppUpdateStatus {
  state:
    | 'idle'
    | 'checking'
    | 'up_to_date'
    | 'available'
    | 'downloading'
    | 'ready'
    | 'installing'
    | 'deferred'
    | 'error'
    | 'unconfigured';
  currentVersion: string;
  availableVersion?: string;
  channel: string;
  platform: string;
  arch: string;
  releaseNotes?: string;
  publishedAt?: string;
  downloadBytes?: number;
  totalBytes?: number;
  downloadPercent: number;
  runningBrowsers: number;
  message?: string;
  stagedFile?: string;
  configured: boolean;
}


