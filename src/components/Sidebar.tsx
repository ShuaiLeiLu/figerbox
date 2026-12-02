import React, { useState } from 'react';
import { AppWindow, FolderKanban, Globe, Users, ChevronLeft, ChevronRight } from 'lucide-react';
import type { NavTab, UserAccount } from '../types';

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  user: UserAccount;
}

const MENU_ITEMS: { key: NavTab; label: string; icon: React.FC<{ className?: string }>; perm?: string }[] = [
  { key: 'browsers', label: '浏览器窗口', icon: AppWindow, perm: 'browser:list' },
  { key: 'groups', label: '分组管理', icon: FolderKanban, perm: 'group:list' },
  { key: 'proxies', label: '代理IP', icon: Globe, perm: 'proxy:list' },
  { key: 'employees', label: '员工管理', icon: Users, perm: 'user:manage' },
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
      className={`relative shrink-0 flex flex-col justify-between transition-all duration-200 ${
        collapsed ? 'w-[64px]' : 'w-[192px]'
      }`}
    >
      <nav className="pt-2 px-3 space-y-1.5">
        {visibleItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.key;
          return (
            <button
              key={item.key}
              onClick={() => onSelectTab(item.key)}
              title={collapsed ? item.label : undefined}
              className={`relative w-full h-[40px] flex items-center gap-3 px-3.5 rounded-[10px] text-[13.5px] transition-all ${
                active
                  ? 'bg-gradient-to-r from-[#cfe0ff] to-[#deeaff] text-[#1d5be6] font-semibold shadow-[0_2px_6px_rgba(37,99,235,0.08)]'
                  : 'text-[#475569] font-medium hover:bg-white/60 hover:text-[#1d5be6]'
              }`}
            >
              <Icon
                className={`w-[17px] h-[17px] shrink-0 ${
                  active ? 'text-[#2563eb]' : 'text-[#64748b]'
                }`}
              />
              {!collapsed && <span className="truncate">{item.label}</span>}
            </button>
          );
        })}
      </nav>

      {/* Collapsible handle pill flush against the floating white card */}
      <button
        onClick={() => setCollapsed((v) => !v)}
        title={collapsed ? '展开侧边栏' : '收起侧边栏'}
        className="absolute right-0 top-1/2 -translate-y-1/2 z-10 w-[16px] h-[36px] flex items-center justify-center rounded-l-md bg-white/95 border border-r-0 border-[#e2e9f6] text-[#64748b] shadow-[-2px_0_6px_rgba(15,23,42,0.04)] hover:text-[#2563eb] transition"
      >
        {collapsed ? <ChevronRight className="w-3.5 h-3.5" /> : <ChevronLeft className="w-3.5 h-3.5" />}
      </button>
    </aside>
  );
};
