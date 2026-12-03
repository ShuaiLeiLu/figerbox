import React, { useEffect, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { api } from '../api';
import type { NavTab, OperationLogItem, UserAccount } from '../types';

interface DashboardPageProps {
  currentUser: UserAccount;
  onNavigate: (tab: NavTab) => void;
}

const ROLE_BADGE: Record<number, string> = {
  1: '主账号',
  2: '管理员',
  3: '经理',
  4: '成员',
};

export const DashboardPage: React.FC<DashboardPageProps> = ({ currentUser, onNavigate }) => {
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
  const [recentLogs, setRecentLogs] = useState<OperationLogItem[]>([]);
  const [loading, setLoading] = useState(false);

  const loadData = async () => {
    setLoading(true);
    try {
      const [ov, lg] = await Promise.all([
        api.dashboardOverview().catch(() => null),
        api.listLogs({ page: 0, pageSize: 6, logKind: 'action' }).catch(() => null),
      ]);
      if (ov) setStats(ov);
      if (lg && lg.list) setRecentLogs(lg.list);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadData();
  }, []);

  const cards: { tab: NavTab; label: string; value: number; detail: string }[] = [
    { tab: 'proxies', label: '代理 IP', value: stats.totalProxies, detail: `${stats.activeProxies} 个可用` },
    { tab: 'groups', label: '分组', value: stats.totalGroups, detail: '按业务或团队归档窗口' },
    { tab: 'employees', label: '团队成员', value: stats.totalUsers, detail: `${stats.enabledUsers} 人已启用` },
    { tab: 'extensions', label: '已启用扩展', value: stats.enabledExtensions, detail: '团队共享的浏览器插件' },
    { tab: 'recycle', label: '窗口回收站', value: stats.recycledCount, detail: '可恢复的窗口' },
  ];

  return (
    <div className="h-full overflow-auto bg-canvas">
      {/* Dark tile */}
      <section className="bg-tile-1 text-white px-8 py-12 text-center">
        <p className="text-caption text-on-dark-muted">
          {currentUser.name || currentUser.username}，{ROLE_BADGE[currentUser.userType] || '成员'}
        </p>
        <h1 className="mt-2 text-display-lg font-semibold tnum">{stats.totalProfiles} 个浏览器窗口</h1>
        <p className="mt-3 text-tagline font-normal text-on-dark-muted tnum">
          {stats.openedCount} 个正在运行，今日打开 {stats.todayOpens} 次
        </p>
        <div className="mt-6 flex items-center justify-center gap-5">
          <button onClick={() => onNavigate('browsers')} className="btn btn-primary btn-lg">
            管理窗口
          </button>
          <button onClick={() => onNavigate('settings')} className="text-body text-primary-dark hover:underline">
            系统设置
          </button>
        </div>
      </section>

      {/* Parchment tile */}
      <section className="bg-parchment px-8 py-8">
        <div className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-5 gap-5">
          {cards.map((c) => (
            <button key={c.tab} onClick={() => onNavigate(c.tab)} className="card text-left">
              <div className="text-body font-semibold text-ink">{c.label}</div>
              <div className="mt-3 text-display-lg font-semibold text-ink tnum">{c.value}</div>
              <div className="mt-2 text-fine text-ink-60">{c.detail}</div>
              <div className="mt-4 text-caption text-primary">查看</div>
            </button>
          ))}
        </div>
      </section>

      {/* White tile */}
      <section className="px-8 py-8">
        <div className="flex items-center justify-between mb-4">
          <h2 className="text-tagline font-semibold text-ink">最近团队动态</h2>
          <div className="flex items-center gap-3">
            <button onClick={() => onNavigate('logs')} className="link text-caption">
              查看全部日志
            </button>
            <button onClick={loadData} title="刷新统计" className="btn-icon">
              <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>
        <div className="divide-y divide-divider border-t border-hairline">
          {recentLogs.length === 0 ? (
            <div className="py-10 text-center text-ink-60">还没有操作记录</div>
          ) : (
            recentLogs.map((log) => (
              <div key={log.id} className="py-3 flex items-center justify-between gap-4">
                <div className="flex items-center gap-3 min-w-0">
                  <span className="text-caption font-semibold text-ink shrink-0">{log.action}</span>
                  <span className="text-caption text-ink-80 truncate">{log.content}</span>
                </div>
                <div className="flex items-center gap-4 text-fine text-ink-60 shrink-0">
                  <span>{log.username}</span>
                  <span className="tnum">{log.createdTime}</span>
                </div>
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
};
