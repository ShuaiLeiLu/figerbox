import React, { useEffect, useState } from 'react';
import { CheckCircle2, Copy, FolderOpen, Loader2, Plus, RefreshCw, Save, Trash2, Upload } from 'lucide-react';
import { Card, confirmDialog, Field, PageHeader, SearchBox, Segment, SettingRow, Switch } from '../components/ui';
import { api, getBackendUrl, isProductionBuild } from '../api';
import type { AutoFillCredential, ExtendedSettings, FeedbackConfig, UserAccount } from '../types';

interface SettingsPageProps {
  currentUser: UserAccount;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const CATEGORIES = [
  { id: 'all', label: '全部设置' },
  { id: 'startup', label: '启动与关闭' },
  { id: 'ui', label: '界面与交互' },
  { id: 'browser', label: '缓存与下载' },
  { id: 'windows', label: '多窗口与防护' },
  { id: 'network', label: isProductionBuild ? '网络与 API' : '网络与 Local API' },
  { id: 'feedback', label: '需求反馈与 GitHub' },
];

export const SettingsPage: React.FC<SettingsPageProps> = ({ currentUser, onNotify }) => {
  const [topTab, setTopTab] = useState<'global' | 'windowPref' | 'bookmarks'>('global');
  const [cat, setCat] = useState('all');
  const [search, setSearch] = useState('');
  const [cfg, setCfg] = useState<ExtendedSettings | null>(null);
  const [localApiStatus, setLocalApiStatus] = useState<{ port: number; listening: boolean; error: string } | null>(null);
  const [saving, setSaving] = useState(false);

  // Add autofill credential inline state
  const [newCred, setNewCred] = useState({ url: '', username: '', password: '' });

  // Feedback & GitHub Issue Sync settings (Phase 1 + Phase 2)
  const [fbCfg, setFbCfg] = useState<FeedbackConfig | null>(null);
  const [fbRepo, setFbRepo] = useState('ShuaiLeiLu/figerbox');
  const [fbApiBase, setFbApiBase] = useState('https://api.github.com');
  const [fbProxyUrl, setFbProxyUrl] = useState('');
  const [fbPublicBaseUrl, setFbPublicBaseUrl] = useState('');
  const [fbEnabled, setFbEnabled] = useState(true);
  const [fbExposeUrl, setFbExposeUrl] = useState(true);
  const [fbTokenInput, setFbTokenInput] = useState('');
  const [fbWebhookSecretInput, setFbWebhookSecretInput] = useState('');
  const [fbSaving, setFbSaving] = useState(false);
  const [fbTesting, setFbTesting] = useState(false);
  const [fbSyncing, setFbSyncing] = useState(false);

  const canManage =
    currentUser.userType <= 2 || currentUser.permissions.includes('setting:manage');

  const applyFbConfig = (d: FeedbackConfig) => {
    setFbCfg(d);
    setFbEnabled(d.enabled);
    setFbExposeUrl(d.exposeIssueUrl);
    if (d.repo !== undefined) setFbRepo(d.repo);
    if (d.apiBase !== undefined) setFbApiBase(d.apiBase);
    if (d.proxyUrl !== undefined) setFbProxyUrl(d.proxyUrl);
    if (d.publicBaseUrl !== undefined) setFbPublicBaseUrl(d.publicBaseUrl);
  };

  useEffect(() => {
    api
      .getExtendedSettings()
      .then((d) => setCfg(d))
      .catch((e) => onNotify(String(e.message || e), 'error'));
    window.bitElectron?.getLocalApiStatus?.().then((st) => setLocalApiStatus(st)).catch(() => {});
    api
      .getFeedbackConfig()
      .then((d) => applyFbConfig(d))
      .catch(() => {});
  }, [onNotify]);

  const handleSave = async () => {
    if (!cfg) return;
    setSaving(true);
    try {
      const saved = await api.saveExtendedSettings(cfg);
      setCfg(saved);
      if (window.bitElectron?.applyAppSettings) {
        await window.bitElectron.applyAppSettings({
          openAtLogin: saved.openAtLogin,
          closeAction: saved.closeAction,
        });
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
    if (!window.bitElectron?.selectDirectory) return onNotify('请在客户端中选择目录', 'info');
    const dir = await window.bitElectron.selectDirectory(cfg?.[field] || undefined);
    if (dir && cfg) {
      setCfg({ ...cfg, [field]: dir });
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
    if (!window.bitElectron?.clearAllLocalCache) return onNotify('请在客户端中操作', 'info');
    try {
      const res = await window.bitElectron.clearAllLocalCache();
      onNotify(`已清空 ${res.cleared} 个窗口本地缓存`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleAutoCleanNow = async () => {
    if (!cfg || !cfg.autoDeleteCacheDays || cfg.autoDeleteCacheDays < 1) {
      return onNotify('请输入大于 1 的整数天数', 'error');
    }
    if (!window.bitElectron?.autoCleanOldCache) return onNotify('请在客户端中操作', 'info');
    const res = await window.bitElectron.autoCleanOldCache(cfg.autoDeleteCacheDays);
    onNotify(`检测完成，已清理 ${res.cleared} 个过期缓存目录`, 'success');
  };

  const handleBookmarkFileUpload = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    if (!file || !cfg) return;
    const html = await file.text();
    try {
      const res = await api.importBookmarksHtml(
        html,
        cfg.bookmarksMode === 'replace' ? 'replace' : 'merge'
      );
      setCfg({ ...cfg, bookmarks: res.bookmarks });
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

  const handleSaveFeedbackConfig = async () => {
    setFbSaving(true);
    try {
      const saved = await api.saveFeedbackConfig({
        enabled: fbEnabled,
        repo: fbRepo.trim(),
        apiBase: fbApiBase.trim(),
        proxyUrl: fbProxyUrl.trim(),
        publicBaseUrl: fbPublicBaseUrl.trim(),
        exposeIssueUrl: fbExposeUrl,
        githubToken: fbTokenInput.trim() || undefined,
        webhookSecret: fbWebhookSecretInput.trim() || undefined,
      });
      applyFbConfig(saved);
      setFbTokenInput('');
      setFbWebhookSecretInput('');
      onNotify('反馈同步配置已保存', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setFbSaving(false);
    }
  };

  const handleClearFeedbackSecret = async (target: 'token' | 'webhook') => {
    const label = target === 'token' ? 'GitHub Token' : 'Webhook Secret';
    const ok = await confirmDialog({
      title: `清除后台保存的 ${label}`,
      message: `清除后，如果服务端未配置对应的环境变量或 Docker Secret，${label}将失效。`,
      confirmText: '清除',
      danger: true,
    });
    if (!ok) return;
    try {
      const saved = await api.saveFeedbackConfig(
        target === 'token' ? { clearGithubToken: true } : { clearWebhookSecret: true }
      );
      applyFbConfig(saved);
      onNotify(`已清除后台保存的 ${label}`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleTestFeedbackConnection = async () => {
    setFbTesting(true);
    try {
      const info = await api.testFeedbackConfig({
        repo: fbRepo.trim() || undefined,
        apiBase: fbApiBase.trim() || undefined,
        proxyUrl: fbProxyUrl.trim(),
        githubToken: fbTokenInput.trim() || undefined,
      });
      if (!info.hasIssues) {
        onNotify(`已连接 ${info.fullName}，但该仓库未开启 Issues 功能`, 'info');
      } else {
        onNotify(
          `连接成功：${info.fullName}（${info.private ? '私有仓库' : '公开仓库'}，Issues 已启用）`,
          'success'
        );
      }
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setFbTesting(false);
    }
  };

  const handleSyncFeedbackStatesNow = async () => {
    setFbSyncing(true);
    try {
      const res = await api.syncFeedbackStates();
      onNotify(`已检查 ${res.checked} 条 Issue，更新 ${res.updated} 条状态`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setFbSyncing(false);
    }
  };

  if (!cfg) {
    return (
      <div className="h-full flex items-center justify-center gap-2 bg-parchment text-ink-60 text-caption">
        <Loader2 className="w-4 h-4 animate-spin text-primary" />
        <span>正在加载系统设置...</span>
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
            {matchSection('startup', '启动 关闭 开机 自启 托盘 窗口样式') && (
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
            {matchSection('network', '网络 代理 Local API Token X-API-KEY 鉴权 端口 提取IP') && (
              <Card title={isProductionBuild ? '网络代理与 API' : '网络代理与 Local API 鉴权'} description={isProductionBuild ? undefined : "供 Playwright / Puppeteer / Selenium 自动化脚本通过本地 API 端口调用。"}>
                <SettingRow
                  label="本机 Local API 地址"
                  desc="与比特浏览器端口保持 1:1 一致（固定 54345，登录桌面端后免填 Token 直接调用）"
                >
                  <div className="flex items-center gap-2">
                    <span className="tag font-mono">
                      http://127.0.0.1:{localApiStatus?.port || 54345}
                    </span>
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
                          : localApiStatus.error === 'EADDRINUSE'
                            ? '54345 已被占用（请关闭其他占用程序）'
                            : '未启动'}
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

            {/* User Feedback & GitHub Issue Sync (Phase 1 + Phase 2) */}
            {matchSection('feedback', '反馈 需求 bug github issue webhook token 代理 同步') && (
              <Card
                title="用户需求反馈与 GitHub Issue 同步"
                description="用户提交需求或 Bug 后自动落库并同步到 GitHub Issues，支持截图附件与 Issue 处理状态双向同步。"
                action={
                  <span className={`tag ${fbCfg?.configured ? 'tag-success' : ''}`}>
                    {fbCfg?.configured ? (
                      <>
                        <CheckCircle2 className="w-3 h-3" />
                        <span>已就绪</span>
                      </>
                    ) : (
                      <span>未配置 Token</span>
                    )}
                  </span>
                }
              >
                {!canManage ? (
                  <div className="py-3 text-fine text-ink-60">
                    仅主账号与管理员可配置 GitHub Issue 同步参数。普通成员可通过顶部导航栏的反馈图标随时提交需求与 Bug。
                  </div>
                ) : (
                  <div className="space-y-3">
                    <SettingRow
                      label="自动同步到 GitHub Issues"
                      desc="开启后，用户提交的每条需求/Bug 会自动在下方目标仓库创建带标签的 Issue"
                    >
                      <Switch
                        checked={fbEnabled}
                        onChange={setFbEnabled}
                        label="自动同步到 GitHub Issues"
                      />
                    </SettingRow>
                    <SettingRow
                      label="向普通成员展示 GitHub Issue 链接"
                      desc="关闭后，普通成员仅能在客户端内查看处理进度，不暴露仓库 Issue 链接（适合私有或内部仓库）"
                    >
                      <Switch
                        checked={fbExposeUrl}
                        onChange={setFbExposeUrl}
                        label="向普通成员展示 GitHub Issue 链接"
                      />
                    </SettingRow>

                    <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2 border-t border-divider">
                      <Field
                        label="目标 GitHub 仓库 (owner/repo)"
                        hint={
                          fbCfg?.repoLockedByEnv
                            ? '当前由环境变量 BIT_GITHUB_REPO 锁定'
                            : '可填当前项目仓库，或专用的私有反馈仓库'
                        }
                      >
                        <input
                          value={fbRepo}
                          disabled={Boolean(fbCfg?.repoLockedByEnv)}
                          onChange={(e) => setFbRepo(e.target.value)}
                          placeholder="ShuaiLeiLu/figerbox"
                          className="field w-full font-mono"
                        />
                      </Field>

                      <Field
                        label="GitHub Fine-grained PAT (Token)"
                        hint={
                          fbCfg?.tokenSource === 'env'
                            ? `已由服务端环境变量/Secret 注入（${fbCfg.tokenHint || '已配置'}），优先于后台配置`
                            : fbCfg?.hasToken
                              ? `已配置后台 Token：${fbCfg.tokenHint}（留空则保持不变）`
                              : '最小权限仅需目标仓库的 Issues: Read and write'
                        }
                      >
                        <div className="flex gap-2">
                          <input
                            type="password"
                            value={fbTokenInput}
                            onChange={(e) => setFbTokenInput(e.target.value)}
                            placeholder={
                              fbCfg?.hasToken ? '输入新 Token 以替换，留空保持不变' : 'github_pat_... 或 ghp_...'
                            }
                            className="field flex-1 font-mono"
                          />
                          {fbCfg?.tokenSource === 'db' && (
                            <button
                              type="button"
                              onClick={() => handleClearFeedbackSecret('token')}
                              className="btn btn-pearl btn-sm"
                              title="清除后台保存的 Token"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          )}
                        </div>
                      </Field>

                      <Field
                        label="GitHub API 地址（可选反代）"
                        hint="默认 https://api.github.com，国内服务器可填镜像/反代地址"
                      >
                        <input
                          value={fbApiBase}
                          onChange={(e) => setFbApiBase(e.target.value)}
                          placeholder="https://api.github.com"
                          className="field w-full font-mono"
                        />
                      </Field>

                      <Field
                        label="GitHub 出站代理（选填）"
                        hint="如服务器直连 GitHub 不稳定，可填 http:// 或 socks5h:// 代理"
                      >
                        <input
                          value={fbProxyUrl}
                          onChange={(e) => setFbProxyUrl(e.target.value)}
                          placeholder="例如：http://127.0.0.1:7890"
                          className="field w-full font-mono"
                        />
                      </Field>

                      <Field
                        label="公网访问基址（用于 Issue 内嵌截图）"
                        hint="填写外部可访问的后端基址（如 https://47.102.96.126/fingerbox），创建 Issue 时将自动内嵌截图链接"
                        className="md:col-span-2"
                      >
                        <input
                          value={fbPublicBaseUrl}
                          onChange={(e) => setFbPublicBaseUrl(e.target.value)}
                          placeholder={getBackendUrl()}
                          className="field w-full font-mono"
                        />
                      </Field>
                    </div>

                    {/* Phase 2 Webhook Sync Configuration */}
                    <div className="panel space-y-2.5">
                      <div className="text-caption font-semibold text-ink">
                        GitHub Webhook 状态反向同步（实时同步 Issue 关闭/重开）
                      </div>
                      <div className="text-fine text-ink-60">
                        在 GitHub 仓库 Settings → Webhooks 中添加下方 Payload URL，Content type 选{' '}
                        <code>application/json</code>，仅勾选 <code>Issues</code> 事件即可。未配 Webhook 时后台也会每 5 分钟自动轮询同步。
                      </div>
                      <div className="flex gap-2">
                        <input
                          readOnly
                          value={`${(fbPublicBaseUrl || getBackendUrl()).replace(/\/+$/, '')}${fbCfg?.webhookPath || '/webhook/github'}`}
                          className="field flex-1 font-mono"
                        />
                        <button
                          type="button"
                          onClick={() => {
                            const url = `${(fbPublicBaseUrl || getBackendUrl()).replace(/\/+$/, '')}${fbCfg?.webhookPath || '/webhook/github'}`;
                            navigator.clipboard?.writeText(url);
                            onNotify('已复制 Webhook URL', 'success');
                          }}
                          className="btn btn-pearl"
                        >
                          <Copy className="w-3.5 h-3.5" /> 复制 URL
                        </button>
                      </div>
                      <Field
                        label="Webhook Secret（HMAC-SHA256 验签密钥）"
                        hint={
                          fbCfg?.webhookSecretSource === 'env'
                            ? `已由服务端环境变量/Secret 注入（${fbCfg.webhookSecretHint || '已配置'}）`
                            : fbCfg?.hasWebhookSecret
                              ? `已配置后台 Secret：${fbCfg.webhookSecretHint}（留空保持不变）`
                              : '必须配置 Secret 后 Webhook 才会接收事件（防止伪造回调）'
                        }
                      >
                        <div className="flex gap-2">
                          <input
                            type="password"
                            value={fbWebhookSecretInput}
                            onChange={(e) => setFbWebhookSecretInput(e.target.value)}
                            placeholder={
                              fbCfg?.hasWebhookSecret
                                ? '输入新 Secret 以替换，留空保持不变'
                                : '粘贴 GitHub Webhook 中设置的 Secret'
                            }
                            className="field flex-1 font-mono"
                          />
                          {fbCfg?.webhookSecretSource === 'db' && (
                            <button
                              type="button"
                              onClick={() => handleClearFeedbackSecret('webhook')}
                              className="btn btn-pearl btn-sm"
                              title="清除后台保存的 Webhook Secret"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          )}
                        </div>
                      </Field>
                    </div>

                    <div className="pt-1 flex flex-wrap items-center justify-end gap-2">
                      <button
                        type="button"
                        disabled={fbTesting}
                        onClick={handleTestFeedbackConnection}
                        className="btn btn-pearl"
                      >
                        {fbTesting ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <CheckCircle2 className="w-3.5 h-3.5" />
                        )}
                        <span>{fbTesting ? '测试中...' : '测试连接'}</span>
                      </button>
                      <button
                        type="button"
                        disabled={fbSyncing || !fbCfg?.configured}
                        onClick={handleSyncFeedbackStatesNow}
                        className="btn btn-pearl"
                      >
                        <RefreshCw className={`w-3.5 h-3.5 ${fbSyncing ? 'animate-spin' : ''}`} />
                        <span>立即同步 Issue 状态</span>
                      </button>
                      <button
                        type="button"
                        disabled={fbSaving}
                        onClick={handleSaveFeedbackConfig}
                        className="btn btn-primary"
                      >
                        <Save className="w-3.5 h-3.5" />
                        <span>{fbSaving ? '保存中...' : '保存反馈配置'}</span>
                      </button>
                    </div>
                  </div>
                )}
              </Card>
            )}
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
          <Card title="导入 Chrome 书签" action={<>
            <select
              value={cfg.bookmarksMode}
              onChange={(e) => setCfg({ ...cfg, bookmarksMode: e.target.value })}
              className="field"
            >
              <option value="merge">合并模式（保留原有书签）</option>
              <option value="replace">替换模式（仅显示全局书签）</option>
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
          </>}>
            <div className="max-h-44 overflow-auto rounded-sm border border-divider divide-y divide-divider">
              {(cfg.bookmarks?.length || 0) === 0 ? (
                <div className="py-8 text-center text-fine text-ink-60">暂无书签，请选择通过 Chrome 导出的 HTML 书签文件</div>
              ) : (
                cfg.bookmarks.map((bm, i) => (
                  <div key={`${bm.url}-${i}`} className="px-3 py-2 flex items-center justify-between text-fine">
                    <div className="truncate">
                      <span className="font-semibold text-ink mr-2">{bm.title}</span>
                      <span className="text-ink-60">{bm.url}</span>
                    </div>
                    <button
                      onClick={() =>
                        setCfg({ ...cfg, bookmarks: cfg.bookmarks.filter((_, idx) => idx !== i) })
                      }
                      className="link-danger shrink-0 ml-2"
                    >
                      删除
                    </button>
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
