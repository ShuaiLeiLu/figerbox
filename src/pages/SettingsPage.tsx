import { desktopHost, isMyGoDesktop } from '../desktopHost';
import React, { useEffect, useRef, useState } from 'react';
import { Copy, Download, FolderOpen, Loader2, Plus, RefreshCw, Save, Sparkles, Trash2, Upload } from 'lucide-react';
import { Card, confirmDialog, Field, PageHeader, SearchBox, Segment, SettingRow, Switch } from '../components/ui';
import { api, getAuthToken, getBackendUrl, isProductionBuild } from '../api';
import type { AppUpdateStatus, AutoFillCredential, ExtendedSettings, McpClientStatus, McpServerInfo, UserAccount } from '../types';

interface SettingsPageProps {
  currentUser: UserAccount;
  appVersion?: string;
  updateStatus?: AppUpdateStatus | null;
  onOpenUpdateModal?: () => void;
  onOpenFavorites?: () => void;
  onOpenAiAgent?: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

function changedSettings(current: ExtendedSettings, original: ExtendedSettings): Partial<ExtendedSettings> {
  return Object.fromEntries((Object.keys(current) as (keyof ExtendedSettings)[])
    .filter(key => current[key] !== original[key])
    .map(key => [key, current[key]]));
}

const CATEGORIES = [
  { id: 'all', label: '全部设置' },
  { id: 'startup', label: '启动与关闭' },
  { id: 'ui', label: '界面与交互' },
  { id: 'browser', label: '缓存与下载' },
  { id: 'windows', label: '多窗口与防护' },
  { id: 'network', label: isProductionBuild ? '网络与 API' : '网络与 Local API' },
];

export const SettingsPage: React.FC<SettingsPageProps> = ({
  currentUser,
  appVersion,
  updateStatus,
  onOpenUpdateModal,
  onOpenFavorites,
  onOpenAiAgent,
  onNotify,
}) => {
  const [topTab, setTopTab] = useState<'global' | 'windowPref' | 'bookmarks'>('global');
  const [cat, setCat] = useState('all');
  const [search, setSearch] = useState('');
  const [cfg, setCfg] = useState<ExtendedSettings | null>(null);
  const baseline = useRef<ExtendedSettings | null>(null);
  const [loadError, setLoadError] = useState('');
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [localApiStatus, setLocalApiStatus] = useState<{ port: number; listening: boolean; error: string } | null>(null);
  const [mcpInfo, setMcpInfo] = useState<McpServerInfo | null>(null);
  const [mcpClientTab, setMcpClientTab] = useState<'claude' | 'codex' | 'cursor' | 'cli'>('claude');
  const [mcpToolset, setMcpToolset] = useState<'safe' | 'core' | 'full'>('safe');
  const [mcpClients, setMcpClients] = useState<McpClientStatus[]>([]);
  const [mcpInstalling, setMcpInstalling] = useState(false);
  const [saving, setSaving] = useState(false);

  // Add autofill credential inline state
  const [newCred, setNewCred] = useState({ url: '', username: '', password: '' });

  const canManage =
    currentUser.userType <= 2 || currentUser.permissions.includes('setting:manage');

  useEffect(() => {
    let active = true;
    setLoadError('');
    api
      .getExtendedSettings()
      .then(d => { if (active) { baseline.current = d; setCfg(d); } })
      .catch(e => { if (active) setLoadError(String(e.message || e)); });
    return () => { active = false; };
  }, [loadAttempt]);

  useEffect(() => {
    const status = desktopHost?.getLocalApiStatus;
    if (!status) return;
    let active = true;
    let retry: ReturnType<typeof setTimeout>;
    const refresh = async () => {
      try {
        const value = await status();
        if (!active) return;
        setLocalApiStatus(value);
        if (['STARTING', 'EADDRINUSE'].includes(value.error)) retry = setTimeout(refresh, 2000);
      } catch (err) {
        if (active) onNotify(err instanceof Error ? err.message : String(err), 'error');
      }
    };
    void refresh();
    desktopHost?.mcpInfo?.().then(info => { if (active) setMcpInfo(info); }).catch(() => {});
    desktopHost?.mcpDetectClients?.().then(res => { if (active) setMcpClients(res.clients || []); }).catch(() => {});
    return () => { active = false; clearTimeout(retry); };
  }, [onNotify]);

  const handleSave = async () => {
    if (!cfg || !baseline.current) return;
    const session = getAuthToken();
    const server = getBackendUrl();
    setSaving(true);
    try {
      const saved = await api.saveExtendedSettings(changedSettings(cfg, baseline.current));
      if (getAuthToken() !== session || getBackendUrl() !== server) {
        throw new Error('服务端设置已保存，登录会话已切换，本机设置请在当前账号下重新确认。');
      }
      baseline.current = saved;
      setCfg(current => current && ({ ...saved, ...changedSettings(current, cfg) }));
      if (desktopHost?.applyAppSettings) {
        try {
          await desktopHost.applyAppSettings({
            openAtLogin: cfg.openAtLogin === saved.openAtLogin ? saved.openAtLogin : undefined,
            closeAction: cfg.closeAction === saved.closeAction ? saved.closeAction : undefined,
            softwareLaunch: cfg.softwareLaunch === saved.softwareLaunch ? saved.softwareLaunch : undefined,
          });
        } catch (err) {
          throw new Error(`服务端设置已保存，本机应用设置失败，请重试。\n${err instanceof Error ? err.message : String(err)}`);
        }
      }
      onNotify('保存成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const handleResetToken = async () => {
    const ok = await confirmDialog({
      title: '重置 Token',
      message: '重置后旧 Token 会立即失效，正在使用它的程序需要换成新的。',
      confirmText: '重置',
      danger: true,
    });
    if (!ok) return;
    try {
      const res = await api.resetLocalApiToken();
      setCfg((prev) => (prev ? { ...prev, localApiToken: res.localApiToken } : prev));
      onNotify('重置 Token 成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleCopyToken = () => {
    if (!cfg?.localApiToken) return;
    navigator.clipboard?.writeText(cfg.localApiToken);
    onNotify('已复制 Local API Token', 'success');
  };

  const handlePickDir = async (field: 'cacheDir' | 'downloadDir') => {
    if (!desktopHost?.selectDirectory) return onNotify('请在客户端中选择目录', 'info');
    try {
      const dir = await desktopHost.selectDirectory(cfg?.[field] || undefined, field === 'cacheDir' ? 'cache' : undefined);
      if (dir) setCfg(prev => prev && ({ ...prev, [field]: dir }));
    } catch (err) {
      onNotify(`无法选择本机目录，请重试。\n${err instanceof Error ? err.message : String(err)}`, 'error');
    }
  };

  const handleClearAllCache = async () => {
    const ok = await confirmDialog({
      title: '清空全部缓存',
      message: '会清除全部未运行窗口的本地缓存，确定清空吗？',
      confirmText: '清空',
      danger: true,
    });
    if (!ok) return;
    if (!desktopHost?.clearAllLocalCache) return onNotify('请在客户端中操作', 'info');
    try {
      const res = await desktopHost.clearAllLocalCache();
      onNotify(`已清空 ${res.cleared} 个窗口本地缓存`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleAutoCleanNow = async () => {
    if (!cfg || !Number.isSafeInteger(cfg.autoDeleteCacheDays) || cfg.autoDeleteCacheDays < 1) {
      return onNotify('请输入至少 1 天的整数', 'error');
    }
    if (!desktopHost?.autoCleanOldCache) return onNotify('请在客户端中操作', 'info');
    try {
      const res = await desktopHost.autoCleanOldCache(cfg.autoDeleteCacheDays);
      onNotify(`检测完成，已清理 ${res.cleared} 个过期缓存目录`, 'success');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), 'error');
    }
  };

  const handleBookmarkFileUpload = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    if (!file || !cfg) return;
    const html = await file.text();
    try {
      const res = await api.importBookmarksHtml(
        html,
        cfg.bookmarksMode === 'replace' ? 'replace' : 'merge',
        false
      );
      if (baseline.current) baseline.current = { ...baseline.current, bookmarks: res.bookmarks, bookmarksMode: res.mode };
      setCfg(current => current && ({ ...current, bookmarks: res.bookmarks }));
      onNotify(`成功导入 ${res.count} 条 Chrome 书签`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      ev.target.value = '';
    }
  };

  const handleAddCred = () => {
    if (!cfg) return;
    if (!newCred.url.trim() || !newCred.username.trim()) {
      return onNotify('请填写网站 URL 与用户名', 'error');
    }
    const item: AutoFillCredential = {
      id: `${Date.now()}`,
      url: newCred.url.trim(),
      username: newCred.username.trim(),
      password: newCred.password,
    };
    setCfg({ ...cfg, autoFillCredentials: [...(cfg.autoFillCredentials || []), item] });
    setNewCred({ url: '', username: '', password: '' });
  };

  if (!cfg) {
    return (
      <div className="h-full flex items-center justify-center gap-2 bg-parchment text-ink-60 text-caption">
        {loadError ? <>
          <span role="alert">{loadError}</span>
          <button className="btn btn-pearl" onClick={() => setLoadAttempt(n => n + 1)}>重试</button>
        </> : <>
          <Loader2 className="w-4 h-4 animate-spin text-primary" />
          <span>正在加载系统设置...</span>
        </>}
      </div>
    );
  }

  const kw = search.trim().toLowerCase();
  const matchSection = (secId: string, keywords: string) => {
    if (cat !== 'all' && cat !== secId) return false;
    if (!kw) return true;
    return keywords.toLowerCase().includes(kw);
  };

  return (
    <div className="page">
      <PageHeader
        title="系统设置"
        tabs={
          <Segment
            value={topTab}
            onChange={setTopTab}
            options={[
              ['global', '全局设置'],
              ['windowPref', '创建窗口偏好'],
              ['bookmarks', '书签与自动填充'],
            ]}
          />
        }
      >
        {topTab === 'global' && (
          <SearchBox value={search} onChange={setSearch} placeholder="搜索设置项" className="w-48" />
        )}
        {canManage && (
          <button
            disabled={saving}
            onClick={handleSave}
            className="btn btn-primary"
          >
            <Save className="w-4 h-4" />
            <span>{saving ? '保存中...' : '保存设置'}</span>
          </button>
        )}
      </PageHeader>

      {/* Tab 1: Global Settings */}
      {topTab === 'global' && (
        <div className="flex-1 flex min-h-0 overflow-hidden bg-parchment">
          <div className="w-48 shrink-0 bg-parchment border-r border-black/[0.06] p-3 space-y-1 overflow-y-auto select-none">
            {CATEGORIES.map((c) => (
              <button
                key={c.id}
                onClick={() => setCat(c.id)}
                className={`w-full text-left h-[34px] px-3 rounded-sm text-caption ${
                  cat === c.id
                    ? 'bg-canvas text-ink font-semibold shadow-card'
                    : 'text-ink-80 hover:bg-black/[0.04] hover:text-ink'
                }`}
              >
                {c.label}
              </button>
            ))}
          </div>

          <div className="flex-1 overflow-auto p-6 text-caption bg-parchment">
            <div className="max-w-[920px] mx-auto space-y-4">
            {/* Startup & Close */}
            {matchSection('startup', '启动 关闭 开机 自启 托盘 窗口样式 版本 更新 升级') && (
              <>
              {isMyGoDesktop && onOpenUpdateModal && (
                <Card title="客户端版本与更新" description="查看当前客户端版本，并通过签名更新源一键检查、下载和安装新版本。">
                  <SettingRow
                    label={`当前版本 v${updateStatus?.currentVersion || appVersion || '1.0.0'}`}
                    desc={
                      updateStatus?.availableVersion && ['available', 'ready', 'deferred'].includes(updateStatus.state)
                        ? `发现可用新版本 v${updateStatus.availableVersion}（${updateStatus.state === 'ready' || updateStatus.state === 'deferred' ? '已校验待重启安装' : '可下载'}）`
                        : updateStatus?.message || '仅替换客户端应用文件，保留用户设置、已有环境和兼容内核缓存'
                    }
                  >
                    <button type="button" onClick={onOpenUpdateModal} className="btn btn-pearl">
                      <Download className="w-3.5 h-3.5" />
                      <span>
                        {updateStatus && ['ready', 'deferred'].includes(updateStatus.state)
                          ? '重启并更新'
                          : '检查更新'}
                      </span>
                    </button>
                  </SettingRow>
                </Card>
              )}
              <Card title="启动与关闭行为" description="管理软件开机启动、窗口显示与关闭最小化托盘。">
                <SettingRow label="加入开机启动" desc="系统启动时自动运行智纹浏览器">
                  <Switch checked={cfg.openAtLogin} onChange={(v) => setCfg({ ...cfg, openAtLogin: v })} label="加入开机启动" />
                </SettingRow>
                <SettingRow label="软件启动后样式">
                  <select
                    value={cfg.softwareLaunch}
                    onChange={(e) => setCfg({ ...cfg, softwareLaunch: e.target.value })}
                    className="field"
                  >
                    <option value="normal">默认</option>
                    <option value="maximized">最大化全屏</option>
                    <option value="tray">最小化至托盘</option>
                  </select>
                </SettingRow>
                <SettingRow label="关闭软件时">
                  <select
                    value={cfg.closeAction}
                    onChange={(e) => setCfg({ ...cfg, closeAction: e.target.value })}
                    className="field"
                  >
                    <option value="exit">直接退出软件</option>
                    <option value="tray">最小化至系统托盘</option>
                  </select>
                </SettingRow>
              </Card>
              </>
            )}

            {/* UI & Interaction */}
            {matchSection('ui', '界面 角标 标题 缩放 窗口打开形式') && (
              <Card title="界面与交互体验" description="管理浏览器角标、默认打开形式与网页缩放。">
                <SettingRow label="自定义浏览器角标">
                  <select
                    value={cfg.badgeMode}
                    onChange={(e) => setCfg({ ...cfg, badgeMode: e.target.value })}
                    className="field"
                  >
                    <option value="none">不展示角标</option>
                    <option value="seq">展示窗口序号</option>
                    <option value="name">展示窗口名称（前3位）</option>
                    <option value="remark">展示窗口备注</option>
                    <option value="id">展示窗口 ID（后5位）</option>
                  </select>
                </SettingRow>
                <SettingRow label="浏览器窗口打开形式">
                  <select
                    value={cfg.browserOpenForm}
                    onChange={(e) => setCfg({ ...cfg, browserOpenForm: e.target.value })}
                    className="field"
                  >
                    <option value="remember">记住上次打开位置和大小</option>
                    <option value="position">指定位置正常打开</option>
                    <option value="maximize">屏幕最大化</option>
                    <option value="minimize">任务栏最小化</option>
                  </select>
                </SettingRow>
                <SettingRow label="全局网页缩放比例 (%)">
                  <input
                    type="number"
                    min={50}
                    max={200}
                    value={cfg.pageZoom}
                    onChange={(e) => setCfg({ ...cfg, pageZoom: Number(e.target.value) || 100 })}
                    className="field w-24 text-right"
                  />
                </SettingRow>
              </Card>
            )}

            {/* Cache & Download */}
            {matchSection('browser', '缓存 目录 下载 清理 天数') && (
              <Card title="浏览器缓存与文件下载" description="管理本地浏览器缓存目录、自动清理策略与下载路径。">
                <div className="py-2 space-y-2 border-t border-divider">
                  <div className="text-ink">浏览器缓存目录</div>
                  <div className="flex gap-2">
                    <input
                      value={cfg.cacheDir}
                      onChange={(e) => setCfg({ ...cfg, cacheDir: e.target.value })}
                      className="field flex-1"
                    />
                    <button
                      onClick={() => handlePickDir('cacheDir')}
                      className="btn btn-pearl"
                    >
                      <FolderOpen className="w-3.5 h-3.5" /> 变更目录
                    </button>
                    <button
                      onClick={handleClearAllCache}
                      className="btn btn-danger"
                    >
                      <Trash2 className="w-3.5 h-3.5" /> 清空全部缓存
                    </button>
                  </div>
                </div>
                <SettingRow label="自动删除缓存（天数）" desc="填写大于 0 的天数后自动清理超期缓存，0 为不自动清理">
                  <input
                    type="number"
                    min={0}
                    value={cfg.autoDeleteCacheDays}
                    onChange={(e) => setCfg({ ...cfg, autoDeleteCacheDays: Number(e.target.value) || 0 })}
                    className="field w-20 text-right"
                  />
                  <span className="text-ink-60 text-fine">天</span>
                  <button
                    onClick={handleAutoCleanNow}
                    className="btn btn-pearl"
                  >
                    立即检测并删除
                  </button>
                </SettingRow>
                <div className="py-2 space-y-2 border-t border-divider">
                  <div className="text-ink">文件保存及下载目录</div>
                  <div className="flex gap-2">
                    <input
                      value={cfg.downloadDir}
                      onChange={(e) => setCfg({ ...cfg, downloadDir: e.target.value })}
                      placeholder="留空则使用系统默认下载目录"
                      className="field flex-1"
                    />
                    <button
                      onClick={() => handlePickDir('downloadDir')}
                      className="btn btn-pearl"
                    >
                      选择目录
                    </button>
                    <select
                      value={cfg.downloadMode}
                      onChange={(e) => setCfg({ ...cfg, downloadMode: e.target.value })}
                      className="field"
                    >
                      <option value="per_window">按窗口序号分文件夹</option>
                      <option value="same_dir">保存至同一文件夹</option>
                    </select>
                  </div>
                </div>
                <SettingRow label="下载前询问每个文件的保存位置">
                  <Switch checked={cfg.promptForDownload} onChange={(v) => setCfg({ ...cfg, promptForDownload: v })} label="下载前询问每个文件的保存位置" />
                </SettingRow>
              </Card>
            )}

            {/* Multi-window & Performance */}
            {matchSection('windows', '批量 打开间隔 性能 内存 磁盘 进程守护 仿真输入') && (
              <Card title="多窗口管理与性能防护" description="管理批量启动间隔、内存/磁盘极限保护及进程守护。">
                <SettingRow label="批量打开窗口时间间隔 (ms)">
                  <input
                    type="number"
                    min={100}
                    value={cfg.batchOpenIntervalMs}
                    onChange={(e) => setCfg({ ...cfg, batchOpenIntervalMs: Number(e.target.value) || 1500 })}
                    className="field w-28 text-right"
                  />
                </SettingRow>
                <SettingRow label="开启性能监控" desc="内存或磁盘达到极限值时自动停止继续打开新窗口">
                  <Switch checked={cfg.perfGuardEnabled} onChange={(v) => setCfg({ ...cfg, perfGuardEnabled: v })} label="开启性能监控" />
                </SettingRow>
                {cfg.perfGuardEnabled && (
                  <div className="grid grid-cols-2 gap-x-6 pl-4 border-t border-divider">
                    <SettingRow label="最大内存使用率 (%)">
                      <input
                        type="number"
                        min={50}
                        max={99}
                        value={cfg.maxMemPercent}
                        onChange={(e) => setCfg({ ...cfg, maxMemPercent: Number(e.target.value) || 90 })}
                        className="field w-20 text-right"
                      />
                    </SettingRow>
                    <SettingRow label="最低磁盘剩余 (GB)">
                      <input
                        type="number"
                        min={1}
                        step={0.5}
                        value={cfg.minFreeDiskGb}
                        onChange={(e) => setCfg({ ...cfg, minFreeDiskGb: Number(e.target.value) || 2 })}
                        className="field w-20 text-right"
                      />
                    </SettingRow>
                  </div>
                )}
                <SettingRow label="进程守护定时清理间隔（分钟）" desc="定时清理异常残留浏览器进程，0 为关闭">
                  <input
                    type="number"
                    min={0}
                    value={cfg.processProtectMinutes}
                    onChange={(e) => setCfg({ ...cfg, processProtectMinutes: Number(e.target.value) || 0 })}
                    className="field w-24 text-right"
                  />
                </SettingRow>
                <SettingRow label="仿真输入延迟 (ms)">
                  <input
                    type="number"
                    min={10}
                    max={2000}
                    value={cfg.autoPasteDelayMs}
                    onChange={(e) => setCfg({ ...cfg, autoPasteDelayMs: Number(e.target.value) || 80 })}
                    className="field w-24 text-right"
                  />
                </SettingRow>
              </Card>
            )}

            {/* Network & Local API Auth */}
            {matchSection('network', '网络 代理 Local API Token X-API-KEY 鉴权 端口 提取IP MCP AI Agent Claude Codex Cursor') && (
              <Card title={isProductionBuild ? '网络代理与 API' : '网络代理与 Local API 鉴权'} description={isProductionBuild ? undefined : "供 Playwright / Puppeteer / Selenium 自动化脚本通过本地 API 端口调用。"}>
                <SettingRow
                  label="本机 Local API 地址"
                  desc="默认端口 54345，登录桌面端后可从本机调用。"
                >
                  <div className="flex items-center gap-2">
                    {localApiStatus?.error !== 'DISABLED' && (
                      <span className="tag font-mono">
                        http://127.0.0.1:{localApiStatus?.port || 54345}
                      </span>
                    )}
                    {localApiStatus && (
                      <span
                        className={`tag ${
                          localApiStatus.listening
                            ? 'text-emerald-600'
                            : 'text-amber-600'
                        }`}
                      >
                        {localApiStatus.listening
                          ? '已监听'
                          : ({
                              EADDRINUSE: '端口被占用，等待自动重试',
                              BACKEND_CONFLICT: '与后端服务使用同一端口，请调整端口后重启客户端',
                              PREVIEW_DISABLED: '本机接口未启用',
                              DISABLED: '本机接口未启用',
                              STARTING: '正在启动',
                              INVALID_PORT: '配置的端口无效',
                            }[localApiStatus.error] ?? (localApiStatus.error || '未启动'))}
                      </span>
                    )}
                  </div>
                </SettingRow>
                <SettingRow label={isProductionBuild ? '正式云端 API 地址' : '后端 API 地址'}>
                  <span className="tag font-mono">{getBackendUrl()}</span>
                </SettingRow>
                {!isProductionBuild && (
                  <>
                    <SettingRow
                      label="允许使用 Local API Token"
                      desc={
                        <>
                          开启后，外部脚本可通过 <code>X-API-KEY</code> 请求头调用。关闭后仅接受有效登录会话。
                        </>
                      }
                    >
                      <Switch
                        disabled={!cfg.localApiToken}
                        checked={cfg.localApiAuthEnabled}
                        onChange={(v) => setCfg({ ...cfg, localApiAuthEnabled: v })}
                        label="允许使用 Local API Token"
                      />
                    </SettingRow>
                    <div className="py-2 space-y-2 border-t border-divider">
                      <div className="text-caption text-ink">
                        Local API Token
                      </div>
                      <div className="flex gap-2">
                        <input
                          readOnly
                          value={cfg.localApiToken || ''}
                          className="field flex-1 font-mono"
                        />
                        <button
                          onClick={handleCopyToken}
                          disabled={!cfg.localApiToken}
                          className="btn btn-pearl"
                        >
                          <Copy className="w-3.5 h-3.5" /> 复制
                        </button>
                        <button
                          onClick={handleResetToken}
                          disabled={!cfg.localApiToken}
                          className="btn btn-pearl"
                        >
                          <RefreshCw className="w-3.5 h-3.5" /> 重置 Token
                        </button>
                      </div>
                    </div>
                  </>
                )}
                <SettingRow label="动态代理提取 IP 成功后等待时间 (ms)">
                  <input
                    type="number"
                    min={0}
                    max={30000}
                    value={cfg.extractWaitingMs}
                    onChange={(e) => setCfg({ ...cfg, extractWaitingMs: Number(e.target.value) || 0 })}
                    className="field w-28 text-right"
                  />
                </SettingRow>
                <div className="py-2 space-y-2 border-t border-divider">
                  <div className="text-ink">代理 IP 黑名单（直连不走代理，节省代理流量）</div>
                  <div className="text-fine text-ink-60">
                    支持通配符，多个域名用逗号分隔，如 <code>*.fbcdn.net,*.googleapis.com</code>
                  </div>
                  <textarea
                    rows={2}
                    value={cfg.proxyBlacklist || ''}
                    onChange={(e) => setCfg({ ...cfg, proxyBlacklist: e.target.value })}
                    placeholder="例如：*.fbcdn.net,*.googleapis.com"
                    className="field w-full font-mono"
                  />
                </div>
              </Card>
            )}

            {/* AI Agent & MCP Server Integration */}
            {matchSection('network', 'AI Agent MCP Claude Code Codex Cursor Antigravity Windsurf CLI 助手 工具 控窗') && (() => {
              const port = mcpInfo?.port || localApiStatus?.port || 54345;
              const exePath = mcpInfo?.executablePath || 'fingerbox-host';
              const httpUrl = mcpInfo?.httpUrl || `http://127.0.0.1:${port}/mcp`;
              const snippets = {
                claude: `claude mcp add fingerbox -- "${exePath}" --mcp --port ${port} --toolset ${mcpToolset}`,
                codex: `[mcp_servers.fingerbox]\ncommand = "${exePath.replace(/\\/g, '\\\\')}"\nargs = ["--mcp", "--port", "${port}", "--toolset", "${mcpToolset}"]`,
                cursor: JSON.stringify(
                  {
                    mcpServers: {
                      fingerbox: {
                        command: exePath,
                        args: ['--mcp', '--port', String(port), '--toolset', mcpToolset],
                      },
                    },
                  },
                  null,
                  2,
                ),
                cli: `# 1. 一键给本机已安装的 Coding Agent 写入 MCP + SKILL.md\n"${exePath}" --install-mcp --toolset ${mcpToolset} --port ${port}\n\n# 2. 单次批量控窗执行（加 --draft-only 物理拦截发布/提交/支付）\n"${exePath}" --cli run <windowId> --draft-only <<'EOF'\n[\n  {"type": "open_or_reuse", "url": "https://example.com"},\n  {"type": "snapshot"}\n]\nEOF`,
              };
              const copyText = (text: string, label: string) => {
                navigator.clipboard?.writeText(text);
                onNotify(`已复制 ${label}`, 'success');
              };
              const installTargets = async (clients?: string[]) => {
                if (!desktopHost?.mcpInstallClients) {
                  onNotify('请在桌面客户端中使用一键装配功能', 'error');
                  return;
                }
                setMcpInstalling(true);
                try {
                  const res = await desktopHost.mcpInstallClients({
                    clients,
                    toolset: mcpToolset,
                    installSkill: true,
                  });
                  setMcpClients(res.clients || []);
                  const okCount = (res.installed || []).filter((r) => r.ok).length;
                  onNotify(
                    okCount > 0
                      ? `已成功为 ${okCount} 个 AI 客户端写入 FingerBox MCP 与 SKILL.md（档位：${mcpToolset}）`
                      : '未检测到可写入的目标客户端目录',
                    okCount > 0 ? 'success' : 'info',
                  );
                } catch (err) {
                  onNotify(`一键装配失败: ${String((err as Error).message || err)}`, 'error');
                } finally {
                  setMcpInstalling(false);
                }
              };
              const uninstallTarget = async (clientId: string) => {
                if (!desktopHost?.mcpUninstallClient) return;
                setMcpInstalling(true);
                try {
                  const res = await desktopHost.mcpUninstallClient(clientId);
                  setMcpClients(res.clients || []);
                  onNotify(`已移除 ${clientId} 的 FingerBox MCP 配置`, 'info');
                } catch (err) {
                  onNotify(`移除失败: ${String((err as Error).message || err)}`, 'error');
                } finally {
                  setMcpInstalling(false);
                }
              };
              return (
                <Card
                  title="AI Agent 与 MCP 服务接入"
                  description="原生内置 Rust MCP Server（39 个隔离控窗与页面工具），复用团队 RBAC 权限，支持内置 Side Agent 与外部 Coding Agent 双轨协同。"
                  action={
                    <div className="flex items-center gap-2">
                      {desktopHost?.mcpInstallClients && (
                        <button
                          type="button"
                          disabled={mcpInstalling}
                          onClick={() => void installTargets(undefined)}
                          className="btn btn-pearl"
                        >
                          {mcpInstalling ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Download className="w-3.5 h-3.5" />}
                          一键装配本机 Agent
                        </button>
                      )}
                      {onOpenAiAgent && (
                        <button type="button" onClick={onOpenAiAgent} className="btn btn-primary">
                          <Sparkles className="w-3.5 h-3.5" /> 打开内置 AI 助手
                        </button>
                      )}
                    </div>
                  }
                >
                  <SettingRow
                    label="Streamable HTTP MCP 端点"
                    desc="与 Local API 共享本机回环监听端口，支持 ?toolset=safe|core|full&draftOnly=1。"
                  >
                    <div className="flex items-center gap-2">
                      <span className="tag font-mono">{httpUrl}</span>
                      <button
                        type="button"
                        onClick={() => copyText(httpUrl, 'MCP HTTP 地址')}
                        className="btn btn-pearl !h-7 !px-2.5 !text-micro"
                      >
                        <Copy className="w-3 h-3" /> 复制
                      </button>
                    </div>
                  </SettingRow>
                  <SettingRow
                    label="外部 Agent 默认权限档位（Toolset）"
                    desc="safe 最小权限（隐藏 JS 注入/Cookie/清缓存）；core 含抓包与 JS；full 开放全部 39 个工具。"
                  >
                    <div className="flex items-center gap-2">
                      <select
                        value={mcpToolset}
                        onChange={(e) => setMcpToolset(e.target.value as 'safe' | 'core' | 'full')}
                        className="field !h-8 !text-fine"
                      >
                        <option value="safe">safe（最小权限 · {mcpInfo?.safeToolCount || 35} 工具）</option>
                        <option value="core">core（开发调试 · {mcpInfo?.coreToolCount || 38} 工具）</option>
                        <option value="full">full（完整权限 · {mcpInfo?.toolCount || 39} 工具）</option>
                      </select>
                    </div>
                  </SettingRow>

                  {/* Auto-Detected External AI Clients One-Click Grid */}
                  {mcpClients.length > 0 && (
                    <div className="pt-2 space-y-2 border-t border-divider">
                      <div className="text-micro text-ink-60 font-medium">
                        本机外部 Coding Agent 检测与一键装配（同时写入 MCP 配置与 SKILL.md）
                      </div>
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                        {mcpClients.map((c) => (
                          <div
                            key={c.id}
                            className="px-3 py-2 rounded-sm bg-parchment/70 border border-black/[0.06] flex items-center justify-between gap-2"
                          >
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5 text-fine font-medium text-ink">
                                <span className="truncate">{c.name}</span>
                                {c.installed ? (
                                  <span className="px-1.5 py-0.5 rounded-xs bg-success-soft text-success-dark text-[10px]">
                                    已装配 ({c.toolset || 'full'})
                                  </span>
                                ) : c.detected ? (
                                  <span className="px-1.5 py-0.5 rounded-xs bg-primary-soft text-primary text-[10px]">
                                    已检测到
                                  </span>
                                ) : (
                                  <span className="text-[10px] text-ink-40">未安装</span>
                                )}
                              </div>
                              <div className="text-[11px] font-mono text-ink-50 truncate" title={c.configPath}>
                                {c.configPath}
                              </div>
                            </div>
                            <div className="flex items-center gap-1 shrink-0">
                              <button
                                type="button"
                                disabled={mcpInstalling}
                                onClick={() => void installTargets([c.id])}
                                className="btn btn-pearl !h-7 !px-2 !text-micro"
                              >
                                {c.installed ? '更新' : '装配'}
                              </button>
                              {c.installed && (
                                <button
                                  type="button"
                                  disabled={mcpInstalling}
                                  onClick={() => void uninstallTarget(c.id)}
                                  className="btn btn-pearl !h-7 !px-2 !text-micro text-danger"
                                >
                                  移除
                                </button>
                              )}
                            </div>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  <div className="pt-2 space-y-2 border-t border-divider">
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-1.5">
                        {(
                          [
                            ['claude', 'Claude Code'],
                            ['codex', 'OpenAI Codex'],
                            ['cursor', 'Cursor / Antigravity'],
                            ['cli', 'CLI 批量执行'],
                          ] as const
                        ).map(([k, label]) => (
                          <button
                            key={k}
                            type="button"
                            onClick={() => setMcpClientTab(k)}
                            className={`px-2.5 py-1 rounded-xs text-micro ${
                              mcpClientTab === k
                                ? 'bg-primary text-white font-medium'
                                : 'bg-parchment text-ink-80 hover:bg-black/[0.06]'
                            }`}
                          >
                            {label}
                          </button>
                        ))}
                      </div>
                      <button
                        type="button"
                        onClick={() => copyText(snippets[mcpClientTab], 'MCP / CLI 配置')}
                        className="btn btn-pearl !h-7 !px-2.5 !text-micro"
                      >
                        <Copy className="w-3 h-3" /> 复制
                      </button>
                    </div>
                    <pre className="p-3 rounded-sm bg-parchment border border-black/[0.06] font-mono text-micro text-ink-80 overflow-x-auto whitespace-pre">
                      {snippets[mcpClientTab]}
                    </pre>
                  </div>
                </Card>
              );
            })()}
            </div>
          </div>
        </div>
      )}

      {/* Tab 2: Default Window Creation Preferences */}
      {topTab === 'windowPref' && (
        <div className="flex-1 overflow-auto p-6 text-caption bg-parchment">
          <div className="max-w-[920px] mx-auto space-y-4">
          <div className="text-fine text-ink-60">
            新创建窗口将使用偏好设置中的配置作为初始参数；已创建窗口不会同步更新，仍保持原有配置不变。
          </div>

          <Card title="默认常用偏好">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
              {[
                { key: 'stopWhileNetError', label: '网络不通停止打开' },
                { key: 'stopWhileIpChange', label: 'IP 发生变化停止打开' },
                { key: 'stopWhileCountryChange', label: '国家/地区变化停止打开' },
                { key: 'clearCacheFilesBeforeLaunch', label: '启动前删除缓存文件' },
                { key: 'muteAudio', label: '禁止网站播放声音（静音）' },
                { key: 'disableNotifications', label: '禁止网页消息通知弹窗' },
                { key: 'disableGpu', label: '禁用 GPU 硬件加速' },
              ].map((item) => (
                <label
                  key={item.key}
                  className="flex items-center justify-between px-3.5 py-2.5 rounded-sm bg-parchment/70 border border-black/[0.04] cursor-pointer hover:bg-parchment"
                >
                  <span className="text-ink">{item.label}</span>
                  <input
                    type="checkbox"
                    checked={Boolean((cfg.defaultWindowPrefs as Record<string, unknown>)[item.key])}
                    onChange={(e) =>
                      setCfg({
                        ...cfg,
                        defaultWindowPrefs: {
                          ...cfg.defaultWindowPrefs,
                          [item.key]: e.target.checked,
                        },
                      })
                    }
                    className="switch"
                  />
                </label>
              ))}
            </div>
          </Card>

          <Card title="默认指纹偏好">
            <div className="grid grid-cols-3 gap-4">
              <Field label="默认操作系统">
                <select
                  value={cfg.defaultWindowPrefs.defaultOs}
                  onChange={(e) =>
                    setCfg({
                      ...cfg,
                      defaultWindowPrefs: { ...cfg.defaultWindowPrefs, defaultOs: e.target.value },
                    })
                  }
                  className="field w-full"
                >
                  <option value="Windows">Windows</option>
                  <option value="macOS">macOS</option>
                  <option value="Linux">Linux</option>
                </select>
              </Field>
              <Field label="默认分辨率">
                <select
                  value={cfg.defaultWindowPrefs.defaultResolution}
                  onChange={(e) =>
                    setCfg({
                      ...cfg,
                      defaultWindowPrefs: {
                        ...cfg.defaultWindowPrefs,
                        defaultResolution: e.target.value,
                      },
                    })
                  }
                  className="field w-full"
                >
                  {['1920x1080', '1600x900', '1536x864', '1440x900', '2560x1440', '1366x768'].map((r) => (
                    <option key={r} value={r}>
                      {r}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label="默认 WebRTC">
                <select
                  value={cfg.defaultWindowPrefs.defaultWebRTC}
                  onChange={(e) =>
                    setCfg({
                      ...cfg,
                      defaultWindowPrefs: { ...cfg.defaultWindowPrefs, defaultWebRTC: e.target.value },
                    })
                  }
                  className="field w-full"
                >
                  <option value="3">替换（推荐）</option>
                  <option value="0">允许（真实IP）</option>
                  <option value="2">禁用</option>
                </select>
              </Field>
            </div>
          </Card>
          </div>
        </div>
      )}

      {/* Tab 3: Bookmarks & Global AutoComplete */}
      {topTab === 'bookmarks' && (
        <div className="flex-1 overflow-auto p-6 text-caption bg-parchment">
          <div className="max-w-[920px] mx-auto space-y-4">
          <Card
            title="共享收藏夹与 Chrome 书签"
            description="该账户下所有窗口启动时会自动共享以下网站；默认不显示在浏览器书签栏，可按需逐条开启。"
            action={<>
              {onOpenFavorites && (
                <button type="button" onClick={onOpenFavorites} className="btn btn-primary">
                  管理收藏夹
                </button>
              )}
              <select
                value={cfg.bookmarksMode}
                onChange={(e) => setCfg({ ...cfg, bookmarksMode: e.target.value })}
                className="field"
              >
                <option value="merge">合并模式（保留原有书签）</option>
                <option value="replace">替换模式（仅保留共享收藏夹）</option>
              </select>
              <label className="btn btn-pearl cursor-pointer">
                <Upload className="w-3.5 h-3.5" />
                <span>导入 HTML 书签</span>
                <input type="file" accept=".html,.htm" className="hidden" onChange={handleBookmarkFileUpload} />
              </label>
              {(cfg.bookmarks?.length || 0) > 0 && (
                <button
                  onClick={() => setCfg({ ...cfg, bookmarks: [] })}
                  className="btn btn-danger"
                >
                  清空书签
                </button>
              )}
            </>}
          >
            <div className="max-h-56 overflow-auto rounded-sm border border-divider divide-y divide-divider">
              {(cfg.bookmarks?.length || 0) === 0 ? (
                <div className="py-8 text-center text-fine text-ink-60">暂无收藏网站，可点击「管理收藏夹」手动添加或导入 Chrome HTML 书签</div>
              ) : (
                cfg.bookmarks.map((bm, i) => (
                  <div key={bm.id || `${bm.url}-${i}`} className="px-3 py-2 flex items-center justify-between gap-3 text-fine">
                    <div className="min-w-0 flex-1 truncate">
                      <span className="font-semibold text-ink mr-2">{bm.title}</span>
                      {bm.folder && (
                        <span className="inline-block px-1.5 py-0.5 mr-2 rounded bg-black/[0.05] text-micro text-ink-60">
                          {bm.folder}
                        </span>
                      )}
                      <span className="text-ink-60">{bm.url}</span>
                    </div>
                    <div className="flex items-center gap-3 shrink-0">
                      <label className="inline-flex items-center gap-1.5 text-micro text-ink-60 cursor-pointer">
                        <Switch
                          checked={Boolean(bm.showOnBookmarkBar)}
                          onChange={(checked) =>
                            setCfg({
                              ...cfg,
                              bookmarks: cfg.bookmarks.map((item, idx) =>
                                idx === i ? { ...item, showOnBookmarkBar: checked } : item
                              ),
                            })
                          }
                          label="显示在书签栏"
                        />
                        <span>{bm.showOnBookmarkBar ? '书签栏显示' : '不在书签栏'}</span>
                      </label>
                      <button
                        onClick={() =>
                          setCfg({ ...cfg, bookmarks: cfg.bookmarks.filter((_, idx) => idx !== i) })
                        }
                        className="link-danger shrink-0"
                      >
                        删除
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </Card>

          <Card title="浏览器全局自动填充用户名密码" description="为所有浏览器窗口在指定网站自动填充用户名与密码。">
            <div className="grid grid-cols-12 gap-2">
              <input
                value={newCred.url}
                onChange={(e) => setNewCred({ ...newCred, url: e.target.value })}
                placeholder="网站 URL (https://...)"
                className="field col-span-5"
              />
              <input
                value={newCred.username}
                onChange={(e) => setNewCred({ ...newCred, username: e.target.value })}
                placeholder="用户名"
                className="field col-span-3"
              />
              <input
                type="password"
                value={newCred.password}
                onChange={(e) => setNewCred({ ...newCred, password: e.target.value })}
                placeholder="密码"
                className="field col-span-3"
              />
              <button
                onClick={handleAddCred}
                className="btn btn-primary col-span-1"
                title="添加"
              >
                <Plus className="w-4 h-4" />
              </button>
            </div>
            <div className="mt-3 rounded-md border border-black/[0.06] divide-y divide-divider overflow-hidden">
              {(cfg.autoFillCredentials?.length || 0) === 0 ? (
                <div className="py-6 text-center text-fine text-ink-60">暂无自动填充规则</div>
              ) : (
                cfg.autoFillCredentials.map((c) => (
                  <div key={c.id} className="px-3.5 py-2.5 flex items-center justify-between text-fine hover:bg-pearl">
                    <div className="flex items-center gap-4 truncate">
                      <span className="font-semibold text-ink">{c.url}</span>
                      <span className="text-ink-80">账号：{c.username}</span>
                      <span className="text-ink-60">密码：••••••</span>
                    </div>
                    <button
                      onClick={() =>
                        setCfg({
                          ...cfg,
                          autoFillCredentials: cfg.autoFillCredentials.filter((x) => x.id !== c.id),
                        })
                      }
                      className="link-danger shrink-0"
                    >
                      删除
                    </button>
                  </div>
                ))
              )}
            </div>
          </Card>
          </div>
        </div>
      )}
    </div>
  );
};
