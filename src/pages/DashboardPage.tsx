import React, { useCallback, useEffect, useState } from 'react';
import { isMyGoDesktop } from '../desktopHost';
import {
  AppWindow,
  Bot,
  ChevronRight,
  FolderKanban,
  Globe,
  Layers,
  Loader2,
  Play,
  Puzzle,
  RefreshCw,
  Settings,
  Square,
  Trash2,
  Users,
} from 'lucide-react';
import { api } from '../api';
import type { BrowserProfile, NavTab, OperationLogItem, UserAccount } from '../types';

interface DashboardPageProps {
  currentUser: UserAccount;
  onNavigate: (tab: NavTab) => void;
  refreshToken?: number;
  onNotify?: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const ROLE_BADGE: Record<number, string> = {
  1: '主账号',
  2: '管理员',
  3: '经理',
  4: '成员',
};

function getGreeting(): string {
  const hour = new Date().getHours();
  if (hour < 6) return '夜深了';
  if (hour < 12) return '早上好';
  if (hour < 14) return '中午好';
  if (hour < 18) return '下午好';
  return '晚上好';
}

function formatShortTime(raw?: string): string {
  if (!raw) return '';
  // e.g. "2026-12-03 12:53:02" -> "12-03 12:53"
  const m = raw.match(/^\d{4}-(\d{2}-\d{2})\s+(\d{2}:\d{2})/);
  if (m) return `${m[1]} ${m[2]}`;
  return raw;
}

export const DashboardPage: React.FC<DashboardPageProps> = ({
  currentUser,
  onNavigate,
  refreshToken = 0,
  onNotify,
}) => {
  const [stats, setStats] = useState({
    totalProfiles: 0,
    openedCount: 0,
    todayOpens: 0,
    recycledCount: 0,
    totalGroups: 0,
    totalProxies: 0,
    activeProxies: 0,
    totalUsers: 0,
    enabledUsers: 0,
    enabledExtensions: 0,
  });
  const [recentProfiles, setRecentProfiles] = useState<BrowserProfile[]>([]);
  const [recentLogs, setRecentLogs] = useState<OperationLogItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [busyProfileId, setBusyProfileId] = useState<string | null>(null);

  const loadData = useCallback(async () => {
    setLoading(true);
    try {
      const [ov, lg, br] = await Promise.all([
        api.dashboardOverview().catch(() => null),
        api.listLogs({ page: 0, pageSize: 6, logKind: 'action' }).catch(() => null),
        api.listBrowsers({ page: 0, pageSize: 6, sortBy: 'seq', sort: 'desc' }).catch(() => null),
      ]);
      if (ov) setStats(ov);
      if (lg && lg.list) setRecentLogs(lg.list);
      if (br && br.list) setRecentProfiles(br.list);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadData();
  }, [loadData, refreshToken]);

  const handleToggleProfile = async (profile: BrowserProfile) => {
    if (busyProfileId) return;
    setBusyProfileId(profile.id);
    try {
      if (profile.status === 1) {
        await api.closeBrowser(profile.id);
        onNotify?.(`已关闭窗口 #${profile.seq}`, 'info');
      } else {
        await api.openBrowser(profile.id);
        onNotify?.(`正在打开窗口 #${profile.seq}`, 'success');
      }
      await loadData();
    } catch (err: unknown) {
      onNotify?.(String((err as Error).message || err), 'error');
    } finally {
      setBusyProfileId(null);
    }
  };

  const metricCards: {
    tab: NavTab;
    label: string;
    value: number;
    detail: string;
    icon: React.FC<{ className?: string }>;
  }[] = [
    {
      tab: 'proxies',
      label: '代理 IP',
      value: stats.totalProxies,
      detail: `${stats.activeProxies} 个可用`,
      icon: Globe,
    },
    {
      tab: 'groups',
      label: '分组管理',
      value: stats.totalGroups,
      detail: '按业务归档窗口',
      icon: FolderKanban,
    },
    {
      tab: 'employees',
      label: '团队成员',
      value: stats.totalUsers,
      detail: `${stats.enabledUsers} 人已启用`,
      icon: Users,
    },
    {
      tab: 'extensions',
      label: '已启用扩展',
      value: stats.enabledExtensions,
      detail: '团队共享插件',
      icon: Puzzle,
    },
    {
      tab: 'recycle',
      label: '窗口回收站',
      value: stats.recycledCount,
      detail: '可恢复的窗口',
      icon: Trash2,
    },
  ];

  const quickEntries: {
    tab: NavTab;
    title: string;
    desc: string;
    icon: React.FC<{ className?: string }>;
  }[] = [
    { tab: 'browsers', title: '全部窗口', desc: '创建、分组与批量管理', icon: AppWindow },
    { tab: 'synchronizer', title: '多窗同步器', desc: isMyGoDesktop ? '网页滚动与分组操作' : '键鼠操作实时同步', icon: Layers },
    { tab: 'rpa', title: 'RPA 自动化', desc: isMyGoDesktop ? '编排并运行普通网页任务' : '编排定时与自动任务', icon: Bot },
  ];

  const displayName = currentUser.name || currentUser.username;

  return (
    <div className="h-full overflow-y-auto bg-parchment">
      <div className="max-w-[1280px] mx-auto px-7 py-6 space-y-5">
        {/* Top Greeting & Primary Action Bar */}
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="min-w-0">
            <div className="flex items-center gap-2.5">
              <h1 className="text-lead font-semibold text-ink tracking-[-0.02em] truncate">
                {getGreeting()}，{displayName}
              </h1>
              <span className="px-2 py-0.5 rounded-full bg-canvas border border-black/[0.07] text-micro font-semibold text-ink-60 shadow-xs shrink-0">
                {ROLE_BADGE[currentUser.userType] || '成员'}
              </span>
            </div>
            <p className="mt-1 text-fine text-ink-60">
              工作区环境、代理节点与团队动态一览
            </p>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              onClick={loadData}
              disabled={loading}
              title="刷新总览数据"
              aria-label="刷新总览数据"
              className="w-8 h-8 flex items-center justify-center rounded-full bg-canvas border border-black/[0.08] shadow-xs text-ink-60 hover:text-ink hover:border-black/[0.14]"
            >
              <RefreshCw className={`w-[14px] h-[14px] ${loading ? 'animate-spin' : ''}`} />
            </button>
            <button onClick={() => onNavigate('settings')} className="btn btn-pearl rounded-full">
              <Settings className="w-[14px] h-[14px] text-ink-60" />
              <span>系统设置</span>
            </button>
            <button onClick={() => onNavigate('browsers')} className="btn btn-primary">
              <AppWindow className="w-[14px] h-[14px]" />
              <span>管理窗口</span>
            </button>
          </div>
        </div>

        {/* Core Status Overview Bento Card (Clean White Apple Surface) */}
        <section className="hig-card px-6 py-5">
          <div className="flex flex-col lg:flex-row lg:items-center lg:justify-between gap-6">
            {/* Left: Key Environment Summary */}
            <div className="min-w-0">
              <div className="flex items-center gap-2.5">
                <span className="text-caption font-semibold text-ink-60">浏览器环境</span>
                <span
                  className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-micro font-semibold tnum ${
                    stats.openedCount > 0
                      ? 'bg-success-soft text-success'
                      : 'bg-parchment text-ink-60'
                  }`}
                >
                  <span
                    className={`w-1.5 h-1.5 rounded-full ${
                      stats.openedCount > 0 ? 'bg-success-dark' : 'bg-chip'
                    }`}
                  />
                  {stats.openedCount > 0 ? `${stats.openedCount} 个运行中` : '当前无运行窗口'}
                </span>
              </div>

              <div className="mt-2.5 flex flex-wrap items-baseline gap-x-7 gap-y-2">
                <div className="flex items-baseline gap-2">
                  <span className="text-display-lg font-semibold text-ink tnum tracking-[-0.02em]">
                    {stats.totalProfiles}
                  </span>
                  <span className="text-caption text-ink-60">个已配置窗口</span>
                </div>

                <div className="hidden sm:block w-px h-6 bg-divider self-center" />

                <div className="flex items-center gap-6 text-fine">
                  <div>
                    <div className="text-ink-48">今日打开</div>
                    <div className="mt-0.5 text-body font-semibold text-ink tnum">
                      {stats.todayOpens} <span className="text-fine font-normal text-ink-60">次</span>
                    </div>
                  </div>
                  <div>
                    <div className="text-ink-48">代理可用</div>
                    <div className="mt-0.5 text-body font-semibold text-ink tnum">
                      {stats.activeProxies}
                      <span className="text-fine font-normal text-ink-60"> / {stats.totalProxies}</span>
                    </div>
                  </div>
                </div>
              </div>
            </div>

            {/* Right: Compact Quick Feature Shortcuts */}
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5 lg:w-[490px] shrink-0">
              {quickEntries.map((item) => {
                const Icon = item.icon;
                return (
                  <button
                    key={item.tab}
                    onClick={() => onNavigate(item.tab)}
                    className="group flex items-center gap-3 px-3.5 py-3 rounded-md bg-parchment/80 hover:bg-parchment border border-black/[0.04] hover:border-black/[0.09] text-left transition-colors"
                  >
                    <div className="w-8 h-8 rounded-sm bg-canvas border border-black/[0.06] shadow-xs flex items-center justify-center shrink-0 text-ink-60 group-hover:text-primary transition-colors">
                      <Icon className="w-4 h-4" />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="text-caption font-semibold text-ink truncate">{item.title}</div>
                      <div className="text-micro text-ink-60 truncate mt-0.5">{item.desc}</div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </section>

        {/* Compact 5-Column Resource Metric Strip */}
        <section className="grid grid-cols-2 sm:grid-cols-3 xl:grid-cols-5 gap-3.5">
          {metricCards.map((c) => {
            const Icon = c.icon;
            return (
              <button
                key={c.tab}
                onClick={() => onNavigate(c.tab)}
                className="hig-card-interactive group px-4 py-3.5 text-left flex flex-col justify-between min-h-[104px]"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="w-7 h-7 rounded-sm bg-parchment text-ink-60 group-hover:bg-primary-soft group-hover:text-primary flex items-center justify-center shrink-0 transition-colors">
                      <Icon className="w-[15px] h-[15px]" />
                    </span>
                    <span className="text-caption font-semibold text-ink truncate">{c.label}</span>
                  </div>
                  <ChevronRight className="w-4 h-4 text-ink-48 group-hover:text-primary group-hover:translate-x-0.5 transition-all shrink-0" />
                </div>

                <div className="mt-3 flex items-baseline justify-between gap-2">
                  <span className="text-lead font-semibold text-ink tnum tracking-[-0.02em]">
                    {c.value}
                  </span>
                  <span className="text-fine text-ink-60 truncate">{c.detail}</span>
                </div>
              </button>
            );
          })}
        </section>

        {/* Lower Split Workspace: Recent Windows + Recent Activity */}
        <section className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
          {/* Left (7 cols): Recent Browser Windows with Quick Launch */}
          <div className="lg:col-span-7 hig-card overflow-hidden">
            <div className="px-5 py-3.5 border-b border-divider flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <h2 className="text-body font-semibold text-ink">最近窗口</h2>
                <span className="text-fine text-ink-48 tnum">共 {stats.totalProfiles} 个</span>
              </div>
              <button
                onClick={() => onNavigate('browsers')}
                className="inline-flex items-center gap-0.5 text-fine text-primary hover:underline"
              >
                <span>查看全部</span>
                <ChevronRight className="w-3.5 h-3.5" />
              </button>
            </div>

            {recentProfiles.length === 0 ? (
              <div className="px-5 py-12 text-center">
                <p className="text-caption text-ink-60">还没有创建浏览器窗口</p>
                <button
                  onClick={() => onNavigate('browsers')}
                  className="mt-3 btn btn-pearl btn-sm rounded-full"
                >
                  前往创建窗口
                </button>
              </div>
            ) : (
              <div className="divide-y divide-divider">
                {recentProfiles.map((p) => {
                  const isRunning = p.status === 1;
                  const isOpening = p.status === 2 || busyProfileId === p.id;
                  return (
                    <div
                      key={p.id}
                      className="px-5 py-3 flex items-center justify-between gap-3 hover:bg-pearl transition-colors"
                    >
                      <div className="flex items-center gap-3 min-w-0">
                        <span
                          className={`w-2 h-2 rounded-full shrink-0 ${
                            isRunning
                              ? 'bg-success-dark'
                              : isOpening
                                ? 'bg-warning-dark animate-pulse'
                                : 'bg-chip'
                          }`}
                          title={isRunning ? '运行中' : isOpening ? '处理中' : '未运行'}
                        />
                        <span className="px-1.5 py-0.5 rounded-xs bg-parchment font-mono text-micro text-ink-60 tnum shrink-0">
                          #{p.seq}
                        </span>
                        <div className="min-w-0">
                          <div className="flex items-center gap-2 min-w-0">
                            <span className="text-caption font-semibold text-ink truncate">
                              {p.name || `窗口 #${p.seq}`}
                            </span>
                            {p.groupName && (
                              <span className="px-1.5 py-0.5 rounded-xs bg-parchment text-micro text-ink-60 shrink-0">
                                {p.groupName}
                              </span>
                            )}
                          </div>
                          <div className="text-micro text-ink-48 truncate mt-0.5 tnum">
                            {p.proxyType && p.proxyType !== 'noproxy'
                              ? `${p.proxyType.toUpperCase()} · ${p.lastIp || p.host || '已配置代理'}`
                              : '直连网络'}
                            {p.lastOpenTime ? ` · 上次打开 ${formatShortTime(p.lastOpenTime)}` : ''}
                          </div>
                        </div>
                      </div>

                      <button
                        onClick={() => handleToggleProfile(p)}
                        disabled={Boolean(busyProfileId)}
                        className={`h-7 px-3 rounded-full text-fine inline-flex items-center gap-1.5 shrink-0 ${
                          isRunning
                            ? 'bg-danger-soft text-danger hover:opacity-90'
                            : 'bg-primary-soft text-primary hover:bg-primary hover:text-white'
                        }`}
                      >
                        {isOpening ? (
                          <Loader2 className="w-3 h-3 animate-spin" />
                        ) : isRunning ? (
                          <Square className="w-3 h-3 fill-current" />
                        ) : (
                          <Play className="w-3 h-3 fill-current" />
                        )}
                        <span>{isRunning ? '关闭' : '打开'}</span>
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Right (5 cols): Recent Team Activity */}
          <div className="lg:col-span-5 hig-card overflow-hidden">
            <div className="px-5 py-3.5 border-b border-divider flex items-center justify-between gap-3">
              <h2 className="text-body font-semibold text-ink">最近团队动态</h2>
              <button
                onClick={() => onNavigate('logs')}
                className="inline-flex items-center gap-0.5 text-fine text-primary hover:underline"
              >
                <span>全部日志</span>
                <ChevronRight className="w-3.5 h-3.5" />
              </button>
            </div>

            {recentLogs.length === 0 ? (
              <div className="px-5 py-12 text-center text-caption text-ink-60">
                还没有操作记录
              </div>
            ) : (
              <div className="divide-y divide-divider">
                {recentLogs.map((log) => (
                  <div
                    key={log.id}
                    className="px-5 py-3 flex items-start justify-between gap-3 hover:bg-pearl transition-colors"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="px-1.5 py-0.5 rounded-xs bg-parchment text-micro font-semibold text-ink-80 shrink-0">
                          {log.action}
                        </span>
                        <span className="text-caption text-ink-80 truncate">{log.content}</span>
                      </div>
                      <div className="mt-1 flex items-center gap-2 text-micro text-ink-48">
                        <span className="truncate">{log.username}</span>
                        <span>·</span>
                        <span className="tnum shrink-0">{formatShortTime(log.createdTime)}</span>
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
};
