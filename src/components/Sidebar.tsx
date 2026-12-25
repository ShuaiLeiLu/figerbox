import React, { useState } from 'react';
import {
  AppWindow,
  Bookmark,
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

interface MenuItemDef {
  key: NavTab;
  label: string;
  icon: React.FC<{ className?: string }>;
  perm?: string;
}

const MENU_GROUPS: { id: string; title: string; items: MenuItemDef[] }[] = [
  {
    id: 'workspace',
    title: '工作台',
    items: [
      { key: 'dashboard', label: '首页', icon: LayoutDashboard },
      { key: 'browsers', label: '浏览器窗口', icon: AppWindow, perm: 'browser:list' },
      { key: 'synchronizer', label: '同步器', icon: Layers, perm: 'browser:open' },
      { key: 'rpa', label: 'RPA自动化', icon: Bot, perm: 'browser:open' },
    ],
  },
  {
    id: 'assets',
    title: '资源管理',
    items: [
      { key: 'groups', label: '分组管理', icon: FolderKanban, perm: 'group:list' },
      { key: 'proxies', label: '代理IP', icon: Globe, perm: 'proxy:list' },
      { key: 'extensions', label: '扩展中心', icon: Puzzle, perm: 'extensions:index' },
      { key: 'bookmarks', label: '收藏夹', icon: Bookmark },
    ],
  },
  {
    id: 'system',
    title: '团队与系统',
    items: [
      { key: 'employees', label: '员工管理', icon: Users, perm: 'user:manage' },
      { key: 'recycle', label: '窗口回收站', icon: Trash2, perm: 'recycle:list' },
      { key: 'logs', label: '操作日志', icon: FileText, perm: 'logs:list' },
      { key: 'settings', label: '系统设置', icon: Settings, perm: 'setting:manage' },
    ],
  },
];

export const Sidebar: React.FC<SidebarProps> = ({ activeTab, onSelectTab, user }) => {
  const [collapsed, setCollapsed] = useState(false);

  const canSee = (item: MenuItemDef) => {
    if (user.userType === 1) return true;
    if (item.key === 'employees') return user.userType <= 3 || user.permissions.includes('user:manage');
    return !item.perm || user.permissions.includes(item.perm);
  };

  const visibleGroups = MENU_GROUPS.map((g) => ({
    ...g,
    items: g.items.filter(canSee),
  })).filter((g) => g.items.length > 0);

  return (
    <aside
      className={`shrink-0 flex flex-col bg-parchment border-r border-black/[0.06] transition-[width] duration-200 select-none ${
        collapsed ? 'w-[64px]' : 'w-[208px]'
      }`}
    >
      <nav className="flex-1 min-h-0 overflow-y-auto px-3 py-3 space-y-4">
        {visibleGroups.map((group) => (
          <div key={group.id}>
            {!collapsed && (
              <div className="px-2.5 mb-1.5 text-micro font-semibold text-ink-48">
                {group.title}
              </div>
            )}
            <div className="space-y-0.5">
              {group.items.map((item) => {
                const Icon = item.icon;
                const active = activeTab === item.key;
                return (
                  <button
                    key={item.key}
                    onClick={() => onSelectTab(item.key)}
                    title={collapsed ? item.label : undefined}
                    aria-current={active ? 'page' : undefined}
                    className={`w-full h-[34px] flex items-center gap-2.5 rounded-sm text-caption ${
                      collapsed ? 'justify-center' : 'px-2.5'
                    } ${
                      active
                        ? 'bg-canvas text-ink font-semibold shadow-card'
                        : 'text-ink-80 hover:bg-black/[0.04] hover:text-ink'
                    }`}
                  >
                    <Icon
                      className={`w-[16px] h-[16px] shrink-0 ${
                        active ? 'text-primary' : 'text-ink-60'
                      }`}
                    />
                    {!collapsed && <span className="truncate">{item.label}</span>}
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </nav>

      <div className={`px-3 py-2.5 border-t border-black/[0.05] flex ${collapsed ? 'justify-center' : 'justify-between items-center'}`}>
        {!collapsed && <span className="text-micro text-ink-48 pl-1">导航栏</span>}
        <button
          onClick={() => setCollapsed((v) => !v)}
          title={collapsed ? '展开侧边栏' : '收起侧边栏'}
          aria-label={collapsed ? '展开侧边栏' : '收起侧边栏'}
          className="w-7 h-7 flex items-center justify-center rounded-sm text-ink-60 hover:text-ink hover:bg-black/[0.05]"
        >
          {collapsed ? <PanelLeftOpen className="w-[16px] h-[16px]" /> : <PanelLeftClose className="w-[16px] h-[16px]" />}
        </button>
      </div>
    </aside>
  );
};
