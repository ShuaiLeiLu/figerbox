import React, { useEffect, useRef, useState } from 'react';
import {
  X,
  Shuffle,
  Wifi,
  CheckCircle2,
  AlertCircle,
  Loader2,
  AppWindow,
  Cookie,
  MapPin,
  Star,
  Fingerprint,
  Plus,
  Trash2,
  ClipboardPaste,
  RefreshCw,
} from 'lucide-react';
import { api } from '../api';
import type { BrowserFingerPrint, BrowserProfile, Group, IpGeoResult, ProxyItem } from '../types';

interface ProfileModalProps {
  open: boolean;
  editing: BrowserProfile | null;
  groups: Group[];
  proxies: ProxyItem[];
  onClose: () => void;
  onSaved: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const DEFAULT_FP: BrowserFingerPrint = {
  coreProduct: 'chrome',
  coreVersion: '148',
  ostype: 'PC',
  os: 'Win32',
  osName: 'Windows',
  osVersion: '11',
  platformVersion: '15.0.0',
  brand: 'Chrome',
  brandVersion: '148.0.7778.215',
  architecture: 'x86',
  bitness: 64,
  userAgent:
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
  seed: Math.floor(100_000_000 + Math.random() * 899_999_999),
  isIpCreateTimeZone: true,
  timeZone: '',
  webRTC: '3',
  ignoreHttpsErrors: false,
  position: '1',
  isIpCreatePosition: true,
  lat: '',
  lng: '',
  precisionData: '100',
  isIpCreateLanguage: true,
  languages: 'en-US,en',
  isIpCreateDisplayLanguage: false,
  displayLanguages: 'zh-CN',
  openWidth: 1280,
  openHeight: 720,
  resolutionType: '0',
  resolution: '1920x1080',
  devicePixelRatio: 1.0,
  fontType: '0',
  canvas: '0',
  webGL: '0',
  audioContext: '0',
  clientRectNoiseEnabled: true,
  hardwareConcurrency: '8',
  deviceMemory: '8',
  doNotTrack: '0',
  colorDepth: '24',
  disableGpu: false,
  muteAudio: false,
  disableNotifications: false,
  launchArgs: '',
};

const PLATFORM_PRESETS = [
  { label: '自定义平台', value: '' },
  { label: '抖音 (douyin.com)', value: 'https://www.douyin.com' },
  { label: 'TikTok (tiktok.com)', value: 'https://www.tiktok.com' },
  { label: 'Amazon (amazon.com)', value: 'https://www.amazon.com' },
  { label: 'Facebook (facebook.com)', value: 'https://www.facebook.com' },
  { label: 'Google (google.com)', value: 'https://www.google.com' },
  { label: 'X / Twitter (x.com)', value: 'https://x.com' },
  { label: 'Shopee (shopee.com)', value: 'https://shopee.com' },
];

const TIMEZONE_OPTIONS = [
  'Asia/Shanghai',
  'Asia/Hong_Kong',
  'Asia/Tokyo',
  'Asia/Singapore',
  'Asia/Seoul',
  'America/New_York',
  'America/Los_Angeles',
  'America/Chicago',
  'Europe/London',
  'Europe/Berlin',
  'Europe/Paris',
  'Australia/Sydney',
];

const LANGUAGE_OPTIONS = [
  { label: '英语 (美国) en-US', value: 'en-US,en' },
  { label: '中文 (简体) zh-CN', value: 'zh-CN,zh' },
  { label: '中文 (繁体) zh-TW', value: 'zh-TW,zh' },
  { label: '日语 ja-JP', value: 'ja-JP,ja' },
  { label: '韩语 ko-KR', value: 'ko-KR,ko' },
  { label: '英语 (英国) en-GB', value: 'en-GB,en' },
  { label: '德语 de-DE', value: 'de-DE,de' },
  { label: '法语 fr-FR', value: 'fr-FR,fr' },
  { label: '西班牙语 es-ES', value: 'es-ES,es' },
];

const RESOLUTION_OPTIONS = ['1920x1080', '2560x1440', '1600x900', '1536x864', '1440x900', '1366x768'];

type SectionKey = 'base' | 'cookie' | 'proxy' | 'preference' | 'fingerprint';

const NAV_RAIL: {
  key: SectionKey;
  title: string;
  color: string;
  activeBg: string;
  icon: React.FC<{ className?: string }>;
}[] = [
  { key: 'base', title: '基础设置', color: 'text-[#2563eb]', activeBg: 'bg-[#e8f0ff]', icon: AppWindow },
  { key: 'cookie', title: 'Cookie', color: 'text-[#7c3aed]', activeBg: 'bg-[#f3e8ff]', icon: Cookie },
  { key: 'proxy', title: '代理设置', color: 'text-[#f97316]', activeBg: 'bg-[#fff0e5]', icon: MapPin },
  { key: 'preference', title: '常用设置', color: 'text-[#10b981]', activeBg: 'bg-[#e6f9f1]', icon: Star },
  { key: 'fingerprint', title: '指纹设置', color: 'text-[#ef4444]', activeBg: 'bg-[#feeceb]', icon: Fingerprint },
];

function parseProxyQuickString(raw: string): {
  proxyType?: string;
  host: string;
  port?: number;
  username?: string;
  password?: string;
} | null {
  const s = raw.trim();
  if (!s || (!s.includes(':') && !s.includes('@'))) return null;
  let proxyType: string | undefined;
  let body = s;
  const schemeIdx = body.indexOf('://');
  if (schemeIdx !== -1) {
    const scheme = body.slice(0, schemeIdx).toLowerCase();
    if (['http', 'https', 'socks5', 'ssh'].includes(scheme)) {
      proxyType = scheme;
      body = body.slice(schemeIdx + 3);
    }
  }
  if (body.includes('@')) {
    const [auth, hp] = body.split('@');
    const [u, p] = auth.split(':');
    const lastColon = hp.lastIndexOf(':');
    if (lastColon === -1) return null;
    const port = Number(hp.slice(lastColon + 1));
    if (!port) return null;
    return { proxyType, host: hp.slice(0, lastColon), port, username: u || '', password: p || '' };
  }
  const parts = body.split(':');
  if (parts.length >= 2 && Number(parts[1]) > 0) {
    return {
      proxyType,
      host: parts[0],
      port: Number(parts[1]),
      username: parts[2] || '',
      password: parts[3] || '',
    };
  }
  return null;
}

const SectionHeading: React.FC<{ title: string }> = ({ title }) => (
  <div className="flex items-center gap-2 mb-3.5">
    <span className="w-[3.5px] h-[15px] rounded-full bg-[#2563eb]" />
    <span className="text-[14.5px] font-semibold text-[#1e293b]">{title}</span>
  </div>
);

const ToggleRow: React.FC<{
  label: string;
  desc?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}> = ({ label, desc, checked, onChange }) => (
  <div className="flex items-center justify-between gap-3 py-2.5 px-3 rounded-[9px] bg-[#f8fafd] border border-[#eef2f8]">
    <div className="min-w-0">
      <div className="text-[12.5px] font-medium text-[#334155]">{label}</div>
      {desc && <div className="text-[11px] text-[#94a3b8] mt-0.5 leading-snug">{desc}</div>}
    </div>
    <button
      type="button"
      onClick={() => onChange(!checked)}
      className={`relative w-[36px] h-[20px] shrink-0 rounded-full transition-colors ${
        checked ? 'bg-[#2563eb]' : 'bg-[#cbd5e1]'
      }`}
    >
      <span
        className={`absolute top-[2px] left-[2px] w-[16px] h-[16px] rounded-full bg-white shadow transition-transform ${
          checked ? 'translate-x-[16px]' : 'translate-x-0'
        }`}
      />
    </button>
  </div>
);

export const ProfileModal: React.FC<ProfileModalProps> = ({
  open,
  editing,
  groups,
  proxies,
  onClose,
  onSaved,
  onNotify,
}) => {
  const [activeSec, setActiveSec] = useState<SectionKey>('base');
  const [saving, setSaving] = useState(false);
  const [checkingProxy, setCheckingProxy] = useState(false);
  const [checkRes, setCheckRes] = useState<IpGeoResult | null>(null);
  const [checkErr, setCheckErr] = useState('');
  const [urlDraft, setUrlDraft] = useState('');
  const [extraUrls, setExtraUrls] = useState<string[]>([]);
  const [checkDupByUser, setCheckDupByUser] = useState(false);

  const scrollRef = useRef<HTMLDivElement>(null);
  const secRefs = useRef<Record<SectionKey, HTMLDivElement | null>>({
    base: null,
    cookie: null,
    proxy: null,
    preference: null,
    fingerprint: null,
  });

  const [form, setForm] = useState<Partial<BrowserProfile>>({
    id: '',
    name: '',
    tags: '',
    groupId: '',
    remark: '',
    platform: '',
    username: '',
    password: '',
    faSecretKey: '',
    allowMultiOpen: true,
    cookie: '',
    url: '',
    proxyMethod: 2,
    proxyId: '',
    proxyType: 'noproxy',
    host: '',
    port: 0,
    proxyUserName: '',
    proxyPassword: '',
    enableSocks5Udp: false,
    stopWhileNetError: false,
    stopWhileIpChange: false,
    stopWhileCountryChange: false,
    clearCacheFilesBeforeLaunch: false,
    browserFingerPrint: { ...DEFAULT_FP },
  });

  useEffect(() => {
    if (!open) return;
    setActiveSec('base');
    setCheckRes(null);
    setCheckErr('');
    setUrlDraft('');
    if (editing) {
      const urls = (editing.url || '')
        .split(/[\n,]/)
        .map((s) => s.trim())
        .filter(Boolean);
      setExtraUrls(urls);
      setForm({
        ...editing,
        tags: editing.tags || '',
        username: editing.username || '',
        password: editing.password || '',
        faSecretKey: editing.faSecretKey || '',
        allowMultiOpen: editing.allowMultiOpen ?? true,
        cookie: editing.cookie || '',
        browserFingerPrint: { ...DEFAULT_FP, ...editing.browserFingerPrint },
      });
    } else {
      setExtraUrls([]);
      api
        .randomFingerprint('Windows')
        .then((fp) => {
          setForm({
            id: '',
            name: '',
            tags: '',
            groupId: groups[0]?.id || '',
            remark: '',
            platform: '',
            username: '',
            password: '',
            faSecretKey: '',
            allowMultiOpen: true,
            cookie: '',
            url: '',
            proxyMethod: 2,
            proxyId: '',
            proxyType: 'noproxy',
            host: '',
            port: 0,
            proxyUserName: '',
            proxyPassword: '',
            enableSocks5Udp: false,
            stopWhileNetError: false,
            stopWhileIpChange: false,
            stopWhileCountryChange: false,
            clearCacheFilesBeforeLaunch: false,
            browserFingerPrint: fp,
          });
        })
        .catch(() => {
          setForm((prev) => ({
            ...prev,
            id: '',
            name: '',
            groupId: groups[0]?.id || '',
            browserFingerPrint: { ...DEFAULT_FP, seed: Math.floor(100_000_000 + Math.random() * 899_999_999) },
          }));
        });
    }
  }, [open, editing]);

  if (!open) return null;

  const fp = form.browserFingerPrint || DEFAULT_FP;
  const updateFp = (patch: Partial<BrowserFingerPrint>) => {
    setForm((prev) => ({
      ...prev,
      browserFingerPrint: { ...(prev.browserFingerPrint || DEFAULT_FP), ...patch },
    }));
  };

  const scrollToSection = (key: SectionKey) => {
    setActiveSec(key);
    const target = secRefs.current[key];
    if (target) {
      target.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  };

  const handleScroll = () => {
    const container = scrollRef.current;
    if (!container) return;
    const top = container.scrollTop + 40;
    const order: SectionKey[] = ['base', 'cookie', 'proxy', 'preference', 'fingerprint'];
    let current: SectionKey = 'base';
    for (const k of order) {
      const el = secRefs.current[k];
      if (el && el.offsetTop - container.offsetTop <= top) {
        current = k;
      }
    }
    setActiveSec(current);
  };

  const handleRandomFp = async (osName?: string) => {
    try {
      const newFp = await api.randomFingerprint(osName || fp.osName);
      updateFp(newFp);
      onNotify('已一键随机生成指纹配置', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleAddDraftUrls = () => {
    const lines = urlDraft
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (!lines.length) return;
    setExtraUrls((prev) => [...prev, ...lines.filter((u) => !prev.includes(u))]);
    setUrlDraft('');
  };

  const handleHostBlur = () => {
    if (!form.host) return;
    const parsed = parseProxyQuickString(form.host);
    if (parsed) {
      setForm((prev) => ({
        ...prev,
        proxyType: parsed.proxyType || (prev.proxyType === 'noproxy' ? 'socks5' : prev.proxyType),
        host: parsed.host,
        port: parsed.port || prev.port,
        proxyUserName: parsed.username !== undefined ? parsed.username : prev.proxyUserName,
        proxyPassword: parsed.password !== undefined ? parsed.password : prev.proxyPassword,
      }));
    }
  };

  const handleCheckProxy = async () => {
    let proxyType = form.proxyType || 'noproxy';
    let host = form.host || '';
    let port = Number(form.port || 0);
    let proxyUserName = form.proxyUserName || '';
    let proxyPassword = form.proxyPassword || '';

    if (form.proxyMethod === 3 && form.proxyId) {
      const bound = proxies.find((p) => p.id === form.proxyId);
      if (!bound) {
        onNotify('请先选择代理池中的代理 IP', 'error');
        return;
      }
      proxyType = bound.proxyType;
      host = bound.host;
      port = bound.port;
      proxyUserName = bound.proxyUserName;
      proxyPassword = bound.proxyPassword;
    }

    setCheckingProxy(true);
    setCheckRes(null);
    setCheckErr('');
    try {
      const res = await api.checkAgent({ proxyType, host, port, proxyUserName, proxyPassword });
      setCheckRes(res);
    } catch (e: unknown) {
      setCheckErr(String((e as Error).message || e));
    } finally {
      setCheckingProxy(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      if (checkDupByUser && form.platform?.trim() && form.username?.trim()) {
        const dupRes = await api.checkDuplicateUsername(
          form.platform.trim(),
          form.username.trim(),
          editing?.id || ''
        );
        if (dupRes.duplicate) {
          onNotify('检测到相同平台与用户名的重复窗口，已阻止创建！', 'error');
          setSaving(false);
          return;
        }
      }
      // Combine chip URLs + any pending textarea lines
      const draftLines = urlDraft
        .split(/[\n,]/)
        .map((s) => s.trim())
        .filter(Boolean);
      const mergedUrls = [...extraUrls, ...draftLines.filter((u) => !extraUrls.includes(u))];
      const payload: Partial<BrowserProfile> = {
        ...form,
        url: mergedUrls.join('\n'),
      };
      await api.saveBrowser(payload);
      onNotify(editing ? '窗口配置已更新' : '窗口创建成功', 'success');
      onSaved();
      onClose();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setSaving(false);
    }
  };

  const nameLen = (form.name || '').length;

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/35 backdrop-blur-[1px]">
      <form
        onSubmit={handleSubmit}
        className="w-[680px] max-w-[94vw] my-2.5 mr-2.5 rounded-[14px] bg-white shadow-[0_12px_40px_rgba(15,23,42,0.22)] flex flex-col overflow-hidden"
      >
        {/* Drawer Header */}
        <div className="h-[52px] shrink-0 flex items-center justify-between px-6 border-b border-[#f0f4fa]">
          <span className="font-semibold text-[15.5px] text-[#1e293b]">
            {editing ? `编辑窗口 #${editing.seq}` : '创建窗口'}
          </span>
          <button
            type="button"
            onClick={onClose}
            className="w-7 h-7 flex items-center justify-center rounded-lg text-[#64748b] hover:bg-[#f1f5f9] hover:text-[#1e293b] transition"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body: Left 5-icon Anchor Rail + Right Continuous Scroll Form (1:1 match to BitBrowser) */}
        <div className="flex-1 flex min-h-0 overflow-hidden">
          {/* Left Vertical Icon Rail */}
          <div className="w-[56px] shrink-0 pt-5 pb-4 flex flex-col items-center gap-3.5 border-r border-[#f1f5f9] bg-[#fcfdff]">
            {NAV_RAIL.map((item) => {
              const Icon = item.icon;
              const isActive = activeSec === item.key;
              return (
                <button
                  key={item.key}
                  type="button"
                  title={item.title}
                  onClick={() => scrollToSection(item.key)}
                  className={`w-[36px] h-[36px] flex items-center justify-center rounded-[10px] transition ${
                    isActive
                      ? `${item.activeBg} ${item.color} shadow-[0_2px_6px_rgba(15,23,42,0.06)] scale-105`
                      : `${item.color} opacity-65 hover:opacity-100 hover:bg-[#f1f5f9]`
                  }`}
                >
                  <Icon className="w-[18px] h-[18px]" />
                </button>
              );
            })}
          </div>

          {/* Right Scrollable 5-Section Form */}
          <div
            ref={scrollRef}
            onScroll={handleScroll}
            className="flex-1 overflow-y-auto px-6 py-5 space-y-7 text-[13px]"
          >
            {/* ==================== SECTION 1: 基础设置 ==================== */}
            <div ref={(el) => (secRefs.current.base = el)} className="scroll-mt-4">
              <SectionHeading title="基础设置" />
              <div className="space-y-4">
                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">窗口名称</label>
                    <div className="relative">
                      <input
                        maxLength={100}
                        value={form.name || ''}
                        onChange={(e) => setForm({ ...form, name: e.target.value })}
                        placeholder="自定义浏览器窗口名称"
                        className="w-full h-[36px] pl-3 pr-12 rounded-[8px] border border-[#dce4f2] text-[13px] text-[#1e293b] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] focus:ring-2 focus:ring-[#2563eb]/15 transition"
                      />
                      <span className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[11px] text-[#94a3b8]">
                        {nameLen}/100
                      </span>
                    </div>
                  </div>
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">标签</label>
                    <input
                      value={form.tags || ''}
                      onChange={(e) => setForm({ ...form, tags: e.target.value })}
                      placeholder="请输入标签（多个用逗号分隔）"
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] focus:ring-2 focus:ring-[#2563eb]/15 transition"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">选择分组</label>
                    <select
                      value={form.groupId || ''}
                      onChange={(e) => setForm({ ...form, groupId: e.target.value })}
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[13px] text-[#334155] focus:outline-none focus:border-[#2563eb]"
                    >
                      <option value="">选择分组（默认未分组）</option>
                      {groups.map((g) => (
                        <option key={g.id} value={g.id}>
                          {g.groupName}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">平台</label>
                    <select
                      value={
                        PLATFORM_PRESETS.some((p) => p.value === (form.platform || ''))
                          ? form.platform || ''
                          : '__custom__'
                      }
                      onChange={(e) => {
                        const v = e.target.value;
                        if (v !== '__custom__') setForm({ ...form, platform: v });
                      }}
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[13px] text-[#334155] focus:outline-none focus:border-[#2563eb]"
                    >
                      {PLATFORM_PRESETS.map((p) => (
                        <option key={p.label} value={p.value}>
                          {p.label}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">用户名</label>
                    <input
                      value={form.username || ''}
                      onChange={(e) => setForm({ ...form, username: e.target.value })}
                      placeholder="设置平台登录用户名"
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb]"
                    />
                  </div>
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">密码</label>
                    <input
                      type="password"
                      value={form.password || ''}
                      onChange={(e) => setForm({ ...form, password: e.target.value })}
                      placeholder="设置平台登录密码"
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb]"
                    />
                  </div>
                </div>

                <div className="flex items-center gap-3 text-[12.5px] text-[#475569]">
                  <span className="font-medium text-[#334155]">校验重复项</span>
                  <label className="inline-flex items-center gap-1.5 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      checked={checkDupByUser}
                      onChange={(e) => setCheckDupByUser(e.target.checked)}
                      className="rounded accent-[#2563eb]"
                    />
                    <span>根据用户名校验</span>
                  </label>
                </div>

                <div className="grid grid-cols-2 gap-4 items-start">
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">2FA秘钥</label>
                    <div className="flex gap-1.5">
                      <input
                        value={form.faSecretKey || ''}
                        onChange={(e) => setForm({ ...form, faSecretKey: e.target.value })}
                        placeholder="请输入 Base32 秘钥"
                        className="flex-1 h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb]"
                      />
                      {form.faSecretKey?.trim() && (
                        <button
                          type="button"
                          onClick={async () => {
                            try {
                              const r = await api.generateTotp(form.faSecretKey!.trim());
                              navigator.clipboard?.writeText(r.code);
                              onNotify(`2FA 验证码：${r.code}（剩余 ${r.remainingSeconds}s，已复制）`, 'success');
                            } catch (err: unknown) {
                              onNotify(String((err as Error).message || err), 'error');
                            }
                          }}
                          className="h-[36px] px-2.5 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12px] font-medium hover:bg-[#e0ecff] shrink-0"
                        >
                          获取验证码
                        </button>
                      )}
                    </div>
                  </div>
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">多开设置</label>
                    <div className="h-[36px] flex items-center gap-5 text-[13px] text-[#334155]">
                      <label className="inline-flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="radio"
                          name="multiOpen"
                          checked={form.allowMultiOpen !== false}
                          onChange={() => setForm({ ...form, allowMultiOpen: true })}
                          className="accent-[#2563eb]"
                        />
                        <span>允许</span>
                      </label>
                      <label className="inline-flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="radio"
                          name="multiOpen"
                          checked={form.allowMultiOpen === false}
                          onChange={() => setForm({ ...form, allowMultiOpen: false })}
                          className="accent-[#2563eb]"
                        />
                        <span>不允许</span>
                      </label>
                    </div>
                  </div>
                </div>

                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">备注</label>
                  <input
                    value={form.remark || ''}
                    onChange={(e) => setForm({ ...form, remark: e.target.value })}
                    placeholder="请填写浏览器窗口备注"
                    className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb]"
                  />
                </div>

                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">打开指定网址</label>
                  <div className="flex items-center gap-2">
                    <textarea
                      rows={3}
                      value={urlDraft}
                      onChange={(e) => setUrlDraft(e.target.value)}
                      placeholder={
                        '1.网址前请加http://或https://或chrome-extension://;\n2.输入框中支持输入多行网址，每行填写一条网址;\n3.网址输入后，请点击右侧的"+"按钮。'
                      }
                      className="flex-1 px-3 py-2 rounded-[8px] border border-[#dce4f2] text-[12.5px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] resize-none"
                    />
                    <button
                      type="button"
                      onClick={handleAddDraftUrls}
                      title="添加到打开网址列表"
                      className="w-8 h-8 shrink-0 rounded-full border border-[#cbd5e1] flex items-center justify-center text-[#64748b] hover:border-[#2563eb] hover:text-[#2563eb] hover:bg-[#eff5ff] transition"
                    >
                      <Plus className="w-4 h-4" />
                    </button>
                  </div>
                  {extraUrls.length > 0 && (
                    <div className="mt-2 space-y-1">
                      {extraUrls.map((u, idx) => (
                        <div
                          key={`${u}-${idx}`}
                          className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md bg-[#f8fafd] border border-[#e6edf7] text-[12px] text-[#334155]"
                        >
                          <span className="truncate font-mono">{u}</span>
                          <button
                            type="button"
                            onClick={() => setExtraUrls((prev) => prev.filter((_, i) => i !== idx))}
                            className="text-[#94a3b8] hover:text-red-500"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>

            <div className="h-[1px] bg-[#f1f5f9]" />

            {/* ==================== SECTION 2: Cookie ==================== */}
            <div ref={(el) => (secRefs.current.cookie = el)} className="scroll-mt-4">
              <div className="flex items-center justify-between mb-3.5">
                <div className="flex items-center gap-2">
                  <span className="w-[3.5px] h-[15px] rounded-full bg-[#7c3aed]" />
                  <span className="text-[14.5px] font-semibold text-[#1e293b]">Cookie</span>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        const txt = await navigator.clipboard.readText();
                        setForm((prev) => ({ ...prev, cookie: txt }));
                      } catch {
                        onNotify('请使用 Ctrl+V 手动粘贴 Cookie', 'info');
                      }
                    }}
                    className="inline-flex items-center gap-1 text-[12px] text-[#2563eb] hover:underline"
                  >
                    <ClipboardPaste className="w-3.5 h-3.5" />
                    <span>粘贴</span>
                  </button>
                  {editing?.id && (
                    <>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            await api.backupBrowserCookie(editing.id, form.cookie || '');
                            onNotify('Cookie 已备份至服务端', 'success');
                          } catch (err: unknown) {
                            onNotify(String((err as Error).message || err), 'error');
                          }
                        }}
                        className="text-[12px] text-[#2563eb] hover:underline"
                      >
                        备份
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            const res = await api.restoreBrowserCookie(editing.id);
                            setForm((prev) => ({ ...prev, cookie: res.cookiesJson || '' }));
                            onNotify(`还原成功（备份时间：${res.createdTime}）`, 'success');
                          } catch (err: unknown) {
                            onNotify(String((err as Error).message || err), 'error');
                          }
                        }}
                        className="text-[12px] text-emerald-600 hover:underline"
                      >
                        还原
                      </button>
                    </>
                  )}
                  {form.cookie && (
                    <button
                      type="button"
                      onClick={() => setForm((prev) => ({ ...prev, cookie: '' }))}
                      className="text-[12px] text-[#94a3b8] hover:text-red-500"
                    >
                      清空
                    </button>
                  )}
                </div>
              </div>
              <textarea
                rows={3}
                value={form.cookie || ''}
                onChange={(e) => setForm({ ...form, cookie: e.target.value })}
                placeholder='选填，支持数组包含 JSON 格式的 Cookie，例如 [{"name":"sid","value":"...","domain":".example.com"}]'
                className="w-full px-3 py-2 rounded-[8px] border border-[#dce4f2] font-mono text-[12px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] resize-none"
              />
            </div>

            <div className="h-[1px] bg-[#f1f5f9]" />

            {/* ==================== SECTION 3: 代理设置 ==================== */}
            <div ref={(el) => (secRefs.current.proxy = el)} className="scroll-mt-4">
              <SectionHeading title="代理设置" />
              <div className="space-y-4">
                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理方式</label>
                  <div className="inline-flex rounded-[8px] bg-[#f1f5fb] p-1 gap-1">
                    <button
                      type="button"
                      onClick={() => setForm({ ...form, proxyMethod: 2 })}
                      className={`px-3.5 py-1.5 rounded-[6px] text-[12.5px] transition ${
                        form.proxyMethod !== 3
                          ? 'bg-white text-[#2563eb] font-medium shadow-sm'
                          : 'text-[#64748b] hover:text-[#1e293b]'
                      }`}
                    >
                      自定义代理
                    </button>
                    <button
                      type="button"
                      onClick={() => setForm({ ...form, proxyMethod: 3 })}
                      className={`px-3.5 py-1.5 rounded-[6px] text-[12.5px] transition ${
                        form.proxyMethod === 3
                          ? 'bg-white text-[#2563eb] font-medium shadow-sm'
                          : 'text-[#64748b] hover:text-[#1e293b]'
                      }`}
                    >
                      从代理 IP 池选择
                    </button>
                  </div>
                </div>

                {form.proxyMethod === 3 ? (
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">选择代理 IP</label>
                    <select
                      value={form.proxyId || ''}
                      onChange={(e) => {
                        const pid = e.target.value;
                        const px = proxies.find((p) => p.id === pid);
                        setForm({
                          ...form,
                          proxyId: pid,
                          proxyType: px ? px.proxyType : 'noproxy',
                          host: px ? px.host : '',
                          port: px ? px.port : 0,
                        });
                      }}
                      className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[13px] text-[#334155]"
                    >
                      <option value="">-- 请选择代理池中的代理 --</option>
                      {proxies.map((p) => (
                        <option key={p.id} value={p.id}>
                          [{p.proxyType.toUpperCase()}] {p.host}:{p.port}
                          {p.countryName ? ` (${p.countryName})` : ''}
                        </option>
                      ))}
                    </select>
                  </div>
                ) : (
                  <div className="space-y-3.5">
                    <div>
                      <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理类型</label>
                      <select
                        value={form.proxyType || 'noproxy'}
                        onChange={(e) => setForm({ ...form, proxyType: e.target.value })}
                        className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[13px] text-[#334155]"
                      >
                        <option value="noproxy">不使用代理（直连本地网络）</option>
                        <option value="socks5">SOCKS5</option>
                        <option value="http">HTTP</option>
                        <option value="https">HTTPS</option>
                        <option value="ssh">SSH 隧道</option>
                      </select>
                    </div>

                    {form.proxyType && form.proxyType !== 'noproxy' && (
                      <>
                        <div className="grid grid-cols-3 gap-3">
                          <div className="col-span-2">
                            <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理主机</label>
                            <input
                              value={form.host || ''}
                              onChange={(e) => setForm({ ...form, host: e.target.value })}
                              onBlur={handleHostBlur}
                              placeholder="支持“代理类型://主机:端口:账号:密码”自动拆分"
                              className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb]"
                            />
                          </div>
                          <div>
                            <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理端口</label>
                            <input
                              type="number"
                              value={form.port || ''}
                              onChange={(e) => setForm({ ...form, port: Number(e.target.value) })}
                              placeholder="请输入端口"
                              className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px] focus:outline-none focus:border-[#2563eb]"
                            />
                          </div>
                        </div>

                        <div className="grid grid-cols-2 gap-3">
                          <div>
                            <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理账号</label>
                            <input
                              value={form.proxyUserName || ''}
                              onChange={(e) => setForm({ ...form, proxyUserName: e.target.value })}
                              placeholder="请输入账号（选填）"
                              className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px]"
                            />
                          </div>
                          <div>
                            <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">代理密码</label>
                            <input
                              type="password"
                              value={form.proxyPassword || ''}
                              onChange={(e) => setForm({ ...form, proxyPassword: e.target.value })}
                              placeholder="请输入密码（选填）"
                              className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] text-[13px]"
                            />
                          </div>
                        </div>
                      </>
                    )}
                  </div>
                )}

                <div className="flex items-center gap-3 pt-1">
                  <button
                    type="button"
                    disabled={checkingProxy}
                    onClick={handleCheckProxy}
                    className="inline-flex items-center gap-1.5 h-[34px] px-4 rounded-[8px] border border-[#2563eb] text-[#2563eb] text-[12.5px] font-medium hover:bg-[#eff5ff] disabled:opacity-60 transition"
                  >
                    {checkingProxy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Wifi className="w-3.5 h-3.5" />}
                    <span>代理检测</span>
                  </button>
                  {checkRes && (
                    <span className="inline-flex items-center gap-1.5 text-[12px] text-emerald-700 bg-emerald-50 border border-emerald-200 px-3 py-1 rounded-md">
                      <CheckCircle2 className="w-3.5 h-3.5" />
                      {checkRes.ip} · {checkRes.countryName} ({checkRes.countryCode}) · {checkRes.timeZone} · {checkRes.latencyMs}ms
                    </span>
                  )}
                  {checkErr && (
                    <span className="inline-flex items-center gap-1.5 text-[12px] text-red-600 bg-red-50 border border-red-200 px-3 py-1 rounded-md">
                      <AlertCircle className="w-3.5 h-3.5" />
                      {checkErr}
                    </span>
                  )}
                </div>
              </div>
            </div>

            <div className="h-[1px] bg-[#f1f5f9]" />

            {/* ==================== SECTION 4: 常用设置 ==================== */}
            <div ref={(el) => (secRefs.current.preference = el)} className="scroll-mt-4">
              <SectionHeading title="常用设置" />
              <div className="grid grid-cols-2 gap-2.5">
                <ToggleRow
                  label="网络故障停止打开"
                  desc="代理或网络不可达时阻止启动"
                  checked={!!form.stopWhileNetError}
                  onChange={(v) => setForm({ ...form, stopWhileNetError: v })}
                />
                <ToggleRow
                  label="IP发生变化停止打开"
                  desc="当前出口 IP 与上次不一致时停止"
                  checked={!!form.stopWhileIpChange}
                  onChange={(v) => setForm({ ...form, stopWhileIpChange: v })}
                />
                <ToggleRow
                  label="IP对应国家/地区变化停止打开"
                  desc="出口国家变化时自动风控拦截"
                  checked={!!form.stopWhileCountryChange}
                  onChange={(v) => setForm({ ...form, stopWhileCountryChange: v })}
                />
                <ToggleRow
                  label="启动前删除缓存文件"
                  desc="每次打开前清空临时缓存（保留扩展）"
                  checked={!!form.clearCacheFilesBeforeLaunch}
                  onChange={(v) => setForm({ ...form, clearCacheFilesBeforeLaunch: v })}
                />
                <ToggleRow
                  label="禁止网页弹出消息通知"
                  desc="屏蔽网站通知权限弹窗"
                  checked={!!fp.disableNotifications}
                  onChange={(v) => updateFp({ disableNotifications: v })}
                />
                <ToggleRow
                  label="启动时静音"
                  desc="默认静音该窗口所有标签页音频"
                  checked={!!fp.muteAudio}
                  onChange={(v) => updateFp({ muteAudio: v })}
                />
                <ToggleRow
                  label="使用硬件加速模式"
                  desc="开启 GPU 硬件加速提升渲染流畅度"
                  checked={!fp.disableGpu}
                  onChange={(v) => updateFp({ disableGpu: !v })}
                />
                <ToggleRow
                  label="忽略HTTPS证书错误"
                  desc="自签名或异常证书页面直接打开"
                  checked={!!fp.ignoreHttpsErrors}
                  onChange={(v) => updateFp({ ignoreHttpsErrors: v })}
                />
                <ToggleRow
                  label="禁止加载图片"
                  desc="节省代理流量（0KB 表示屏蔽全部图片）"
                  checked={!!fp.abortImage}
                  onChange={(v) => updateFp({ abortImage: v, abortImageMaxSize: v ? (fp.abortImageMaxSize ?? 0) : 10 })}
                />
                <ToggleRow
                  label="禁止视频自动播放"
                  desc="禁止视频自动播放与预加载"
                  checked={!!fp.abortMedia}
                  onChange={(v) => updateFp({ abortMedia: v })}
                />
                <ToggleRow
                  label="禁止弹出谷歌翻译"
                  desc="关闭浏览器自动弹出谷歌翻译浮窗"
                  checked={!!fp.disableTranslatePopup}
                  onChange={(v) => updateFp({ disableTranslatePopup: v })}
                />
                <ToggleRow
                  label="禁止保存密码弹窗"
                  desc="不再弹出浏览器保存密码提示框"
                  checked={!!fp.credentialsEnableService}
                  onChange={(v) => updateFp({ credentialsEnableService: v })}
                />
                <ToggleRow
                  label="禁止网站读取剪贴板"
                  desc="拦截网页默认读取剪贴板内容"
                  checked={!!fp.disableClipboard}
                  onChange={(v) => updateFp({ disableClipboard: v })}
                />
                <ToggleRow
                  label="省内存模式"
                  desc="自动释放闲置标签页内存占用"
                  checked={!!fp.memorySaver}
                  onChange={(v) => updateFp({ memorySaver: v })}
                />
                <ToggleRow
                  label="启动前删除 Cookie"
                  desc="每次打开窗口前自动清空本地 Cookie"
                  checked={!!fp.clearCookiesBeforeLaunch}
                  onChange={(v) => updateFp({ clearCookiesBeforeLaunch: v })}
                />
                <ToggleRow
                  label="启动前删除历史记录"
                  desc="每次打开窗口前自动清空浏览历史"
                  checked={!!fp.clearHistoriesBeforeLaunch}
                  onChange={(v) => updateFp({ clearHistoriesBeforeLaunch: v })}
                />
                <ToggleRow
                  label="启动时随机指纹"
                  desc="每次启动该窗口均重新随机生成指纹"
                  checked={!!fp.randomFingerprintOnLaunch}
                  onChange={(v) => updateFp({ randomFingerprintOnLaunch: v })}
                />
                <ToggleRow
                  label="关闭后继续运行后台应用"
                  desc="关闭浏览器后允许后台应用常驻"
                  checked={!!fp.enableBackgroundMode}
                  onChange={(v) => updateFp({ enableBackgroundMode: v })}
                />
              </div>
            </div>

            <div className="h-[1px] bg-[#f1f5f9]" />

            {/* ==================== SECTION 5: 指纹设置 (6 exact BitBrowser sub-groups) ==================== */}
            <div ref={(el) => (secRefs.current.fingerprint = el)} className="scroll-mt-4">
              <SectionHeading title="指纹设置" />
              <div className="space-y-4">
                {/* 5.1 浏览器与系统 */}
                <div className="rounded-[10px] border border-[#edf2fa] bg-[#fbfdff] p-4 space-y-3">
                  <div className="text-[12.5px] font-semibold text-[#475569]">浏览器与系统</div>
                  <div className="grid grid-cols-3 gap-3">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">浏览器内核版本</label>
                      <input
                        readOnly
                        value={`Chrome ${fp.coreVersion || '148'}`}
                        className="w-full h-[34px] px-3 rounded-[7px] border border-[#e3eaf5] bg-[#f4f7fc] text-[12.5px] text-[#475569]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">操作系统</label>
                      <select
                        value={fp.osName}
                        onChange={(e) => handleRandomFp(e.target.value)}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="Windows">Windows</option>
                        <option value="macOS">macOS</option>
                        <option value="Linux">Linux</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">平台版本</label>
                      <input
                        value={fp.platformVersion}
                        onChange={(e) => updateFp({ platformVersion: e.target.value })}
                        className="w-full h-[34px] px-3 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      />
                    </div>
                  </div>
                  <div>
                    <div className="flex items-center justify-between mb-1">
                      <label className="text-[12px] text-[#64748b]">User-Agent</label>
                      <button
                        type="button"
                        onClick={() => handleRandomFp(fp.osName)}
                        className="inline-flex items-center gap-1 text-[11.5px] text-[#2563eb] hover:underline"
                      >
                        <RefreshCw className="w-3 h-3" />
                        <span>换一换</span>
                      </button>
                    </div>
                    <input
                      value={fp.userAgent}
                      onChange={(e) => updateFp({ userAgent: e.target.value })}
                      placeholder="建议自动生成"
                      className="w-full h-[34px] px-3 rounded-[7px] border border-[#dce4f2] bg-white font-mono text-[11.5px] text-[#334155]"
                    />
                  </div>
                </div>

                {/* 5.2 区域与网络 */}
                <div className="rounded-[10px] border border-[#edf2fa] bg-[#fbfdff] p-4 space-y-3">
                  <div className="text-[12.5px] font-semibold text-[#475569]">区域与网络</div>
                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <div className="flex items-center justify-between mb-1">
                        <label className="text-[12px] text-[#64748b]">时区</label>
                        <label className="inline-flex items-center gap-1 text-[11.5px] text-[#2563eb] cursor-pointer">
                          <input
                            type="checkbox"
                            checked={fp.isIpCreateTimeZone}
                            onChange={(e) => updateFp({ isIpCreateTimeZone: e.target.checked })}
                            className="accent-[#2563eb]"
                          />
                          <span>跟随 IP</span>
                        </label>
                      </div>
                      <select
                        disabled={fp.isIpCreateTimeZone}
                        value={fp.timeZone || 'Asia/Shanghai'}
                        onChange={(e) => updateFp({ timeZone: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px] disabled:bg-[#f4f7fc] disabled:text-[#94a3b8]"
                      >
                        {TIMEZONE_OPTIONS.map((tz) => (
                          <option key={tz} value={tz}>
                            {tz}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">WebRTC</label>
                      <select
                        value={fp.webRTC}
                        onChange={(e) => updateFp({ webRTC: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="3">替换（禁用非代理 UDP，推荐）</option>
                        <option value="2">禁用 WebRTC</option>
                        <option value="0">真实（使用本地真实 IP）</option>
                      </select>
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <div className="flex items-center justify-between mb-1">
                        <label className="text-[12px] text-[#64748b]">语言</label>
                        <label className="inline-flex items-center gap-1 text-[11.5px] text-[#2563eb] cursor-pointer">
                          <input
                            type="checkbox"
                            checked={fp.isIpCreateLanguage}
                            onChange={(e) => updateFp({ isIpCreateLanguage: e.target.checked })}
                            className="accent-[#2563eb]"
                          />
                          <span>跟随 IP</span>
                        </label>
                      </div>
                      <select
                        disabled={fp.isIpCreateLanguage}
                        value={fp.languages}
                        onChange={(e) => updateFp({ languages: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px] disabled:bg-[#f4f7fc] disabled:text-[#94a3b8]"
                      >
                        {LANGUAGE_OPTIONS.map((l) => (
                          <option key={l.value} value={l.value}>
                            {l.label}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <div className="flex items-center justify-between mb-1">
                        <label className="text-[12px] text-[#64748b]">地理位置</label>
                        {fp.position === '1' && (
                          <label className="inline-flex items-center gap-1 text-[11.5px] text-[#2563eb] cursor-pointer">
                            <input
                              type="checkbox"
                              checked={fp.isIpCreatePosition}
                              onChange={(e) => updateFp({ isIpCreatePosition: e.target.checked })}
                              className="accent-[#2563eb]"
                            />
                            <span>跟随 IP</span>
                          </label>
                        )}
                      </div>
                      <select
                        value={fp.position}
                        onChange={(e) => updateFp({ position: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="1">允许（自动模拟经纬度）</option>
                        <option value="0">询问</option>
                        <option value="2">禁止</option>
                      </select>
                    </div>
                  </div>

                  {fp.position === '1' && !fp.isIpCreatePosition && (
                    <div className="grid grid-cols-3 gap-2.5">
                      <input
                        value={fp.lat}
                        onChange={(e) => updateFp({ lat: e.target.value })}
                        placeholder="纬度（如 35.6762）"
                        className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                      <input
                        value={fp.lng}
                        onChange={(e) => updateFp({ lng: e.target.value })}
                        placeholder="经度（如 139.6503）"
                        className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                      <input
                        value={fp.precisionData}
                        onChange={(e) => updateFp({ precisionData: e.target.value })}
                        placeholder="精度（米）"
                        className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                    </div>
                  )}
                </div>

                {/* 5.3 显示与图形 */}
                <div className="rounded-[10px] border border-[#edf2fa] bg-[#fbfdff] p-4 space-y-3">
                  <div className="text-[12.5px] font-semibold text-[#475569]">显示与图形</div>
                  <div className="grid grid-cols-3 gap-3">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">窗口宽度</label>
                      <input
                        type="number"
                        value={fp.openWidth}
                        onChange={(e) => updateFp({ openWidth: Number(e.target.value) })}
                        className="w-full h-[34px] px-3 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">窗口高度</label>
                      <input
                        type="number"
                        value={fp.openHeight}
                        onChange={(e) => updateFp({ openHeight: Number(e.target.value) })}
                        className="w-full h-[34px] px-3 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">分辨率</label>
                      <select
                        value={fp.resolution}
                        onChange={(e) => updateFp({ resolution: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        {RESOLUTION_OPTIONS.map((r) => (
                          <option key={r} value={r}>
                            {r}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>
                  <div className="grid grid-cols-3 gap-3">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">Canvas</label>
                      <select
                        value={fp.canvas}
                        onChange={(e) => updateFp({ canvas: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机噪声（C++ 底层）</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">WebGL 图像</label>
                      <select
                        value={fp.webGL}
                        onChange={(e) => updateFp({ webGL: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机噪声（C++ 底层）</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">ClientRects</label>
                      <select
                        value={fp.clientRectNoiseEnabled ? '0' : '1'}
                        onChange={(e) => updateFp({ clientRectNoiseEnabled: e.target.value === '0' })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机噪声</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                  </div>
                  <div className="grid grid-cols-3 gap-3 pt-1">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">设备类型 (PC / 移动端)</label>
                      <select
                        value={fp.ostype || 'PC'}
                        onChange={(e) => {
                          const v = e.target.value;
                          if (v === 'Android') {
                            updateFp({
                              ostype: 'Android',
                              resolution: '412x915',
                              devicePixelRatio: 2.625,
                              userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Mobile Safari/537.36',
                            });
                          } else if (v === 'iOS') {
                            updateFp({
                              ostype: 'iOS',
                              resolution: '390x844',
                              devicePixelRatio: 3.0,
                              userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1',
                            });
                          } else {
                            updateFp({ ostype: 'PC', resolution: '1920x1080', devicePixelRatio: 1.0 });
                          }
                        }}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="PC">PC 电脑端</option>
                        <option value="Android">Android 手机端</option>
                        <option value="iOS">iOS 苹果手机端</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">WebGL 厂商 (Vendor)</label>
                      <input
                        value={fp.webglVendor || ''}
                        onChange={(e) => updateFp({ webglMetaMode: '1', webglVendor: e.target.value })}
                        placeholder="Google Inc. (NVIDIA)"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">WebGL 渲染器 (Renderer)</label>
                      <input
                        value={fp.webglRenderer || ''}
                        onChange={(e) => updateFp({ webglMetaMode: '1', webglRenderer: e.target.value })}
                        placeholder="ANGLE (NVIDIA, RTX 3060...)"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                    </div>
                  </div>
                </div>

                {/* 5.4 媒体与设备 + 5.5 安全与隐私 */}
                <div className="rounded-[10px] border border-[#edf2fa] bg-[#fbfdff] p-4 space-y-3">
                  <div className="text-[12.5px] font-semibold text-[#475569]">媒体与设备 · 安全与隐私</div>
                  <div className="grid grid-cols-3 gap-3">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">AudioContext</label>
                      <select
                        value={fp.audioContext}
                        onChange={(e) => updateFp({ audioContext: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机噪声</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">媒体设备 ID</label>
                      <select
                        value={fp.mediaDevice || '0'}
                        onChange={(e) => updateFp({ mediaDevice: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机匹配</option>
                        <option value="1">真实设备</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">Speech Voices</label>
                      <select
                        value={fp.speechVoices || '0'}
                        onChange={(e) => updateFp({ speechVoices: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机匹配</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">设备名称 (ComputerName)</label>
                      <input
                        value={fp.computerName || ''}
                        onChange={(e) => updateFp({ computerName: e.target.value })}
                        placeholder="DESKTOP-XXXXXX"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px] font-mono"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">MAC 地址</label>
                      <input
                        value={fp.macAddress || ''}
                        onChange={(e) => updateFp({ macAddress: e.target.value })}
                        placeholder="AA-BB-CC-DD-EE-FF"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px] font-mono"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">端口扫描保护白名单</label>
                      <input
                        value={fp.portScanWhitelist || ''}
                        onChange={(e) => updateFp({ portScanProtect: true, portScanWhitelist: e.target.value })}
                        placeholder="如 80,443 (留空拦截全部)"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">字体</label>
                      <select
                        value={fp.fontType}
                        onChange={(e) => updateFp({ fontType: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">随机替换</option>
                        <option value="1">真实</option>
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">SSL 禁用特性</label>
                      <input
                        value={fp.sslDisableFeatures || ''}
                        onChange={(e) => updateFp({ sslDisableFeatures: e.target.value })}
                        placeholder="选填（十六进制套件）"
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">Do Not Track</label>
                      <select
                        value={fp.doNotTrack}
                        onChange={(e) => updateFp({ doNotTrack: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        <option value="0">默认</option>
                        <option value="1">开启</option>
                        <option value="2">关闭</option>
                      </select>
                    </div>
                  </div>
                </div>

                {/* 5.6 硬件与高级 */}
                <div className="rounded-[10px] border border-[#edf2fa] bg-[#fbfdff] p-4 space-y-3">
                  <div className="text-[12.5px] font-semibold text-[#475569]">硬件与高级</div>
                  <div className="grid grid-cols-3 gap-3">
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">CPU 核心数</label>
                      <select
                        value={fp.hardwareConcurrency}
                        onChange={(e) => updateFp({ hardwareConcurrency: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        {['2', '4', '6', '8', '12', '16'].map((c) => (
                          <option key={c} value={c}>
                            {c} 核
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">设备内存</label>
                      <select
                        value={fp.deviceMemory}
                        onChange={(e) => updateFp({ deviceMemory: e.target.value })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                      >
                        {['2', '4', '8', '16', '32'].map((m) => (
                          <option key={m} value={m}>
                            {m} GB
                          </option>
                        ))}
                      </select>
                    </div>
                    <div>
                      <label className="block text-[12px] text-[#64748b] mb-1">指纹种子 (Seed)</label>
                      <input
                        type="number"
                        value={fp.seed}
                        onChange={(e) => updateFp({ seed: Number(e.target.value) })}
                        className="w-full h-[34px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white font-mono text-[12px]"
                      />
                    </div>
                  </div>
                  <div>
                    <label className="block text-[12px] text-[#64748b] mb-1">自定义启动参数（逗号分隔）</label>
                    <input
                      value={fp.launchArgs || ''}
                      onChange={(e) => updateFp({ launchArgs: e.target.value })}
                      placeholder="选填，如 --force-dark-mode"
                      className="w-full h-[34px] px-3 rounded-[7px] border border-[#dce4f2] bg-white font-mono text-[12px]"
                    />
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Drawer Footer: exact 1:1 layout — Left blue '一键随机生成指纹配置', Right '取消' + '确定' */}
        <div className="h-[60px] shrink-0 px-6 border-t border-[#f0f4fa] bg-white flex items-center justify-between">
          <button
            type="button"
            onClick={() => handleRandomFp(fp.osName)}
            className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
          >
            <Shuffle className="w-4 h-4" />
            <span>一键随机生成指纹配置</span>
          </button>
          <div className="flex items-center gap-2.5">
            <button
              type="button"
              onClick={onClose}
              className="h-[36px] px-5 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px] hover:bg-[#f8fafc] transition"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={saving}
              className="h-[36px] px-6 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_2px_8px_rgba(37,99,235,0.28)] disabled:opacity-60 transition"
            >
              {saving ? '保存中...' : '确定'}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
};
