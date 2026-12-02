import React, { useEffect, useState } from 'react';
import {
  Save,
  Search,
  KeyRound,
  Copy,
  RefreshCw,
  Trash2,
  FolderOpen,
  Upload,
  Plus,
  Bookmark,
  ShieldCheck,
} from 'lucide-react';
import { api, getBackendUrl, isProductionBuild } from '../api';
import type { AutoFillCredential, ExtendedSettings, UserAccount } from '../types';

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
];

export const SettingsPage: React.FC<SettingsPageProps> = ({ currentUser, onNotify }) => {
  const [topTab, setTopTab] = useState<'global' | 'windowPref' | 'bookmarks'>('global');
  const [cat, setCat] = useState('all');
  const [search, setSearch] = useState('');
  const [cfg, setCfg] = useState<ExtendedSettings | null>(null);
  const [saving, setSaving] = useState(false);

  // Add autofill credential inline state
  const [newCred, setNewCred] = useState({ url: '', username: '', password: '' });

  const canManage =
    currentUser.userType <= 2 || currentUser.permissions.includes('setting:manage');

  useEffect(() => {
    api
      .getExtendedSettings()
      .then((d) => setCfg(d))
      .catch((e) => onNotify(String(e.message || e), 'error'));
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
    if (!window.confirm('确定重置 Token 吗？重置后旧 Token 将失效，无法使用。')) return;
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
    if (!window.confirm('该功能会清除全部未运行窗口的本地缓存信息，确定清空吗？')) return;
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

  if (!cfg) {
    return (
      <div className="h-full flex items-center justify-center bg-white rounded-[14px] text-[#94a3b8] text-[13px]">
        正在加载系统设置...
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
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header Tabs */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex rounded-[9px] bg-[#f1f5fb] p-1 text-[13px]">
          {[
            { id: 'global', label: '全局设置' },
            { id: 'windowPref', label: '创建窗口偏好' },
            { id: 'bookmarks', label: '书签与自动填充' },
          ].map((t) => (
            <button
              key={t.id}
              onClick={() => setTopTab(t.id as 'global' | 'windowPref' | 'bookmarks')}
              className={`px-3.5 py-1.5 rounded-[7px] transition ${
                topTab === t.id
                  ? 'bg-white text-[#2563eb] font-semibold shadow-xs'
                  : 'text-[#64748b] hover:text-[#334155]'
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2.5">
          {topTab === 'global' && (
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-[#94a3b8] absolute left-2.5 top-1/2 -translate-y-1/2" />
              <input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="关键词搜索设置项"
                className="h-[32px] w-48 pl-8 pr-3 rounded-[8px] border border-[#dce4f2] text-[12px] outline-none focus:border-[#2563eb]"
              />
            </div>
          )}
          {canManage && (
            <button
              disabled={saving}
              onClick={handleSave}
              className="inline-flex items-center gap-1.5 h-[34px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_2px_8px_rgba(37,99,235,0.22)] disabled:opacity-50 transition"
            >
              <Save className="w-3.5 h-3.5" />
              <span>{saving ? '保存中...' : '保存设置'}</span>
            </button>
          )}
        </div>
      </div>

      {/* Tab 1: Global Settings */}
      {topTab === 'global' && (
        <div className="flex-1 flex min-h-0 overflow-hidden">
          <div className="w-44 shrink-0 border-r border-[#f0f4fa] bg-[#fafcff] p-3 space-y-1">
            {CATEGORIES.map((c) => (
              <button
                key={c.id}
                onClick={() => setCat(c.id)}
                className={`w-full text-left px-3 py-2 rounded-[8px] text-[12.5px] transition ${
                  cat === c.id
                    ? 'bg-[#e8f0ff] text-[#2563eb] font-semibold'
                    : 'text-[#475569] hover:bg-white'
                }`}
              >
                {c.label}
              </button>
            ))}
          </div>

          <div className="flex-1 overflow-auto p-5 space-y-5 text-[13px]">
            {/* Startup & Close */}
            {matchSection('startup', '启动 关闭 开机 自启 托盘 窗口样式') && (
              <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3.5">
                <div>
                  <h3 className="font-semibold text-[#1e293b]">启动与关闭行为</h3>
                  <p className="text-[12px] text-[#94a3b8]">管理软件开机启动、窗口显示与关闭最小化托盘。</p>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div>
                    <div className="font-medium text-[#334155]">加入开机启动</div>
                    <div className="text-[12px] text-[#94a3b8]">系统启动时自动运行智纹浏览器</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={cfg.openAtLogin}
                    onChange={(e) => setCfg({ ...cfg, openAtLogin: e.target.checked })}
                    className="w-4 h-4 accent-[#2563eb]"
                  />
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">软件启动后样式</div>
                  <select
                    value={cfg.softwareLaunch}
                    onChange={(e) => setCfg({ ...cfg, softwareLaunch: e.target.value })}
                    className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                  >
                    <option value="normal">默认</option>
                    <option value="maximized">最大化全屏</option>
                    <option value="tray">最小化至托盘</option>
                  </select>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">关闭软件时</div>
                  <select
                    value={cfg.closeAction}
                    onChange={(e) => setCfg({ ...cfg, closeAction: e.target.value })}
                    className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                  >
                    <option value="exit">直接退出软件</option>
                    <option value="tray">最小化至系统托盘</option>
                  </select>
                </div>
              </section>
            )}

            {/* UI & Interaction */}
            {matchSection('ui', '界面 角标 标题 缩放 窗口打开形式') && (
              <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3.5">
                <div>
                  <h3 className="font-semibold text-[#1e293b]">界面与交互体验</h3>
                  <p className="text-[12px] text-[#94a3b8]">管理浏览器角标、默认打开形式与网页缩放。</p>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">自定义浏览器角标</div>
                  <select
                    value={cfg.badgeMode}
                    onChange={(e) => setCfg({ ...cfg, badgeMode: e.target.value })}
                    className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                  >
                    <option value="none">不展示角标</option>
                    <option value="seq">展示窗口序号</option>
                    <option value="name">展示窗口名称（前3位）</option>
                    <option value="remark">展示窗口备注</option>
                    <option value="id">展示窗口 ID（后5位）</option>
                  </select>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">浏览器窗口打开形式</div>
                  <select
                    value={cfg.browserOpenForm}
                    onChange={(e) => setCfg({ ...cfg, browserOpenForm: e.target.value })}
                    className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12.5px]"
                  >
                    <option value="remember">记住上次打开位置和大小</option>
                    <option value="position">指定位置正常打开</option>
                    <option value="maximize">屏幕最大化</option>
                    <option value="minimize">任务栏最小化</option>
                  </select>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">全局网页缩放比例 (%)</div>
                  <input
                    type="number"
                    min={50}
                    max={200}
                    value={cfg.pageZoom}
                    onChange={(e) => setCfg({ ...cfg, pageZoom: Number(e.target.value) || 100 })}
                    className="h-[32px] w-24 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                  />
                </div>
              </section>
            )}

            {/* Cache & Download */}
            {matchSection('browser', '缓存 目录 下载 清理 天数') && (
              <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3.5">
                <div>
                  <h3 className="font-semibold text-[#1e293b]">浏览器缓存与文件下载</h3>
                  <p className="text-[12px] text-[#94a3b8]">管理本地浏览器缓存目录、自动清理策略与下载路径。</p>
                </div>
                <div className="space-y-1.5">
                  <div className="font-medium text-[#334155]">浏览器缓存目录</div>
                  <div className="flex gap-2">
                    <input
                      value={cfg.cacheDir}
                      onChange={(e) => setCfg({ ...cfg, cacheDir: e.target.value })}
                      className="flex-1 h-[32px] px-3 rounded-[7px] border border-[#dce4f2] text-[12px]"
                    />
                    <button
                      onClick={() => handlePickDir('cacheDir')}
                      className="h-[32px] px-3 rounded-[7px] border border-[#dce4f2] text-[12px] text-[#334155] hover:border-[#2563eb] inline-flex items-center gap-1"
                    >
                      <FolderOpen className="w-3.5 h-3.5" /> 变更目录
                    </button>
                    <button
                      onClick={handleClearAllCache}
                      className="h-[32px] px-3 rounded-[7px] border border-red-200 bg-red-50 text-red-600 text-[12px] hover:bg-red-100 inline-flex items-center gap-1"
                    >
                      <Trash2 className="w-3.5 h-3.5" /> 清空全部缓存
                    </button>
                  </div>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div>
                    <div className="font-medium text-[#334155]">自动删除缓存（天数）</div>
                    <div className="text-[12px] text-[#94a3b8]">填写大于 0 的天数后自动清理超期缓存，0 为不自动清理</div>
                  </div>
                  <div className="flex items-center gap-2">
                    <input
                      type="number"
                      min={0}
                      value={cfg.autoDeleteCacheDays}
                      onChange={(e) => setCfg({ ...cfg, autoDeleteCacheDays: Number(e.target.value) || 0 })}
                      className="h-[32px] w-20 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                    />
                    <span className="text-[#64748b] text-[12px]">天</span>
                    <button
                      onClick={handleAutoCleanNow}
                      className="h-[32px] px-2.5 rounded-[7px] bg-[#eff5ff] text-[#2563eb] text-[12px] hover:bg-[#e0ecff]"
                    >
                      立即检测并删除
                    </button>
                  </div>
                </div>
                <div className="space-y-1.5">
                  <div className="font-medium text-[#334155]">文件保存及下载目录</div>
                  <div className="flex gap-2">
                    <input
                      value={cfg.downloadDir}
                      onChange={(e) => setCfg({ ...cfg, downloadDir: e.target.value })}
                      placeholder="留空则使用系统默认下载目录"
                      className="flex-1 h-[32px] px-3 rounded-[7px] border border-[#dce4f2] text-[12px]"
                    />
                    <button
                      onClick={() => handlePickDir('downloadDir')}
                      className="h-[32px] px-3 rounded-[7px] border border-[#dce4f2] text-[12px] text-[#334155] hover:border-[#2563eb]"
                    >
                      选择目录
                    </button>
                    <select
                      value={cfg.downloadMode}
                      onChange={(e) => setCfg({ ...cfg, downloadMode: e.target.value })}
                      className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[12px]"
                    >
                      <option value="per_window">按窗口序号分文件夹</option>
                      <option value="same_dir">保存至同一文件夹</option>
                    </select>
                  </div>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">下载前询问每个文件的保存位置</div>
                  <input
                    type="checkbox"
                    checked={cfg.promptForDownload}
                    onChange={(e) => setCfg({ ...cfg, promptForDownload: e.target.checked })}
                    className="w-4 h-4 accent-[#2563eb]"
                  />
                </div>
              </section>
            )}

            {/* Multi-window & Performance */}
            {matchSection('windows', '批量 打开间隔 性能 内存 磁盘 进程守护 仿真输入') && (
              <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3.5">
                <div>
                  <h3 className="font-semibold text-[#1e293b]">多窗口管理与性能防护</h3>
                  <p className="text-[12px] text-[#94a3b8]">管理批量启动间隔、内存/磁盘极限保护及进程守护。</p>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">批量打开窗口时间间隔 (ms)</div>
                  <input
                    type="number"
                    min={100}
                    value={cfg.batchOpenIntervalMs}
                    onChange={(e) => setCfg({ ...cfg, batchOpenIntervalMs: Number(e.target.value) || 1500 })}
                    className="h-[32px] w-28 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                  />
                </div>
                <div className="flex items-center justify-between py-1">
                  <div>
                    <div className="font-medium text-[#334155]">开启性能监控</div>
                    <div className="text-[12px] text-[#94a3b8]">内存或磁盘达到极限值时自动停止继续打开新窗口</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={cfg.perfGuardEnabled}
                    onChange={(e) => setCfg({ ...cfg, perfGuardEnabled: e.target.checked })}
                    className="w-4 h-4 accent-[#2563eb]"
                  />
                </div>
                {cfg.perfGuardEnabled && (
                  <div className="grid grid-cols-2 gap-3 pl-3 border-l-2 border-[#dce7fb]">
                    <div className="flex items-center justify-between">
                      <span className="text-[12.5px] text-[#475569]">最大内存使用率 (%)</span>
                      <input
                        type="number"
                        min={50}
                        max={99}
                        value={cfg.maxMemPercent}
                        onChange={(e) => setCfg({ ...cfg, maxMemPercent: Number(e.target.value) || 90 })}
                        className="h-[30px] w-20 px-2 rounded border border-[#dce4f2] text-right"
                      />
                    </div>
                    <div className="flex items-center justify-between">
                      <span className="text-[12.5px] text-[#475569]">最低磁盘剩余 (GB)</span>
                      <input
                        type="number"
                        min={1}
                        step={0.5}
                        value={cfg.minFreeDiskGb}
                        onChange={(e) => setCfg({ ...cfg, minFreeDiskGb: Number(e.target.value) || 2 })}
                        className="h-[30px] w-20 px-2 rounded border border-[#dce4f2] text-right"
                      />
                    </div>
                  </div>
                )}
                <div className="flex items-center justify-between py-1">
                  <div>
                    <div className="font-medium text-[#334155]">进程守护定时清理间隔（分钟）</div>
                    <div className="text-[12px] text-[#94a3b8]">定时清理异常残留浏览器进程，0 为关闭</div>
                  </div>
                  <input
                    type="number"
                    min={0}
                    value={cfg.processProtectMinutes}
                    onChange={(e) => setCfg({ ...cfg, processProtectMinutes: Number(e.target.value) || 0 })}
                    className="h-[32px] w-24 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                  />
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">仿真输入延迟 (ms)</div>
                  <input
                    type="number"
                    min={10}
                    max={2000}
                    value={cfg.autoPasteDelayMs}
                    onChange={(e) => setCfg({ ...cfg, autoPasteDelayMs: Number(e.target.value) || 80 })}
                    className="h-[32px] w-24 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                  />
                </div>
              </section>
            )}

            {/* Network & Local API Auth */}
            {matchSection('network', '网络 代理 Local API Token X-API-KEY 鉴权 端口 提取IP') && (
              <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3.5">
                <div className="flex items-center gap-2">
                  <ShieldCheck className="w-4 h-4 text-[#2563eb]" />
                  <div>
                    <h3 className="font-semibold text-[#1e293b]">
                      {isProductionBuild ? '网络代理与 API' : '网络代理与 Local API 鉴权'}
                    </h3>
                    {!isProductionBuild && (
                      <p className="text-[12px] text-[#94a3b8]">
                        供 Playwright / Puppeteer / Selenium 自动化脚本通过本地 API 端口调用。
                      </p>
                    )}
                  </div>
                </div>
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">{isProductionBuild ? '正式 API 地址' : 'Local API 地址'}</div>
                  <span className="px-2.5 py-1 rounded bg-[#f1f5f9] font-mono text-[12.5px] text-[#1e293b]">
                    {getBackendUrl()}
                  </span>
                </div>
                {!isProductionBuild && (
                  <>
                    <div className="flex items-center justify-between py-1">
                      <div>
                        <div className="font-medium text-[#334155]">允许使用 Local API Token</div>
                        <div className="text-[12px] text-[#94a3b8]">
                          开启后，外部脚本可通过 <code>X-API-KEY</code> 请求头调用。关闭后仅接受有效登录会话。
                        </div>
                      </div>
                      <input
                        type="checkbox"
                        disabled={!cfg.localApiToken}
                        checked={cfg.localApiAuthEnabled}
                        onChange={(e) => setCfg({ ...cfg, localApiAuthEnabled: e.target.checked })}
                        className="w-4 h-4 accent-[#2563eb]"
                      />
                    </div>
                    <div className="space-y-1.5">
                      <div className="text-[12.5px] font-medium text-[#334155] flex items-center gap-1.5">
                        <KeyRound className="w-3.5 h-3.5 text-[#2563eb]" /> Local API Token
                      </div>
                      <div className="flex gap-2">
                        <input
                          readOnly
                          value={cfg.localApiToken || ''}
                          className="flex-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] bg-[#f8fafc] font-mono text-[12px] text-[#334155]"
                        />
                        <button
                          onClick={handleCopyToken}
                          disabled={!cfg.localApiToken}
                          className="h-[34px] px-3 rounded-[8px] border border-[#dce4f2] text-[12px] text-[#334155] hover:border-[#2563eb] inline-flex items-center gap-1"
                        >
                          <Copy className="w-3.5 h-3.5" /> 复制
                        </button>
                        <button
                          onClick={handleResetToken}
                          disabled={!cfg.localApiToken}
                          className="h-[34px] px-3 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12px] hover:bg-[#e0ecff] inline-flex items-center gap-1"
                        >
                          <RefreshCw className="w-3.5 h-3.5" /> 重置 Token
                        </button>
                      </div>
                    </div>
                  </>
                )}
                <div className="flex items-center justify-between py-1">
                  <div className="font-medium text-[#334155]">动态代理提取 IP 成功后等待时间 (ms)</div>
                  <input
                    type="number"
                    min={0}
                    max={30000}
                    value={cfg.extractWaitingMs}
                    onChange={(e) => setCfg({ ...cfg, extractWaitingMs: Number(e.target.value) || 0 })}
                    className="h-[32px] w-28 px-2.5 rounded-[7px] border border-[#dce4f2] text-right"
                  />
                </div>
                <div className="space-y-1.5 pt-1">
                  <div className="font-medium text-[#334155]">代理 IP 黑名单（直连不走代理，节省代理流量）</div>
                  <div className="text-[11.5px] text-[#94a3b8]">
                    支持通配符，多个域名用逗号分隔，如 <code>*.fbcdn.net,*.googleapis.com</code>
                  </div>
                  <textarea
                    rows={2}
                    value={cfg.proxyBlacklist || ''}
                    onChange={(e) => setCfg({ ...cfg, proxyBlacklist: e.target.value })}
                    placeholder="例如：*.fbcdn.net,*.googleapis.com"
                    className="w-full p-2.5 rounded-[8px] border border-[#dce4f2] text-[12px] font-mono outline-none focus:border-[#2563eb]"
                  />
                </div>
              </section>
            )}
          </div>
        </div>
      )}

      {/* Tab 2: Default Window Creation Preferences */}
      {topTab === 'windowPref' && (
        <div className="flex-1 overflow-auto p-5 space-y-5 text-[13px]">
          <div className="rounded-lg bg-[#f8faff] border border-[#dce7fb] px-4 py-2.5 text-[12px] text-[#475569]">
            提示：新创建窗口将使用偏好设置中的配置作为初始参数；已创建窗口不会同步更新，仍保持原有配置不变。
          </div>

          <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3">
            <h3 className="font-semibold text-[#1e293b]">默认常用偏好</h3>
            <div className="grid grid-cols-2 gap-3">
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
                  className="flex items-center justify-between p-2.5 rounded-[8px] border border-[#edf2fa] cursor-pointer hover:bg-[#fafcff]"
                >
                  <span className="text-[#334155]">{item.label}</span>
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
                    className="w-4 h-4 accent-[#2563eb]"
                  />
                </label>
              ))}
            </div>
          </section>

          <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3">
            <h3 className="font-semibold text-[#1e293b]">默认指纹偏好</h3>
            <div className="grid grid-cols-3 gap-4">
              <div>
                <label className="block text-[12px] text-[#64748b] mb-1">默认操作系统</label>
                <select
                  value={cfg.defaultWindowPrefs.defaultOs}
                  onChange={(e) =>
                    setCfg({
                      ...cfg,
                      defaultWindowPrefs: { ...cfg.defaultWindowPrefs, defaultOs: e.target.value },
                    })
                  }
                  className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2]"
                >
                  <option value="Windows">Windows</option>
                  <option value="macOS">macOS</option>
                  <option value="Linux">Linux</option>
                </select>
              </div>
              <div>
                <label className="block text-[12px] text-[#64748b] mb-1">默认分辨率</label>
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
                  className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2]"
                >
                  {['1920x1080', '1600x900', '1536x864', '1440x900', '2560x1440', '1366x768'].map((r) => (
                    <option key={r} value={r}>
                      {r}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="block text-[12px] text-[#64748b] mb-1">默认 WebRTC</label>
                <select
                  value={cfg.defaultWindowPrefs.defaultWebRTC}
                  onChange={(e) =>
                    setCfg({
                      ...cfg,
                      defaultWindowPrefs: { ...cfg.defaultWindowPrefs, defaultWebRTC: e.target.value },
                    })
                  }
                  className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2]"
                >
                  <option value="3">替换（推荐）</option>
                  <option value="0">允许（真实IP）</option>
                  <option value="2">禁用</option>
                </select>
              </div>
            </div>
          </section>
        </div>
      )}

      {/* Tab 3: Bookmarks & Global AutoComplete */}
      {topTab === 'bookmarks' && (
        <div className="flex-1 overflow-auto p-5 space-y-5 text-[13px]">
          <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Bookmark className="w-4 h-4 text-[#2563eb]" />
                <h3 className="font-semibold text-[#1e293b]">导入 Chrome 书签</h3>
              </div>
              <div className="flex items-center gap-2">
                <select
                  value={cfg.bookmarksMode}
                  onChange={(e) => setCfg({ ...cfg, bookmarksMode: e.target.value })}
                  className="h-[32px] px-2.5 rounded-[7px] border border-[#dce4f2] text-[12px]"
                >
                  <option value="merge">合并模式（保留原有书签）</option>
                  <option value="replace">替换模式（仅显示全局书签）</option>
                </select>
                <label className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[7px] bg-[#eff5ff] text-[#2563eb] text-[12px] font-medium hover:bg-[#e0ecff] cursor-pointer">
                  <Upload className="w-3.5 h-3.5" />
                  <span>导入 HTML 书签</span>
                  <input type="file" accept=".html,.htm" className="hidden" onChange={handleBookmarkFileUpload} />
                </label>
                {(cfg.bookmarks?.length || 0) > 0 && (
                  <button
                    onClick={() => setCfg({ ...cfg, bookmarks: [] })}
                    className="h-[32px] px-2.5 rounded-[7px] border border-red-200 text-red-500 text-[12px] hover:bg-red-50"
                  >
                    清空书签
                  </button>
                )}
              </div>
            </div>
            <div className="max-h-44 overflow-auto rounded-lg border border-[#edf2fa] divide-y divide-[#f1f5f9]">
              {(cfg.bookmarks?.length || 0) === 0 ? (
                <div className="py-8 text-center text-[12px] text-[#94a3b8]">暂无书签，请选择通过 Chrome 导出的 HTML 书签文件</div>
              ) : (
                cfg.bookmarks.map((bm, i) => (
                  <div key={`${bm.url}-${i}`} className="px-3 py-2 flex items-center justify-between text-[12px]">
                    <div className="truncate">
                      <span className="font-medium text-[#1e293b] mr-2">{bm.title}</span>
                      <span className="text-[#94a3b8]">{bm.url}</span>
                    </div>
                    <button
                      onClick={() =>
                        setCfg({ ...cfg, bookmarks: cfg.bookmarks.filter((_, idx) => idx !== i) })
                      }
                      className="text-red-500 hover:underline shrink-0 ml-2"
                    >
                      删除
                    </button>
                  </div>
                ))
              )}
            </div>
          </section>

          <section className="rounded-[12px] border border-[#e8eef8] p-4 space-y-3">
            <div>
              <h3 className="font-semibold text-[#1e293b]">浏览器全局自动填充用户名密码</h3>
              <p className="text-[12px] text-[#94a3b8]">为所有浏览器窗口在指定网站自动填充用户名与密码。</p>
            </div>
            <div className="grid grid-cols-12 gap-2">
              <input
                value={newCred.url}
                onChange={(e) => setNewCred({ ...newCred, url: e.target.value })}
                placeholder="网站 URL (https://...)"
                className="col-span-5 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] text-[12.5px]"
              />
              <input
                value={newCred.username}
                onChange={(e) => setNewCred({ ...newCred, username: e.target.value })}
                placeholder="用户名"
                className="col-span-3 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] text-[12.5px]"
              />
              <input
                type="password"
                value={newCred.password}
                onChange={(e) => setNewCred({ ...newCred, password: e.target.value })}
                placeholder="密码"
                className="col-span-3 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] text-[12.5px]"
              />
              <button
                onClick={handleAddCred}
                className="col-span-1 h-[34px] rounded-[8px] bg-[#2563eb] text-white flex items-center justify-center hover:bg-[#1d4ed8]"
                title="添加"
              >
                <Plus className="w-4 h-4" />
              </button>
            </div>
            <div className="rounded-lg border border-[#edf2fa] divide-y divide-[#f1f5f9]">
              {(cfg.autoFillCredentials?.length || 0) === 0 ? (
                <div className="py-6 text-center text-[12px] text-[#94a3b8]">暂无自动填充规则</div>
              ) : (
                cfg.autoFillCredentials.map((c) => (
                  <div key={c.id} className="px-3 py-2 flex items-center justify-between text-[12px]">
                    <div className="flex items-center gap-4 truncate">
                      <span className="font-medium text-[#1e293b]">{c.url}</span>
                      <span className="text-[#475569]">账号：{c.username}</span>
                      <span className="text-[#94a3b8]">密码：••••••</span>
                    </div>
                    <button
                      onClick={() =>
                        setCfg({
                          ...cfg,
                          autoFillCredentials: cfg.autoFillCredentials.filter((x) => x.id !== c.id),
                        })
                      }
                      className="text-red-500 hover:underline shrink-0"
                    >
                      删除
                    </button>
                  </div>
                ))
              )}
            </div>
          </section>
        </div>
      )}
    </div>
  );
};
