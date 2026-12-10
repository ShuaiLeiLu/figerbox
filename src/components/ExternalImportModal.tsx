import { desktopHost, isMyGoDesktop } from '../desktopHost';
import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  RefreshCw,
  Download,
  Upload,
  Terminal,
  Copy,
  CheckCircle2,
  Loader2,
  Plug,
  FileSpreadsheet,
  HardDrive,
} from 'lucide-react';
import { api, getAuthToken, getBackendUrl } from '../api';
import { parseCsvLine, splitCsvRecords } from './csv';
import { ORDINARY_WINDOW_FP } from './windows/profile/constants';
import { Field, Modal, Segment } from './ui';
import type {
  AutoFillCredential,
  BrowserFingerPrint,
  ExternalBrowserDetection,
  Group,
  NormalizedExternalProfile,
  ProxyItem,
} from '../types';

interface ExternalImportModalProps {
  open: boolean;
  groups: Group[];
  proxies: ProxyItem[];
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const PROBE_SNIPPET = `(() => {
  const gl = (() => {
    try {
      const c = document.createElement('canvas');
      const g = c.getContext('webgl') || c.getContext('experimental-webgl');
      if (!g) return {};
      const ext = g.getExtension('WEBGL_debug_renderer_info');
      return {
        webglVendor: ext ? g.getParameter(ext.UNMASKED_VENDOR_WEBGL) : g.getParameter(g.VENDOR),
        webglRenderer: ext ? g.getParameter(ext.UNMASKED_RENDERER_WEBGL) : g.getParameter(g.RENDERER),
      };
    } catch { return {}; }
  })();
  const cookies = (document.cookie || '').split(';').map(s => s.trim()).filter(Boolean).map(pair => {
    const idx = pair.indexOf('=');
    return idx > 0 ? { name: pair.slice(0, idx).trim(), value: pair.slice(idx + 1).trim(), domain: location.hostname, path: '/' } : null;
  }).filter(Boolean);
  const fp = {
    name: document.title ? document.title.slice(0, 40) : '采集窗口',
    url: location.origin,
    userAgent: navigator.userAgent,
    os: navigator.platform,
    resolution: screen.width + 'x' + screen.height,
    devicePixelRatio: window.devicePixelRatio || 1,
    colorDepth: String(screen.colorDepth || 24),
    hardwareConcurrency: String(navigator.hardwareConcurrency || 8),
    deviceMemory: String(navigator.deviceMemory || 8),
    timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone || '',
    languages: (navigator.languages || [navigator.language]).join(','),
    doNotTrack: navigator.doNotTrack === '1' ? '1' : '0',
    cookie: cookies.length ? JSON.stringify(cookies) : '',
    ...gl,
  };
  const txt = JSON.stringify(fp, null, 2);
  try { copy(txt); } catch { navigator.clipboard?.writeText(txt); }
  console.log('=== FingerBox 采集结果（含可读取 Cookie，已复制到剪贴板）===\\n' + txt);
  return fp;
})();`;

const PROVIDER_PRESETS = [
  { id: 'bitbrowser', name: '比特浏览器', defaultUrl: 'http://127.0.0.1:54345', keyLabel: 'X-API-KEY（可选）' },
  { id: 'yunlogin', name: '云登 YunLogin', defaultUrl: 'http://127.0.0.1:50213', keyLabel: 'API Token（可选）' },
  { id: 'adspower', name: 'AdsPower', defaultUrl: 'http://127.0.0.1:50325', keyLabel: 'API Key（可选）' },
  { id: 'morelogin', name: 'MoreLogin', defaultUrl: 'http://127.0.0.1:40000', keyLabel: 'API Key / Token' },
  { id: 'dolphin', name: 'Dolphin{anty}', defaultUrl: 'http://127.0.0.1:3001', keyLabel: 'Bearer Token（可选）' },
  { id: 'custom', name: '自定义 JSON 接口', defaultUrl: 'http://127.0.0.1:54345/browser/list', keyLabel: 'Token / Key（可选）' },
];

// ---- Client-side File & JSON Normalizer (supports YunLogin / BitBrowser / AdsPower / HubStudio / Ziniao CSV/TSV/JSON) ----

function inferOs(ua = '', rawOs = '') {
  const s = `${rawOs} ${ua}`.toLowerCase();
  if (s.includes('iphone') || s.includes('ipad') || s.includes('ios')) return { ostype: 'IOS', osName: 'iOS', os: 'iPhone' };
  if (s.includes('android')) return { ostype: 'Android', osName: 'Android', os: 'Linux armv8l' };
  if (s.includes('mac') || s.includes('darwin')) return { ostype: 'PC', osName: 'macOS', os: 'MacIntel' };
  if (s.includes('linux') && !s.includes('android')) return { ostype: 'PC', osName: 'Linux', os: 'Linux x86_64' };
  return { ostype: 'PC', osName: 'Windows', os: 'Win32' };
}

function normProxyType(t: unknown): string {
  const s = String(t || '').trim().toLowerCase();
  if (!s || s === 'noproxy' || s === 'no_proxy' || s === 'direct' || s === 'none' || s === '直连' || s === '无代理') return 'noproxy';
  if (s.includes('socks')) return 'socks5';
  if (s === 'ssh') return 'ssh';
  if (s === 'https') return 'https';
  return 'http';
}

function parseProxyStr(raw: string, fallbackType = 'http') {
  const s = (raw || '').trim();
  if (!s || /^no\s*proxy|direct|直连|无代理$/i.test(s)) {
    return { proxyType: 'noproxy', host: '', port: 0, proxyUserName: '', proxyPassword: '' };
  }
  const m = s.match(/^(https?|socks5h?|ssh):\/\/(?:([^:@\s]+):([^@\s]*)@)?([^:/\s]+):(\d+)/i);
  if (m) {
    let proto = m[1].toLowerCase();
    if (proto === 'socks5h') proto = 'socks5';
    return {
      proxyType: proto,
      proxyUserName: decodeURIComponent(m[2] || ''),
      proxyPassword: decodeURIComponent(m[3] || ''),
      host: m[4],
      port: Number(m[5]) || 0,
    };
  }
  const parts = s.split(':');
  if (parts.length >= 2 && /^\d+$/.test(parts[1])) {
    return {
      proxyType: fallbackType === 'noproxy' ? 'http' : fallbackType,
      host: parts[0].trim(),
      port: Number(parts[1]) || 0,
      proxyUserName: (parts[2] || '').trim(),
      proxyPassword: parts.slice(3).join(':').trim(),
    };
  }
  return { proxyType: 'noproxy', host: '', port: 0, proxyUserName: '', proxyPassword: '' };
}

function normalizeClientObject(item: Record<string, unknown>, source: string): NormalizedExternalProfile {
  const pxObj = (item.user_proxy_config || item.proxy || {}) as Record<string, unknown>;

  const pick = (obj: Record<string, unknown>, keys: string[]): string => {
    for (const k of keys) {
      if (obj[k] !== undefined && obj[k] !== null && String(obj[k]).trim() !== '') return String(obj[k]).trim();
      const found = Object.keys(obj).find((ik) => ik.toLowerCase() === k.toLowerCase());
      if (found && obj[found] !== undefined && obj[found] !== null && String(obj[found]).trim() !== '') {
        return String(obj[found]).trim();
      }
    }
    return '';
  };

  let proxyType = normProxyType(pick(item, ['proxyType', 'proxy_type', 'protocol', '代理类型', '代理协议']) || pick(pxObj, ['proxy_type', 'type', 'protocol']));
  let host = pick(item, ['host', 'proxyHost', 'proxy_host', '代理主机', '代理IP', '代理地址']) || pick(pxObj, ['proxy_host', 'host', 'ip']);
  let port = Number(pick(item, ['port', 'proxyPort', 'proxy_port', '代理端口', '端口']) || pick(pxObj, ['proxy_port', 'port'])) || 0;
  let proxyUserName = pick(item, ['proxyUserName', 'proxy_user', 'proxyUser', '代理账号', '代理用户名']) || pick(pxObj, ['proxy_user', 'login', 'username']);
  let proxyPassword = pick(item, ['proxyPassword', 'proxy_password', 'proxyPwd', '代理密码']) || pick(pxObj, ['proxy_password', 'password']);

  if (!host) {
    const rawProxy = pick(item, ['proxy', 'proxyInfo', 'proxyString', '代理信息', '代理']);
    if (rawProxy && !rawProxy.startsWith('{')) {
      const parsed = parseProxyStr(rawProxy, proxyType);
      proxyType = parsed.proxyType;
      host = parsed.host;
      port = parsed.port;
      proxyUserName = parsed.proxyUserName;
      proxyPassword = parsed.proxyPassword;
    }
  }
  if (host && port && proxyType === 'noproxy') proxyType = 'http';
  if (!host || !port) proxyType = 'noproxy';

  const profile: NormalizedExternalProfile = {
    source,
    sourceId: pick(item, ['id', 'user_id', 'envId', 'shopId', 'seq', '序号']),
    name: pick(item, ['name', 'shopName', 'envName', 'windowName', 'title', '窗口名称', '店铺名称', '环境名称', '名称']) || '外部导入窗口',
    groupName: pick(item, ['groupName', 'group_name', 'group', '分组名称', '分组']),
    platform: pick(item, ['platform', 'site', '平台', '账号平台']),
    url: pick(item, ['url', 'openUrl', 'domain_name', 'domain', 'currentUrl', '网址', '打开网址']),
    username: pick(item, ['username', 'userName', 'account', '账号', '用户名']),
    password: '',
    faSecretKey: '',
    remark: pick(item, ['remark', 'envRemark', 'note', 'notes', '备注']),
    tags: pick(item, ['tags', 'tag', '标签']),
    cookie: '',
    proxyType,
    host,
    port,
    proxyUserName,
    proxyPassword,
    fingerprint: {},
  };
  if (isMyGoDesktop) return profile;

  const fpObj = (item.browserFingerPrint || item.fingerprint_config || item.fingerprint || item.fingerPrint || {}) as Record<string, unknown>;
  const webglCfg = (fpObj.webgl_config || item.webglInfo || {}) as Record<string, unknown>;
  const fpick = (keys: string[]) => pick(fpObj, keys) || pick(item, keys);
  const ua = fpick(['userAgent', 'user_agent', 'ua', 'User-Agent', 'UA']);
  const rawOs = fpick(['osName', 'os_name', 'os', 'platform', 'system', '操作系统', '系统']);
  const osInfo = inferOs(ua, rawOs);
  const rawRes = fpick(['resolution', 'screen_resolution', 'screenResolution', 'screen', '分辨率']);
  const resMatch = rawRes.match(/(\d{3,4})\s*[xX×*,_\s]\s*(\d{3,4})/);
  const resolution = resMatch ? `${resMatch[1]}x${resMatch[2]}` : '';
  const webglVendor = fpick(['webglVendor', 'webGLVendor', 'webgl_vendor', 'unmaskedVendor', 'WebGL厂商', '显卡厂商']) || pick(webglCfg, ['unmasked_vendor', 'vendor']);
  const webglRenderer = fpick(['webglRenderer', 'webGLRenderer', 'webgl_renderer', 'unmaskedRenderer', 'WebGL显卡', '显卡型号']) || pick(webglCfg, ['unmasked_renderer', 'renderer']);
  const timeZone = fpick(['timeZone', 'timezone', 'time_zone', '时区']);
  const languages = fpick(['languages', 'language', 'lang', '语言']);
  const cpu = fpick(['hardwareConcurrency', 'hardware_concurrency', 'cpu', 'CPU核数', 'CPU']);
  const mem = fpick(['deviceMemory', 'device_memory', 'memory', '内存']);
  const macAddress = fpick(['macAddress', 'mac', 'MAC地址']);
  const computerName = fpick(['computerName', 'deviceName', '计算机名', '设备名称']);
  const dpr = Number(fpick(['devicePixelRatio', 'dpr'])) || undefined;
  const colorDepth = fpick(['colorDepth', 'color_depth']);
  const rawCookie = item.cookie ?? item.cookies ?? item.Cookie ?? item.Cookies ?? '';
  const cookie = typeof rawCookie === 'string' ? rawCookie.trim() : rawCookie ? JSON.stringify(rawCookie) : '';

  return {
    ...profile,
    password: pick(item, ['password', 'pwd', '密码', '登录密码']),
    faSecretKey: pick(item, ['faSecretKey', 'fakey', 'totpSecret', '2fa', '2FA秘钥', '2FA密钥']),
    cookie,
    fingerprint: {
      ostype: fpick(['ostype']) || osInfo.ostype,
      osName: osInfo.osName,
      os: fpick(['os']) || osInfo.os,
      userAgent: ua || undefined,
      resolution: resolution || undefined,
      resolutionType: resolution ? '1' : undefined,
      devicePixelRatio: dpr,
      hardwareConcurrency: cpu || undefined,
      deviceMemory: mem || undefined,
      timeZone: timeZone || undefined,
      isIpCreateTimeZone: !timeZone,
      languages: languages || undefined,
      isIpCreateLanguage: !languages,
      webglMetaMode: webglVendor || webglRenderer ? '1' : '0',
      webglVendor: webglVendor || undefined,
      webglRenderer: webglRenderer || undefined,
      computerName: computerName || undefined,
      macAddress: macAddress || undefined,
      deviceInfoMode: computerName || macAddress ? '1' : '0',
      colorDepth: colorDepth || undefined,
      doNotTrack: fpick(['doNotTrack', 'dnt']) === '1' ? '1' : '0',
    },
  };
}

function parseExternalText(text: string, source: string): NormalizedExternalProfile[] {
  const trimmed = text.trim();
  if (!trimmed) throw new Error('请先选择文件或粘贴导入内容');

  // 1. JSON array / object / wrapped { data: { list: [...] } }
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    const parsed = JSON.parse(trimmed);
    let arr: unknown[] = [];
    if (Array.isArray(parsed)) arr = parsed;
    else if (parsed && parsed.data && Array.isArray(parsed.data.list)) arr = parsed.data.list;
    else if (parsed && parsed.data && Array.isArray(parsed.data.dataList)) arr = parsed.data.dataList;
    else if (parsed && Array.isArray(parsed.list)) arr = parsed.list;
    else if (parsed && typeof parsed === 'object') arr = [parsed];
    return arr
      .filter((x): x is Record<string, unknown> => Boolean(x && typeof x === 'object'))
      .map((x) => normalizeClientObject(x, source));
  }

  // 2. CSV / TSV
  const lines = (isMyGoDesktop ? splitCsvRecords(trimmed) : trimmed.split(/\r?\n/)).filter((l) => l.trim());
  if (lines.length < 2) throw new Error('CSV/TSV 至少需要包含表头行与 1 行数据');
  const sep = lines[0].includes('\t') ? '\t' : ',';
  const headers = parseCsvLine(lines[0].replace(/^\uFEFF/, ''), sep);
  const rows: NormalizedExternalProfile[] = [];
  for (let i = 1; i < lines.length; i++) {
    const cols = parseCsvLine(lines[i], sep);
    const obj: Record<string, string> = {};
    headers.forEach((h, idx) => {
      if (h) obj[h] = cols[idx] ?? '';
    });
    rows.push(normalizeClientObject(obj, source));
  }
  return rows;
}

export const ExternalImportModal: React.FC<ExternalImportModalProps> = ({
  open,
  groups,
  proxies,
  onClose,
  onSuccess,
  onNotify,
}) => {
  const [tab, setTab] = useState<'api' | 'file' | 'probe'>('api');
  const [detecting, setDetecting] = useState(false);
  const [detection, setDetection] = useState<ExternalBrowserDetection | null>(null);

  // Tab 1: Local API
  const [provider, setProvider] = useState('bitbrowser');
  const [baseUrl, setBaseUrl] = useState('http://127.0.0.1:54345');
  const [apiKey, setApiKey] = useState('');
  const [customMethod, setCustomMethod] = useState<'GET' | 'POST'>('POST');
  const [fetching, setFetching] = useState(false);
  const sourceGeneration = useRef(0);
  const metadataOnly = isMyGoDesktop && tab === 'api';
  const invalidatePreview = useCallback(() => {
    sourceGeneration.current++;
    setFetching(false);
    setPreview([]);
    setSelectedIdx(new Set());
    setExtraChromeCreds([]);
  }, []);

  // Tab 2: File Import
  const [fileSource, setFileSource] = useState('yunlogin');
  const [fileText, setFileText] = useState('');

  // Tab 3: Runtime Probe
  const [probeText, setProbeText] = useState('');

  // Shared Preview & All-in-One Sync Options
  const [preview, setPreview] = useState<NormalizedExternalProfile[]>([]);
  const [selectedIdx, setSelectedIdx] = useState<Set<number>>(new Set());
  const [importErrors, setImportErrors] = useState(new Map<NormalizedExternalProfile, string>());
  const importRunning = useRef(false);
  const [targetGroupMode, setTargetGroupMode] = useState<string>('auto'); // 'auto' | groupId
  const [syncProxyToPool, setSyncProxyToPool] = useState(true);
  const [syncAccountToAutoFill, setSyncAccountToAutoFill] = useState(true);
  const [syncCookieBackup, setSyncCookieBackup] = useState(true);
  const [autoDeepCapture, setAutoDeepCapture] = useState(true);
  const [extraChromeCreds, setExtraChromeCreds] = useState<AutoFillCredential[]>([]);
  const [capturing, setCapturing] = useState(false);
  const [importing, setImporting] = useState(false);
  const [importProgress, setImportProgress] = useState('');

  const cleanErrMsg = (err: unknown) =>
    String((err as Error)?.message || err).replace(/^Error invoking remote method '[^']+':\s*(Error:\s*)?/i, '');

  const runDetect = useCallback(async (selectOnline = false) => {
    const generation = sourceGeneration.current;
    if (!desktopHost?.detectExternalBrowsers) return;
    setDetecting(true);
    try {
      const res = await desktopHost.detectExternalBrowsers();
      if (sourceGeneration.current !== generation) return;
      setDetection(res);
      // Auto-select first online provider if any
      const online = res.providers.find((p) => p.online);
      if (online && selectOnline) {
        setApiKey('');
        setProvider(online.id);
        setBaseUrl(online.activeUrl);
      }
    } catch {
      // ignore
    } finally {
      setDetecting(false);
    }
  }, []);

  useEffect(() => {
    if (isMyGoDesktop) setFileText('');
    if (open) {
      setFetching(false);
      setApiKey('');
      setPreview([]);
      setSelectedIdx(new Set());
      setExtraChromeCreds([]);
      setImportProgress('');
      void runDetect(true);
    }
    return () => { sourceGeneration.current++; };
  }, [open, runDetect]);

  if (!open) return null;

  const setPreviewAll = (items: NormalizedExternalProfile[]) => {
    setImportErrors(new Map());
    setPreview(items);
    setSelectedIdx(new Set(items.map((_, i) => i)));
  };

  const handleSelectProvider = (id: string) => {
    if (id === provider) return;
    invalidatePreview();
    setApiKey('');
    setProvider(id);
    const det = detection?.providers.find((p) => p.id === id);
    const preset = PROVIDER_PRESETS.find((p) => p.id === id);
    setBaseUrl(det?.activeUrl || preset?.defaultUrl || '');
  };

  const handleFetchLocalApi = async () => {
    if (!desktopHost?.fetchExternalLocalApi) {
      onNotify('请在桌面客户端中使用本机 Local API 直连拉取', 'error');
      return;
    }
    invalidatePreview();
    const generation = sourceGeneration.current;
    const session = getAuthToken();
    setFetching(true);
    try {
      const items = await desktopHost.fetchExternalLocalApi({
        provider,
        baseUrl: baseUrl.trim(),
        apiKey: apiKey.trim(),
        maxCount: 300,
        ...(isMyGoDesktop && provider === 'custom' ? { method: customMethod } : {}),
      });
      if (generation !== sourceGeneration.current || session !== getAuthToken()) return;
      if (!items.length) {
        onNotify('接口连接成功，但未读取到任何窗口数据', 'info');
      } else {
        setPreviewAll(items);
        onNotify(`已读取 ${items.length} 个窗口，请勾选要导入的记录`, 'success');
      }
    } catch (err: unknown) {
      if (generation === sourceGeneration.current && session === getAuthToken()) onNotify(cleanErrMsg(err), 'error');
    } finally {
      if (generation === sourceGeneration.current) setFetching(false);
    }
  };

  const handleDeepCapture = async () => {
    if (!desktopHost?.deepCaptureExternalProfiles) {
      onNotify('请在桌面端使用深度采集功能', 'error');
      return;
    }
    const idxs = Array.from(selectedIdx).sort((a, b) => a - b);
    if (!idxs.length) {
      onNotify('请先勾选需要深度采集指纹与 Cookie 的窗口', 'info');
      return;
    }
    setCapturing(true);
    setImportProgress(`正在深度采集 ${idxs.length} 个窗口的真实硬件指纹与全量 Cookie（含 HttpOnly）...`);
    try {
      const subset = idxs.map((i) => preview[i]);
      const captured = await desktopHost.deepCaptureExternalProfiles({
        provider,
        baseUrl: baseUrl.trim(),
        apiKey: apiKey.trim(),
        items: subset,
      });
      const next = [...preview];
      let gotCookies = 0;
      let gotFp = 0;
      idxs.forEach((origIdx, k) => {
        if (captured[k]) {
          next[origIdx] = captured[k];
          if (captured[k].cookie) gotCookies++;
          if (captured[k].fingerprint?.userAgent || captured[k].fingerprint?.webglRenderer) gotFp++;
        }
      });
      setPreview(next);
      onNotify(`深度采集完成：已获取 ${gotFp} 个真实硬件指纹、${gotCookies} 个窗口的全量 Cookie`, 'success');
    } catch (err: unknown) {
      onNotify('深度采集失败：' + cleanErrMsg(err), 'error');
    } finally {
      setCapturing(false);
      setImportProgress('');
    }
  };

  const handleParseFile = () => {
    if (isMyGoDesktop && !fileText.trim()) return onNotify('请先选择文件或粘贴导入内容', 'info');
    if (isMyGoDesktop) invalidatePreview();
    try {
      const items = parseExternalText(fileText, fileSource);
      if (!items.length) return onNotify('未解析到有效窗口数据', 'info');
      setPreviewAll(items);
      if (isMyGoDesktop) setFileText('');
      onNotify(`已解析 ${items.length} 个窗口，请核对预览后点击导入`, 'success');
    } catch (err: unknown) {
      onNotify(isMyGoDesktop ? '解析失败，请检查 CSV、TSV 或 JSON 格式。' : '解析失败：' + String((err as Error).message || err), 'error');
    }
  };

  const handleParseProbe = () => {
    try {
      const items = parseExternalText(probeText, 'runtime_probe');
      if (!items.length) return onNotify('未解析到有效指纹 JSON', 'info');
      setPreviewAll(items);
      onNotify(`已识别 ${items.length} 份真实运行时指纹`, 'success');
    } catch (err: unknown) {
      onNotify('JSON 格式有误：' + String((err as Error).message || err), 'error');
    }
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    if (isMyGoDesktop) invalidatePreview();
    const generation = sourceGeneration.current;
    const session = getAuthToken();
    const reader = new FileReader();
    reader.onload = () => {
      if (isMyGoDesktop && (generation !== sourceGeneration.current || session !== getAuthToken())) return;
      const content = String(reader.result || '');
      setFileText(isMyGoDesktop ? '' : content);
      try {
        const items = parseExternalText(content, fileSource);
        if (items.length) {
          setPreviewAll(items);
          onNotify(`已从 ${file.name} 解析出 ${items.length} 个窗口`, 'success');
        }
      } catch (err: unknown) {
        onNotify(isMyGoDesktop ? '自动解析失败，请检查 CSV、TSV 或 JSON 文件格式。' : '自动解析失败，请检查文件格式：' + String((err as Error).message || err), 'error');
      }
    };
    reader.readAsText(file, 'utf-8');
    e.target.value = '';
  };

  const handleChromePwdUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const content = String(reader.result || '').trim();
      const lines = content.split(/\r?\n/).filter((l) => l.trim());
      if (lines.length < 2) {
        onNotify('密码 CSV 文件内容为空', 'error');
        return;
      }
      const sep = lines[0].includes('\t') ? '\t' : ',';
      const headers = parseCsvLine(lines[0].replace(/^\uFEFF/, ''), sep).map((h) => h.toLowerCase());
      const urlIdx = headers.findIndex((h) => h.includes('url') || h.includes('网址') || h.includes('origin'));
      const userIdx = headers.findIndex((h) => h.includes('user') || h.includes('账号') || h.includes('login'));
      const pwdIdx = headers.findIndex((h) => h.includes('pass') || h.includes('pwd') || h.includes('密码'));
      if (urlIdx === -1 || userIdx === -1) {
        onNotify('未识别到 url / username 列，请确认是 Chrome 导出的密码 CSV', 'error');
        return;
      }
      const parsed: AutoFillCredential[] = [];
      for (let i = 1; i < lines.length; i++) {
        const cols = parseCsvLine(lines[i], sep);
        const u = (cols[urlIdx] || '').trim();
        const un = (cols[userIdx] || '').trim();
        const pw = pwdIdx >= 0 ? (cols[pwdIdx] || '').trim() : '';
        if (u && un) {
          parsed.push({
            id: `ext-${Date.now()}-${i}`,
            url: u,
            username: un,
            password: pw,
          });
        }
      }
      setExtraChromeCreds(parsed);
      onNotify(`已附加 ${parsed.length} 条 Chrome 保存的网站账号密码，确认导入时将一并写入自动填充库`, 'success');
    };
    reader.readAsText(file, 'utf-8');
    e.target.value = '';
  };

  const handleImportSelected = async () => {
    if (importRunning.current) return;
    const chosen = preview.filter((_, i) => selectedIdx.has(i));
    if (!chosen.length) {
      onNotify('请至少勾选一个要导入的窗口', 'info');
      return;
    }

    importRunning.current = true;
    setImporting(true);
    const completed = new Set<NormalizedExternalProfile>();
    const unconfirmed = new Set<NormalizedExternalProfile>();
    const errors = new Map(importErrors);
    let ok = 0;
    let fail = 0;
    const session = getAuthToken();
    const server = getBackendUrl();
    const generation = sourceGeneration.current;
    const assertCurrent = () => {
      if (session !== getAuthToken() || server !== getBackendUrl() || generation !== sourceGeneration.current) {
        throw new Error(`导入已停止，账号或预览来源已变化。已确认创建 ${ok} 个窗口。`);
      }
    };
    let syncedProxies = 0;
    let syncedCookies = 0;
    let localSaveFailures = 0;
    const collectedCreds: AutoFillCredential[] = isMyGoDesktop ? [] : [...extraChromeCreds];

    const groupCache = new Map<string, string>();
    for (const g of groups) {
      groupCache.set(g.groupName.trim().toLowerCase(), g.id);
    }

    // Proxy deduplication cache: type|host|port|user -> proxyId
    const proxyKeyOf = (t: string, h: string, p: number, u: string) =>
      `${(t || 'http').toLowerCase()}|${(h || '').trim().toLowerCase()}|${p}|${(u || '').trim()}`;
    const proxyCache = new Map<string, string>();
    for (const px of proxies || []) {
      proxyCache.set(proxyKeyOf(px.proxyType, px.host, px.port, px.proxyUserName), px.id);
    }

    try {
      for (let i = 0; i < chosen.length; i++) {
        assertCurrent();
        let item = chosen[i];
        // Auto deep-capture real hardware fingerprint + full HttpOnly cookies if not already captured
        if (
          !isMyGoDesktop && autoDeepCapture &&
          tab === 'api' &&
          ['yunlogin', 'bitbrowser', 'adspower'].includes(provider) &&
          desktopHost?.deepCaptureExternalProfiles &&
          item.sourceId &&
          (!item.cookie || !item.fingerprint?.userAgent)
        ) {
          setImportProgress(`正在自动采集真实指纹与 Cookie (${i + 1} / ${chosen.length})：${item.name}`);
          try {
            const cap = await desktopHost.deepCaptureExternalProfiles({
              provider,
              baseUrl: baseUrl.trim(),
              apiKey: apiKey.trim(),
              items: [item],
            });
            if (cap && cap[0]) {
              item = cap[0];
            }
          } catch {
            // Fall back to metadata if deep capture fails for one window
          }
        }
        setImportProgress(`正在导入 ${i + 1} / ${chosen.length}：${item.name}`);
        let submitted = false;
        try {
          let gid = '';
          assertCurrent();
          if (targetGroupMode === 'auto' && item.groupName) {
            const key = item.groupName.trim().toLowerCase();
            if (groupCache.has(key)) {
              gid = groupCache.get(key)!;
            } else {
              try {
                const created = await api.addGroup({ groupName: item.groupName.trim(), sortNum: 0, remark: '外部导入自动创建' });
                gid = created.id;
                groupCache.set(key, gid);
              } catch {
                gid = '';
              }
            }
          } else if (targetGroupMode !== 'auto') {
            gid = targetGroupMode;
          }

          // Sync proxy into FingerBox Proxy Pool & bind (if checked and proxy present)
          let proxyMethod = 2;
          let boundProxyId = '';
          const hasProxy = Boolean(item.host && item.port > 0 && item.proxyType && item.proxyType !== 'noproxy');
          if (hasProxy && syncProxyToPool) {
            assertCurrent();
            const pKey = proxyKeyOf(item.proxyType, item.host, item.port, item.proxyUserName);
            if (proxyCache.has(pKey)) {
              boundProxyId = proxyCache.get(pKey)!;
              proxyMethod = 3;
            } else {
              try {
                const addedPx = await api.addProxy({
                  name: `${item.name} 代理`,
                  proxyType: item.proxyType || 'http',
                  host: item.host,
                  port: item.port,
                  proxyUserName: item.proxyUserName || '',
                  proxyPassword: item.proxyPassword || '',
                  remark: `外部导入 (${item.source})`,
                });
                if (addedPx && addedPx.id) {
                  proxyCache.set(pKey, addedPx.id);
                  boundProxyId = addedPx.id;
                  proxyMethod = 3;
                  syncedProxies++;
                }
              } catch {
                proxyMethod = 2;
              }
            }
          }

          let mergedFp: BrowserFingerPrint = ORDINARY_WINDOW_FP;
          if (!isMyGoDesktop) {
            const baseFp = await api.randomFingerprint(item.fingerprint.osName || 'Windows');
            const cleanPatch: Partial<BrowserFingerPrint> = {};
            for (const [k, v] of Object.entries(item.fingerprint || {})) {
              if (v !== undefined && v !== '') {
                (cleanPatch as Record<string, unknown>)[k] = v;
              }
            }
            mergedFp = { ...baseFp, ...cleanPatch };
          }

          assertCurrent();
          submitted = true;
          const saved = await api.saveBrowser({
            name: item.name || '外部导入窗口',
            groupId: gid,
            platform: item.platform || '',
            url: item.url || '',
            username: item.username || '',
            ...(!isMyGoDesktop ? {
              password: item.password || '',
              faSecretKey: item.faSecretKey || '',
              cookie: item.cookie || '',
            } : {}),
            remark: item.remark || `外部导入 (${item.source})`,
            tags: item.tags || '',
            proxyMethod,
            proxyId: boundProxyId,
            proxyType: hasProxy ? item.proxyType || 'http' : 'noproxy',
            host: item.host || '',
            port: item.port || 0,
            proxyUserName: item.proxyUserName || '',
            proxyPassword: item.proxyPassword || '',
            browserFingerPrint: mergedFp,
          });

          if (!saved?.id) throw new Error('服务端未返回已创建窗口的 ID');
          completed.add(chosen[i]);
          errors.delete(chosen[i]);
          ok++;
          assertCurrent();
          if (!isMyGoDesktop && saved.localSaveWarning) localSaveFailures++;
          else if (!isMyGoDesktop && item.cookie && saved.id) {
            syncedCookies++;
            if (syncCookieBackup) {
              await api.backupBrowserCookie(saved.id, item.cookie).catch(() => {});
            }
          }

          // Collect account credentials for AutoFill vault sync
          const credUrl = (item.url || item.platform || '').trim();
          if (!isMyGoDesktop && syncAccountToAutoFill && credUrl && item.username) {
            collectedCreds.push({
              id: `imp-${saved?.id || i}-${Date.now()}`,
              url: credUrl,
              username: item.username,
              password: item.password || '',
            });
          }
        } catch (error) {
          assertCurrent();
          if (completed.has(chosen[i])) throw error;
          if (submitted) unconfirmed.add(chosen[i]);
          errors.set(chosen[i], cleanErrMsg(error));
          fail++;
        }
      }

      // Batch sync collected accounts (including any attached Chrome Password CSV) into AutoFill vault
      assertCurrent();
      let syncedCredCount = 0;
      if (!isMyGoDesktop && syncAccountToAutoFill && collectedCreds.length > 0) {
        try {
          setImportProgress('正在同步账号密码到自动填充库...');
          const extCfg = await api.getExtendedSettings();
          const existing = Array.isArray(extCfg.autoFillCredentials) ? extCfg.autoFillCredentials : [];
          const seen = new Set(existing.map((c) => `${(c.url || '').toLowerCase()}|${(c.username || '').toLowerCase()}`));
          const merged = [...existing];
          for (const c of collectedCreds) {
            const k = `${(c.url || '').toLowerCase()}|${(c.username || '').toLowerCase()}`;
            if (!seen.has(k)) {
              seen.add(k);
              merged.push(c);
              syncedCredCount++;
            }
          }
          if (syncedCredCount > 0) {
            assertCurrent();
            await api.saveExtendedSettings({ autoFillCredentials: merged });
          }
        } catch {
          // non-fatal if user lacks setting:manage perm
        }
      }

      assertCurrent();
      const extras = [
        syncedProxies > 0 ? `入代理池 ${syncedProxies} 条` : '',
        syncedCookies > 0 ? `含 Cookie ${syncedCookies} 个` : '',
        localSaveFailures ? `${localSaveFailures} 个窗口的本机 Cookie 写入未确认` : '',
        syncedCredCount > 0 ? `入自动填充库 ${syncedCredCount} 条账号` : '',
      ].filter(Boolean);
      onNotify(
        `导入完成：成功 ${ok} 个窗口${extras.length ? `（${extras.join('，')}）` : ''}${fail > 0 ? `，失败 ${fail} 个` : ''}`,
        ok > 0 && !localSaveFailures && !fail ? 'success' : 'error'
      );
      if (ok > 0) onSuccess();
      if (!fail) onClose();
      else {
        const remaining = preview.filter(row => !completed.has(row));
        const requested = new Set(chosen);
        setPreview(remaining);
        setSelectedIdx(new Set(remaining.flatMap((row, i) => requested.has(row) && !unconfirmed.has(row) ? [i] : [])));
        setImportErrors(errors);
      }
    } catch (error) {
      onNotify(cleanErrMsg(error), 'error');
    } finally {
      importRunning.current = false;
      setImporting(false);
      setImportProgress('');
    }
  };

  const activePreset = PROVIDER_PRESETS.find((p) => p.id === provider) || PROVIDER_PRESETS[0];

  return (
    <Modal
      title="导入本地其他指纹浏览器"
      description="支持比特浏览器 / 云登 YunLogin / AdsPower / MoreLogin / Dolphin 等一键拉取或文件迁移"
      width={920}
      onClose={() => { if (!importRunning.current) onClose(); }}
      bodyClassName="space-y-4"
      footer={
        <div className="w-full flex items-center justify-between gap-3">
          <div className="text-fine text-primary truncate">{importProgress}</div>
          <div className="flex items-center gap-2 shrink-0">
            <button type="button" disabled={importing} onClick={onClose} className="btn btn-pearl">
              取消
            </button>
            <button
              type="button"
              disabled={importing || selectedIdx.size === 0}
              onClick={handleImportSelected}
              className="btn btn-primary"
            >
              {importing && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              <span>{importing ? '导入中...' : `确认导入选中项 (${selectedIdx.size})`}</span>
            </button>
          </div>
        </div>
      }
    >
      <fieldset disabled={importing} className="min-w-0 border-0 p-0 space-y-4">
      {/* Mode Tabs */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <Segment<'api' | 'file' | 'probe'>
          value={tab}
          onChange={value => { invalidatePreview(); setTab(value); }}
          label="导入方式"
          options={[
            [
              'api',
              <span key="api" className="inline-flex items-center gap-1.5">
                <Plug className="w-3.5 h-3.5" />
                <span>本机 Local API 直连</span>
              </span>,
            ],
            [
              'file',
              <span key="file" className="inline-flex items-center gap-1.5">
                <FileSpreadsheet className="w-3.5 h-3.5" />
                <span>导出文件导入 (CSV/JSON)</span>
              </span>,
            ],
            ...(!isMyGoDesktop ? [[
              'probe',
              <span key="probe" className="inline-flex items-center gap-1.5">
                <Terminal className="w-3.5 h-3.5" />
                <span>运行时指纹采集</span>
              </span>,
            ] as const] : []),
          ]}
        />
      </div>

      {/* Local installation banner */}
      {detection && detection.installations.length > 0 && (
        <div className="px-3.5 py-2.5 rounded-md bg-primary-soft border border-primary/15 flex flex-wrap items-center justify-between gap-2 text-fine">
          <div className="flex items-center gap-2 flex-wrap">
            <span className="inline-flex items-center gap-1 font-semibold text-primary">
              <HardDrive className="w-3.5 h-3.5" />
              本机已检测到：
            </span>
            {detection.installations.map((inst) => (
              <span
                key={inst.provider}
                title={inst.note}
                className="px-2 py-0.5 rounded-full bg-canvas border border-black/[0.07] text-ink-80"
              >
                {inst.name}
                {inst.profileDirCount > 0 ? ` (${inst.profileDirCount} 个本地目录)` : ''}
              </span>
            ))}
          </div>
          <button type="button" onClick={() => void runDetect()} className="link text-fine">
            <RefreshCw className={`w-3 h-3 ${detecting ? 'animate-spin' : ''}`} />
            重新检测端口
          </button>
        </div>
      )}

      {/* Tab 1: Local API */}
      {tab === 'api' && (
        <div className="space-y-3.5">
          <div className="grid grid-cols-3 sm:grid-cols-6 gap-2">
            {PROVIDER_PRESETS.map((p) => {
              const st = detection?.providers.find((x) => x.id === p.id);
              const active = provider === p.id;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => handleSelectProvider(p.id)}
                  className={`p-2.5 rounded-md border text-left transition-all ${
                    active
                      ? 'border-primary bg-primary-soft text-primary shadow-xs'
                      : 'border-black/[0.07] bg-canvas hover:border-black/[0.15] text-ink'
                  }`}
                >
                  <div className="font-semibold text-fine truncate">{p.name}</div>
                  <div className="mt-1 flex items-center gap-1.5 text-micro">
                    <span className={`w-1.5 h-1.5 rounded-full ${st?.online ? 'bg-success-dark' : 'bg-chip'}`} />
                    <span className={st?.online ? 'text-success font-semibold' : 'text-ink-48'}>
                      {p.id === 'custom' ? '自定义' : st?.online ? '接口在线' : '未启动'}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>

          <div className="grid grid-cols-12 gap-3 items-end panel">
            <Field label="本地 API 地址" className={isMyGoDesktop && provider === 'custom' ? 'col-span-4' : 'col-span-5'}>
              <input
                value={baseUrl}
                onChange={e => { invalidatePreview(); setApiKey(''); setBaseUrl(e.target.value); }}
                placeholder="http://127.0.0.1:54345"
                className="field w-full font-mono text-fine"
              />
            </Field>
            {isMyGoDesktop && provider === 'custom' && (
              <Field label="请求方式" className="col-span-2">
                <select
                  value={customMethod}
                  onChange={e => {
                    invalidatePreview();
                    setCustomMethod(e.target.value === 'GET' ? 'GET' : 'POST');
                  }}
                  className="field w-full"
                >
                  <option value="POST">POST</option>
                  <option value="GET">GET</option>
                </select>
              </Field>
            )}
            <Field label={activePreset.keyLabel} className={isMyGoDesktop && provider === 'custom' ? 'col-span-3' : 'col-span-4'}>
              <input
                value={apiKey}
                onChange={e => { invalidatePreview(); setApiKey(e.target.value); }}
                placeholder="未开启鉴权可留空"
                className="field w-full"
              />
            </Field>
            <div className="col-span-3">
              <button
                type="button"
                disabled={fetching}
                onClick={handleFetchLocalApi}
                className="btn btn-primary w-full"
              >
                {fetching ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Download className="w-3.5 h-3.5" />}
                <span>{fetching ? '正在拉取...' : '一键拉取窗口'}</span>
              </button>
            </div>
          </div>

          <p className="text-fine text-ink-60">
            {isMyGoDesktop ? '请开启来源客户端的本地 API。轻量版可预览名称、分组、平台、启动网址、备注和标签，导入后使用普通窗口配置。' : '请先在本机打开目标浏览器并开启 Local API，也可以通过导出文件导入。'}
          </p>
        </div>
      )}

      {/* Tab 2: File Import */}
      {tab === 'file' && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="text-fine text-ink-60">来源模板：</span>
              <select value={fileSource} onChange={(e) => {
                if (isMyGoDesktop) invalidatePreview();
                setFileSource(e.target.value);
              }} className="field">
                <option value="yunlogin">云登 YunLogin 导出 (CSV/JSON)</option>
                <option value="bitbrowser">比特浏览器导出 (CSV/JSON)</option>
                <option value="adspower">AdsPower 导出 (CSV/JSON)</option>
                <option value="hubstudio">HubStudio / 紫鸟 / 通用格式</option>
              </select>
            </div>
            <label className="btn btn-pearl cursor-pointer">
              <Upload className="w-3.5 h-3.5 text-primary" />
              <span>选择 CSV / JSON 文件</span>
              <input type="file" accept=".json,.csv,.tsv,.txt" onChange={handleFileUpload} className="hidden" />
            </label>
          </div>
          <textarea
            rows={5}
            value={fileText}
            onChange={(e) => {
              if (isMyGoDesktop) invalidatePreview();
              setFileText(e.target.value);
            }}
            placeholder={isMyGoDesktop
              ? '粘贴 CSV、TSV 或 JSON 内容，也可直接选择导出文件。'
              : '直接选择文件，或粘贴 CSV / JSON 内容。\n自动识别中英文列名：店铺名称/窗口名称、分组、代理类型、代理IP、代理端口、代理账号、代理密码、UA、分辨率、WebGL厂商、WebGL显卡、时区、语言、Cookie、备注等（Excel 表格请先另存为 CSV UTF-8）'}
            className="field w-full font-mono text-fine"
          />
          {isMyGoDesktop && (
            <p className="text-fine text-ink-60">
              可导入窗口名称、分组、平台、账号名称、启动网址、代理、备注和标签。历史文件中的 Cookie、网站密码、2FA 密钥和指纹配置会跳过。
            </p>
          )}
          <div className="flex justify-end">
            <button type="button" disabled={isMyGoDesktop && !fileText.trim()} onClick={handleParseFile} className="btn btn-primary">
              解析并预览
            </button>
          </div>
        </div>
      )}

      {/* Tab 3: Runtime Fingerprint Probe */}
      {!isMyGoDesktop && tab === 'probe' && (
        <div className="space-y-3">
          <div className="panel space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-caption font-semibold text-ink">
                第一步：在目标指纹窗口中按 F12 → Console，粘贴运行采集脚本
              </span>
              <button
                type="button"
                onClick={() => {
                  navigator.clipboard?.writeText(PROBE_SNIPPET);
                  onNotify('采集脚本已复制到剪贴板', 'success');
                }}
                className="btn btn-primary btn-sm"
              >
                <Copy className="w-3.5 h-3.5" /> 复制采集脚本
              </button>
            </div>
            <pre className="p-3 rounded-sm bg-canvas border border-black/[0.07] text-ink-80 text-micro font-mono max-h-[104px] overflow-auto select-all">
              {PROBE_SNIPPET}
            </pre>
          </div>

          <Field label="第二步：将剪贴板中的真实指纹 JSON 粘贴到下方（支持单条对象或 JSON 数组批量导入）">
            <textarea
              rows={4}
              value={probeText}
              onChange={(e) => setProbeText(e.target.value)}
              placeholder='{"name":"云登店铺1","userAgent":"Mozilla/5.0 ...","resolution":"1920x1080","webglVendor":"...","webglRenderer":"..."}'
              className="field w-full font-mono text-fine"
            />
          </Field>
          <div className="flex justify-end">
            <button type="button" onClick={handleParseProbe} className="btn btn-primary">
              解析指纹并预览
            </button>
          </div>
        </div>
      )}

      {/* Unified Preview Table */}
      {preview.length > 0 && (
        <div className="space-y-3 pt-3 border-t border-divider">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-caption font-semibold text-ink tnum">
              <CheckCircle2 className="w-4 h-4 text-success" />
              <span>
                待导入预览（已选 {selectedIdx.size} / {preview.length} 个窗口）
              </span>
            </div>
            <div className="flex items-center gap-2 flex-wrap text-fine">
              {!isMyGoDesktop && tab === 'api' && ['yunlogin', 'bitbrowser', 'adspower'].includes(provider) && (
                <button
                  type="button"
                  disabled={capturing || importing || selectedIdx.size === 0}
                  onClick={handleDeepCapture}
                  className="btn btn-pearl btn-sm"
                  title="通过官方本地接口临时连接选中窗口，自动读取真实硬件指纹与全量 Cookie（含 HttpOnly 登录态），完成后自动关闭临时窗口"
                >
                  {capturing ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Download className="w-3.5 h-3.5 text-primary" />}
                  <span>{capturing ? '采集中...' : '深度采集指纹与Cookie'}</span>
                </button>
              )}
              {!isMyGoDesktop && <label className="btn btn-pearl btn-sm cursor-pointer">
                <Upload className="w-3.5 h-3.5 text-ink-60" />
                <span>
                  {extraChromeCreds.length > 0 ? `已附加 Chrome 密码 (${extraChromeCreds.length})` : '附加 Chrome 密码 CSV'}
                </span>
                <input type="file" accept=".csv,.tsv,.txt" onChange={handleChromePwdUpload} className="hidden" />
              </label>}
              <span className="text-ink-60">目标分组：</span>
              <select
                value={targetGroupMode}
                onChange={(e) => setTargetGroupMode(e.target.value)}
                className="field !h-7 text-fine"
              >
                <option value="auto">自动按原分组匹配 / 新建</option>
                <option value="">默认不分组</option>
                {groups.map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.groupName}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {/* All-in-one sync checkboxes */}
          {!metadataOnly && <div className="flex flex-wrap items-center gap-x-5 gap-y-2 px-3.5 py-2.5 rounded-sm bg-parchment border border-black/[0.04] text-fine text-ink-80">
            {!isMyGoDesktop && tab === 'api' && ['yunlogin', 'bitbrowser', 'adspower'].includes(provider) && (
              <label className="inline-flex items-center gap-1.5 cursor-pointer font-semibold text-primary">
                <input
                  type="checkbox"
                  checked={autoDeepCapture}
                  onChange={(e) => setAutoDeepCapture(e.target.checked)}
                />
                <span>导入时自动深度采集真实指纹与全量 Cookie（含 HttpOnly）</span>
              </label>
            )}
            <label className="inline-flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={syncProxyToPool}
                onChange={(e) => setSyncProxyToPool(e.target.checked)}
              />
              <span>代理同步入代理池并绑定</span>
            </label>
            {!isMyGoDesktop && (
              <>
                <label className="inline-flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={syncAccountToAutoFill}
                    onChange={(e) => setSyncAccountToAutoFill(e.target.checked)}
                  />
                  <span>账号密码同步入自动填充库</span>
                </label>
                <label className="inline-flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={syncCookieBackup}
                    onChange={(e) => setSyncCookieBackup(e.target.checked)}
                  />
                  <span>保留 Cookie（仅存本机，不上传服务端，启动自动注入）</span>
                </label>
              </>
            )}
          </div>}

          <div className="max-h-[240px] overflow-auto rounded-md border border-hairline">
            <table className="data-table">
              <thead>
                <tr>
                  <th className="w-10 !pl-3">
                    <input
                      type="checkbox"
                      checked={selectedIdx.size === preview.length}
                      onChange={(e) =>
                        setSelectedIdx(e.target.checked ? new Set(preview.map((_, i) => i)) : new Set())
                      }
                    />
                  </th>
                  <th>窗口名称</th>
                  <th>平台账号</th>
                  <th>{isMyGoDesktop ? '启动网址' : '系统 / 硬件指纹'}</th>
                  <th>代理</th>
                  {!isMyGoDesktop && <th className="text-center !pr-3">Cookie</th>}
                </tr>
              </thead>
              <tbody>
                {preview.map((item, idx) => (
                  <tr key={idx}>
                    <td className="!pl-3">
                      <input
                        type="checkbox"
                        checked={selectedIdx.has(idx)}
                        onChange={() => {
                          const next = new Set(selectedIdx);
                          if (next.has(idx)) next.delete(idx);
                          else next.add(idx);
                          setSelectedIdx(next);
                        }}
                      />
                    </td>
                    <td className="font-semibold text-ink max-w-[160px] truncate" title={item.name}>
                      {item.name}
                      {importErrors.has(item) && (
                        <span className="block whitespace-normal text-micro text-danger">{importErrors.get(item)}。请核对窗口列表后再勾选重试。</span>
                      )}
                      {item.groupName && <span className="ml-1.5 tag">{item.groupName}</span>}
                    </td>
                    <td className="text-ink-80 max-w-[130px] truncate" title={item.username || ''}>
                      {isMyGoDesktop ? [item.platform, item.username].filter(Boolean).join(' · ') || '—' : item.username ? (
                        <span className="inline-flex items-center gap-1">
                          <span>{item.username}</span>
                          {item.faSecretKey && <span className="tag tag-warning">2FA</span>}
                        </span>
                      ) : (
                        <span className="text-ink-48">—</span>
                      )}
                    </td>
                    {isMyGoDesktop ? (
                      <td className="text-ink-60 text-fine max-w-[230px] truncate" title={item.url}>{item.url || '—'}</td>
                    ) : <td
                      className="text-ink-60 text-fine max-w-[230px] truncate"
                      title={[
                        item.fingerprint.osName || 'Windows',
                        item.fingerprint.resolution || '',
                        item.fingerprint.userAgent ? `UA: ${item.fingerprint.userAgent}` : '',
                        item.fingerprint.webglRenderer ? `WebGL: ${item.fingerprint.webglRenderer}` : '',
                        item.fingerprint.timeZone ? `TZ: ${item.fingerprint.timeZone}` : '',
                      ]
                        .filter(Boolean)
                        .join(' | ')}
                    >
                      {[
                        item.fingerprint.osName || 'Windows',
                        item.fingerprint.resolution || '',
                        item.fingerprint.hardwareConcurrency ? `${item.fingerprint.hardwareConcurrency}核` : '',
                        item.fingerprint.webglRenderer ? item.fingerprint.webglRenderer.slice(0, 20) : '',
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                    </td>}
                    <td className="text-ink-60 font-mono text-micro tnum">
                      {item.host && item.port ? `${item.proxyType}://${item.host}:${item.port}` : '直连'}
                    </td>
                    {!isMyGoDesktop && <td className="text-center !pr-3">
                      {item.cookie ? (
                        <span className="tag tag-success">
                          {(() => {
                            try {
                              const p = JSON.parse(item.cookie);
                              if (Array.isArray(p)) return `${p.length} 条`;
                            } catch {}
                            return '有';
                          })()}
                        </span>
                      ) : (
                        <span className="text-ink-48">—</span>
                      )}
                    </td>}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
      </fieldset>
    </Modal>
  );
};
