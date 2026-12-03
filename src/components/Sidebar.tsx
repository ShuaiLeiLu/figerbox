import React, { useState } from 'react';
import {
  AppWindow,
  Bot,
  FileText,
  FolderKanban,
  Globe,
  Layers,
  LayoutDashboard,
  PanelLeftClose,
  PanelLeftOpen,
  Puzzle,
  Settings,
  Trash2,
  Users,
} from 'lucide-react';
import type { NavTab, UserAccount } from '../types';

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  user: UserAccount;
}

const MENU_ITEMS: { key: NavTab; label: string; icon: React.FC<{ className?: string }>; perm?: string }[] = [
  { key: 'dashboard', label: '首页', icon: LayoutDashboard },
  { key: 'browsers', label: '浏览器窗口', icon: AppWindow, perm: 'browser:list' },
  { key: 'synchronizer', label: '同步器', icon: Layers, perm: 'browser:open' },
  { key: 'rpa', label: 'RPA自动化', icon: Bot, perm: 'browser:open' },
  { key: 'groups', label: '分组管理', icon: FolderKanban, perm: 'group:list' },
  { key: 'proxies', label: '代理IP', icon: Globe, perm: 'proxy:list' },
  { key: 'extensions', label: '扩展中心', icon: Puzzle, perm: 'extensions:index' },
  { key: 'employees', label: '员工管理', icon: Users, perm: 'user:manage' },
  { key: 'recycle', label: '窗口回收站', icon: Trash2, perm: 'recycle:list' },
  { key: 'logs', label: '操作日志', icon: FileText, perm: 'logs:list' },
  { key: 'settings', label: '系统设置', icon: Settings, perm: 'setting:manage' },
];

export const Sidebar: React.FC<SidebarProps> = ({ activeTab, onSelectTab, user }) => {
  const [collapsed, setCollapsed] = useState(false);

  const visibleItems = MENU_ITEMS.filter((item) => {
    if (user.userType === 1) return true;
    if (item.key === 'employees') return user.userType <= 3 || user.permissions.includes('user:manage');
    return !item.perm || user.permissions.includes(item.perm);
  });

  return (
    <aside
      className={`shrink-0 flex flex-col border-r border-black/[0.08] transition-[width] duration-200 ${collapsed ? 'w-[64px]' : 'w-[200px]'
        }`}
    >
      <nav className="flex-1 min-h-0 overflow-y-auto p-3 space-y-0.5">
        {visibleItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.key;
          return (
            <button
              key={item.key}
              onClick={() => onSelectTab(item.key)}
              title={collapsed ? item.label : undefined}
              aria-current={active ? 'page' : undefined}
              className={`w-full h-9 flex items-center gap-3 rounded-sm text-caption ${collapsed ? 'justify-center' : 'px-3'
                } ${active ? 'bg-black/[0.06] text-ink font-semibold' : 'text-ink-80 hover:bg-black/[0.03]'}`}
            >
              <Icon className={`w-[17px] h-[17px] shrink-0 ${active ? 'text-primary' : 'text-ink-60'}`} />
              {!collapsed && <span className="truncate">{item.label}</span>}
            </button>
          );
        })}
      </nav>

      <div className={`p-3 flex ${collapsed ? 'justify-center' : ''}`}>
        <button
          onClick={() => setCollapsed((v) => !v)}
          title={collapsed ? '展开侧边栏' : '收起侧边栏'}
          className="btn-icon"
        >
          {collapsed ? <PanelLeftOpen className="w-[17px] h-[17px]" /> : <PanelLeftClose className="w-[17px] h-[17px]" />}
        </button>
      </div>
    </aside>
  );
};
