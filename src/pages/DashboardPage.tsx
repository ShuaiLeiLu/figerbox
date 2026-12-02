import React, { useEffect, useState } from 'react';
import {
  AppWindow,
  Globe,
  Users,
  Puzzle,
  Trash2,
  Settings,
  FileText,
  FolderKanban,
  ArrowRight,
  RefreshCw,
} from 'lucide-react';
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

  const quickEntries: { tab: NavTab; title: string; desc: string; icon: React.FC<{ className?: string }>; bg: string }[] = [
    { tab: 'browsers', title: '浏览器窗口', desc: '管理多账号独立指纹环境', icon: AppWindow, bg: 'bg-blue-50 text-[#2563eb]' },
    { tab: 'groups', title: '分组管理', desc: '按业务/团队分类归档窗口', icon: FolderKanban, bg: 'bg-indigo-50 text-indigo-600' },
    { tab: 'proxies', title: '代理 IP 池', desc: '多协议代理检测与批量分配', icon: Globe, bg: 'bg-emerald-50 text-emerald-600' },
    { tab: 'extensions', title: '扩展中心', desc: '团队插件上传与指定窗口挂载', icon: Puzzle, bg: 'bg-purple-50 text-purple-600' },
    { tab: 'recycle', title: '窗口回收站', desc: `已回收 ${stats.recycledCount} 个可恢复窗口`, icon: Trash2, bg: 'bg-amber-50 text-amber-600' },
    { tab: 'settings', title: '系统设置', desc: '缓存/托盘/默认偏好/API鉴权', icon: Settings, bg: 'bg-slate-100 text-slate-600' },
  ];

  return (
    <div className="h-full overflow-auto bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] p-6 space-y-6">
      {/* Greeting row */}
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-3">
          <h1 className="text-[18px] font-semibold text-[#1e293b]">
            欢迎您，{currentUser.name || currentUser.username}
          </h1>
          <span className="px-2.5 py-0.5 rounded-full text-[12px] font-medium bg-[#eff5ff] text-[#2563eb] border border-[#dce7fb]">
            {ROLE_BADGE[currentUser.userType] || '成员'}
          </span>
        </div>
        <button
          onClick={loadData}
          className="inline-flex items-center gap-1.5 h-8 px-3 rounded-[8px] border border-[#dce4f2] text-[12px] text-[#475569] hover:border-[#2563eb] hover:text-[#2563eb] transition"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          <span>刷新统计</span>
        </button>
      </div>

      {/* Main Stats Card (1:1 BitBrowser clean overview card) */}
      <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-4">
        <div
          onClick={() => onNavigate('browsers')}
          className="cursor-pointer rounded-[12px] border border-[#e6edf8] bg-gradient-to-br from-[#f8fbff] to-white p-4 hover:border-[#93bbfc] transition"
        >
          <div className="flex items-center justify-between text-[#64748b] text-[12.5px]">
            <span>浏览器窗口</span>
            <AppWindow className="w-4 h-4 text-[#2563eb]" />
          </div>
          <div className="mt-2 text-[26px] font-bold text-[#1e293b]">{stats.totalProfiles}</div>
          <div className="mt-1.5 flex items-center gap-3 text-[11.5px] text-[#64748b]">
            <span>运行中 <strong className="text-emerald-600">{stats.openedCount}</strong></span>
            <span>今日打开 <strong className="text-[#2563eb]">{stats.todayOpens}</strong></span>
          </div>
        </div>

        <div
          onClick={() => onNavigate('proxies')}
          className="cursor-pointer rounded-[12px] border border-[#e6edf8] bg-gradient-to-br from-[#f6fdf9] to-white p-4 hover:border-emerald-300 transition"
        >
          <div className="flex items-center justify-between text-[#64748b] text-[12.5px]">
            <span>代理 IP 池</span>
            <Globe className="w-4 h-4 text-emerald-600" />
          </div>
          <div className="mt-2 text-[26px] font-bold text-[#1e293b]">{stats.totalProxies}</div>
          <div className="mt-1.5 flex items-center gap-3 text-[11.5px] text-[#64748b]">
            <span>可用 <strong className="text-emerald-600">{stats.activeProxies}</strong></span>
            <span>分组 <strong className="text-[#1e293b]">{stats.totalGroups}</strong></span>
          </div>
        </div>

        <div
          onClick={() => onNavigate('employees')}
          className="cursor-pointer rounded-[12px] border border-[#e6edf8] bg-gradient-to-br from-[#f9f8ff] to-white p-4 hover:border-purple-300 transition"
        >
          <div className="flex items-center justify-between text-[#64748b] text-[12.5px]">
            <span>团队成员</span>
            <Users className="w-4 h-4 text-purple-600" />
          </div>
          <div className="mt-2 text-[26px] font-bold text-[#1e293b]">{stats.totalUsers}</div>
          <div className="mt-1.5 text-[11.5px] text-[#64748b]">
            正常启用 <strong className="text-purple-600">{stats.enabledUsers}</strong> 人
          </div>
        </div>

        <div
          onClick={() => onNavigate('extensions')}
          className="cursor-pointer rounded-[12px] border border-[#e6edf8] bg-gradient-to-br from-[#fffaf5] to-white p-4 hover:border-amber-300 transition"
        >
          <div className="flex items-center justify-between text-[#64748b] text-[12.5px]">
            <span>已启用扩展</span>
            <Puzzle className="w-4 h-4 text-amber-600" />
          </div>
          <div className="mt-2 text-[26px] font-bold text-[#1e293b]">{stats.enabledExtensions}</div>
          <div className="mt-1.5 text-[11.5px] text-[#64748b]">
            回收站 <strong className="text-amber-600">{stats.recycledCount}</strong> 个窗口
          </div>
        </div>
      </div>

      {/* Quick Tools */}
      <div>
        <h2 className="text-[14px] font-semibold text-[#1e293b] mb-3">常用功能快捷入口</h2>
        <div className="grid grid-cols-2 lg:grid-cols-3 gap-3">
          {quickEntries.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.tab}
                onClick={() => onNavigate(item.tab)}
                className="flex items-center gap-3.5 p-3.5 rounded-[11px] border border-[#ebf0f8] bg-[#fcfdff] hover:border-[#93bbfc] hover:bg-[#f5f9ff] text-left transition group"
              >
                <div className={`w-10 h-10 rounded-[10px] shrink-0 flex items-center justify-center ${item.bg}`}>
                  <Icon className="w-5 h-5" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="text-[13.5px] font-semibold text-[#1e293b] flex items-center justify-between">
                    <span>{item.title}</span>
                    <ArrowRight className="w-3.5 h-3.5 text-[#94a3b8] group-hover:text-[#2563eb] group-hover:translate-x-0.5 transition" />
                  </div>
                  <div className="text-[12px] text-[#64748b] truncate mt-0.5">{item.desc}</div>
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {/* Recent Audit Activity */}
      <div>
        <div className="flex items-center justify-between mb-2.5">
          <h2 className="text-[14px] font-semibold text-[#1e293b] flex items-center gap-1.5">
            <FileText className="w-4 h-4 text-[#2563eb]" /> 最近团队动态
          </h2>
          <button
            onClick={() => onNavigate('logs')}
            className="text-[12px] text-[#2563eb] hover:underline"
          >
            查看全部日志
          </button>
        </div>
        <div className="rounded-[11px] border border-[#ebf0f8] divide-y divide-[#f1f5f9]">
          {recentLogs.length === 0 ? (
            <div className="py-8 text-center text-[12.5px] text-[#94a3b8]">暂无操作动态</div>
          ) : (
            recentLogs.map((log) => (
              <div key={log.id} className="px-4 py-2.5 flex items-center justify-between text-[12.5px]">
                <div className="flex items-center gap-2.5 min-w-0">
                  <span className="px-2 py-0.5 rounded bg-[#eff5ff] text-[#2563eb] text-[11px] shrink-0">
                    {log.action}
                  </span>
                  <span className="text-[#334155] truncate">{log.content}</span>
                </div>
                <div className="flex items-center gap-3 text-[11.5px] text-[#94a3b8] shrink-0 ml-3">
                  <span>{log.username}</span>
                  <span className="font-mono">{log.createdTime}</span>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
