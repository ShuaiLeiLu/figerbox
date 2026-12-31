import { desktopHost } from '../../desktopHost';
import React, { useEffect, useRef, useState } from 'react';
import { AppWindow, Cookie, Fingerprint, MapPin, Shuffle, Star } from 'lucide-react';
import { api } from '../../api';
import { Modal } from '../ui';
import type { BrowserFingerPrint, BrowserProfile, Group, IpGeoResult, ProxyItem } from '../../types';

import { checkFingerprintCompatibility, DEFAULT_FP, detectNoiseMode } from './profile/constants';
import { parseProxyQuickString } from './profile/parseProxy';
import { BaseSection } from './profile/BaseSection';
import { CookieSection } from './profile/CookieSection';
import { ProxySection } from './profile/ProxySection';
import { PreferenceSection } from './profile/PreferenceSection';
import { FingerprintSection } from './profile/FingerprintSection';

interface ProfileModalProps {
  open: boolean;
  editing: BrowserProfile | null;
  groups: Group[];
  proxies: ProxyItem[];
  onClose: () => void;
  onSaved: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

type SectionKey = 'base' | 'cookie' | 'proxy' | 'preference' | 'fingerprint';

const NAV_RAIL: {
  key: SectionKey;
  title: string;
  icon: React.FC<{ className?: string }>;
}[] = [
    { key: 'base', title: '基础设置', icon: AppWindow },
    { key: 'cookie', title: 'Cookie', icon: Cookie },
    { key: 'proxy', title: '代理设置', icon: MapPin },
    { key: 'preference', title: '常用设置', icon: Star },
    { key: 'fingerprint', title: '指纹设置', icon: Fingerprint },
  ];
const VISIBLE_NAV = NAV_RAIL;

const NEW_PROFILE: Partial<BrowserProfile> = {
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
};

function splitStartupUrls(value: string) {
  return value.split(/[\n,]/).map(part => part.trim()).filter(Boolean);
}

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
  const cookieEdited = useRef(false);

  const scrollRef = useRef<HTMLDivElement>(null);
  const secRefs = useRef<Record<SectionKey, HTMLDivElement | null>>({
    base: null,
    cookie: null,
    proxy: null,
    preference: null,
    fingerprint: null,
  });

  const [form, setForm] = useState<Partial<BrowserProfile>>({
    ...NEW_PROFILE,
    browserFingerPrint: { ...DEFAULT_FP },
  });

  useEffect(() => {
    if (!open) return;
    let active = true;
    cookieEdited.current = false;
    setActiveSec('base');
    setCheckRes(null);
    setCheckErr('');
    setUrlDraft('');
    if (editing) {
      setExtraUrls(splitStartupUrls(editing.url || ''));
      const unboundPool = editing.proxyMethod === 3 && !(editing.proxyId || '').trim();
      setForm({
        ...editing,
        proxyMethod: unboundPool ? 2 : editing.proxyMethod,
        proxyId: unboundPool ? '' : editing.proxyId || '',
        proxyType: unboundPool ? 'noproxy' : editing.proxyType,
        host: unboundPool ? '' : editing.host,
        port: unboundPool ? 0 : editing.port,
        tags: editing.tags || '',
        username: editing.username || '',
        password: editing.password || '',
        faSecretKey: editing.faSecretKey || '',
        allowMultiOpen: editing.allowMultiOpen ?? true,
        cookie: editing.cookie || '',
        browserFingerPrint: { ...DEFAULT_FP, ...editing.browserFingerPrint },
      });
      // Load local-only Cookie from this device (never stored on remote server)
      if (editing.id && desktopHost?.getLocalProfileCookie) {
        desktopHost
          .getLocalProfileCookie(editing.id)
          .then((localCk) => {
            if (active && !cookieEdited.current && localCk) setForm((prev) => ({ ...prev, cookie: localCk }));
          })
          .catch(() => {});
      }
    } else {
      setExtraUrls([]);
      api
        .randomFingerprint('Windows')
        .then((fp) => {
          if (!active) return;
          setForm({
            ...NEW_PROFILE,
            groupId: groups[0]?.id || '',
            browserFingerPrint: fp,
          });
        })
        .catch(() => {
          if (!active) return;
          setForm({
            ...NEW_PROFILE,
            groupId: groups[0]?.id || '',
            browserFingerPrint: { ...DEFAULT_FP, seed: Math.floor(100_000_000 + Math.random() * 899_999_999) },
          });
        });
    }
    return () => { active = false; };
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
    let current: SectionKey = 'base';
    for (const { key } of VISIBLE_NAV) {
      const el = secRefs.current[key];
      if (el && el.offsetTop - container.offsetTop <= top) {
        current = key;
      }
    }
    setActiveSec(current);
  };

  const handleRandomFp = async (osName?: string, noiseMode?: 'stealth' | 'isolation') => {
    try {
      const resolvedMode =
        noiseMode || (detectNoiseMode(fp) === 'stealth' ? 'stealth' : 'isolation');
      const newFp = await api.randomFingerprint(osName || fp.osName, undefined, resolvedMode);
      // Preserve the user's selected real kernel version when randomizing OS/UA/hardware,
      // but automatically upgrade unsupported non-catalog versions (e.g. 147/141) to a real kernel.
      const realMajors = new Set(['150', '148', '144', '142', '139', '138', '136', '135', '134', '133', '132', '130', '129']);
      const keepMajor = String(fp.coreVersion || '').trim().split('.')[0];
      if (keepMajor && realMajors.has(keepMajor) && keepMajor !== String(newFp.coreVersion || '').split('.')[0]) {
        newFp.coreVersion = keepMajor;
        if (fp.brandVersion && fp.brandVersion.startsWith(`${keepMajor}.`)) {
          newFp.brandVersion = fp.brandVersion;
        }
        if (newFp.userAgent) {
          newFp.userAgent = newFp.userAgent.replace(/Chrome\/\d{2,3}(?:\.\d+\.\d+\.\d+)?/i, `Chrome/${keepMajor}.0.0.0`);
        }
      }
      updateFp(newFp);
      onNotify(
        resolvedMode === 'stealth'
          ? '已随机生成高隐匿（零噪声）真机指纹配置'
          : '已随机生成强隔离真机指纹配置',
        'success',
      );
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleAddDraftUrls = () => {
    const lines = splitStartupUrls(urlDraft);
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

    if (form.proxyMethod === 3) {
      if (form.proxyId?.trim()) {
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
      } else {
        proxyType = 'noproxy';
        host = '';
        port = 0;
        proxyUserName = '';
        proxyPassword = '';
      }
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
    const compatErr = checkFingerprintCompatibility(fp);
    if (compatErr) {
      onNotify(compatErr, 'error');
      scrollToSection('fingerprint');
      return;
    }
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
      const draftLines = splitStartupUrls(urlDraft);
      const mergedUrls = [...extraUrls, ...draftLines.filter((u) => !extraUrls.includes(u))];
      let url = mergedUrls.join('\n');
      if (editing) {
        const original = editing.url || '';
        const originalUrls = splitStartupUrls(original);
        if (mergedUrls.length === originalUrls.length && mergedUrls.every((part, index) => part === originalUrls[index])) {
          // The chip list is a view of the stored value, not a format migration.
          url = original;
        }
      }
      const payload: Partial<BrowserProfile> = {
        ...form,
        url,
      };
      if (payload.proxyMethod === 3 && !(payload.proxyId || '').trim()) {
        payload.proxyMethod = 2;
        payload.proxyId = '';
        payload.proxyType = 'noproxy';
        payload.host = '';
        payload.port = 0;
        payload.proxyUserName = '';
        payload.proxyPassword = '';
        payload.enableSocks5Udp = false;
      } else if (payload.proxyMethod !== 3) {
        payload.proxyId = '';
        if (!payload.proxyType || payload.proxyType === 'noproxy') {
          payload.proxyType = 'noproxy';
          payload.host = '';
          payload.port = 0;
          payload.proxyUserName = '';
          payload.proxyPassword = '';
          payload.enableSocks5Udp = false;
        }
      }
      // Only send cookie when user explicitly edited it so untouched cookies on disk stay intact.
      if (!cookieEdited.current) delete payload.cookie;
      const saved = await api.saveBrowser(payload);
      onNotify(saved.localSaveWarning || (editing ? '窗口配置已更新' : '窗口创建成功'), saved.localSaveWarning ? 'error' : 'success');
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
    <Modal
      variant="drawer"
      title={editing ? `编辑窗口 #${editing.seq}` : '创建窗口'}
      width={720}
      closeOnEsc={false}
      onClose={onClose}
      onSubmit={handleSubmit}
      bodyClassName="!p-0 flex !overflow-hidden"
      footer={<>
        <button
          type="button"
          onClick={() => handleRandomFp(fp.osName)}
          className="btn btn-pearl rounded-full mr-auto"
        >
          <Shuffle className="w-3.5 h-3.5 text-primary" />
          <span>随机生成指纹</span>
        </button>
        <button
          type="button"
          onClick={onClose}
          className="btn btn-pearl"
        >
          取消
        </button>
        <button
          type="submit"
          disabled={saving}
          className="btn btn-primary"
        >
          {saving ? '保存中...' : '确定'}
        </button>
      </>}
    >
      {/* Left Vertical Icon Rail */}
      <div className="w-[144px] shrink-0 p-3 space-y-1 bg-parchment/85 border-r border-black/[0.06] select-none">
        {VISIBLE_NAV.map((item) => {
          const Icon = item.icon;
          const isActive = activeSec === item.key;
          return (
            <button
              key={item.key}
              type="button"
              onClick={() => scrollToSection(item.key)}
              className={`w-full h-9 px-2.5 flex items-center gap-2 rounded-sm text-caption ${
                isActive
                  ? 'bg-canvas text-ink font-semibold shadow-card'
                  : 'text-ink-80 hover:bg-black/[0.04] hover:text-ink'
              }`}
            >
              <Icon className={`w-4 h-4 shrink-0 ${isActive ? 'text-primary' : 'text-ink-60'}`} />
              <span>{item.title}</span>
            </button>
          );
        })}
      </div>

      {/* Right Scrollable 5-Section Form */}
      <div
        ref={scrollRef}
        onScroll={handleScroll}
        className="flex-1 overflow-y-auto px-6 py-5 space-y-7 text-caption"
      >
        <div ref={(el) => (secRefs.current.base = el)} className="scroll-mt-4">
          <BaseSection
            ordinary={false}
            form={form}
            setForm={setForm}
            nameLen={nameLen}
            groups={groups}
            checkDupByUser={checkDupByUser}
            setCheckDupByUser={setCheckDupByUser}
            onNotify={onNotify}
            urlDraft={urlDraft}
            setUrlDraft={setUrlDraft}
            handleAddDraftUrls={handleAddDraftUrls}
            extraUrls={extraUrls}
            setExtraUrls={setExtraUrls}
          />
        </div>

        <div ref={(el) => (secRefs.current.cookie = el)} className="scroll-mt-4">
          <CookieSection
            setForm={(update) => {
              cookieEdited.current = true;
              setForm(update);
            }}
            onNotify={onNotify}
            editing={editing}
            form={form}
          />
        </div>

        <div ref={(el) => (secRefs.current.proxy = el)} className="scroll-mt-4">
          <ProxySection
            form={form}
            setForm={setForm}
            proxies={proxies}
            handleHostBlur={handleHostBlur}
            checkingProxy={checkingProxy}
            handleCheckProxy={handleCheckProxy}
            checkRes={checkRes}
            checkErr={checkErr}
          />
        </div>

        <div ref={(el) => (secRefs.current.preference = el)} className="scroll-mt-4">
          <PreferenceSection
            ordinary={false}
            form={form}
            setForm={setForm}
            fp={fp}
            updateFp={updateFp}
          />
        </div>

        <div ref={(el) => (secRefs.current.fingerprint = el)} className="scroll-mt-4">
          <FingerprintSection
            ordinary={false}
            fp={fp}
            handleRandomFp={handleRandomFp}
            updateFp={updateFp}
          />
        </div>
      </div>

    </Modal>
  );
};
