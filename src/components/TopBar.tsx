import React, { useState } from 'react';
import {
  RefreshCw,
  Cpu,
  Minus,
  Square,
  X,
  ChevronDown,
  KeyRound,
  LogOut,
  User as UserIcon,
} from 'lucide-react';
import { BrandLogo } from './BrandLogo';
import { api } from '../api';
import type { KernelStatus, UserAccount } from '../types';

interface TopBarProps {
  user: UserAccount;
  kernel: KernelStatus | null;
  onRefreshAll: () => void;
  onOpenKernelModal: () => void;
  onLogout: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const ROLE_TAG: Record<number, string> = {
  1: '主账号',
  2: '管理员',
  3: '经理',
  4: '成员',
};

export const TopBar: React.FC<TopBarProps> = ({
  user,
  kernel,
  onRefreshAll,
  onOpenKernelModal,
  onLogout,
  onNotify,
}) => {
  const [menuOpen, setMenuOpen] = useState(false);
  const [pwdModalOpen, setPwdModalOpen] = useState(false);
  const [oldPwd, setOldPwd] = useState('');
  const [newPwd, setNewPwd] = useState('');
  const [confirmPwd, setConfirmPwd] = useState('');

  const handleChangePwd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (newPwd !== confirmPwd) {
      onNotify('两次输入的新密码不一致', 'error');
      return;
    }
    try {
      await api.changePassword(oldPwd, newPwd);
      onNotify('密码修改成功，下次登录请使用新密码', 'success');
      setPwdModalOpen(false);
      setOldPwd('');
      setNewPwd('');
      setConfirmPwd('');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  return (
    <>
      <header className="app-drag h-[52px] shrink-0 flex items-center justify-between pl-4 pr-3 select-none">
        {/* Brand section */}
        <div className="flex items-center gap-2.5">
          <BrandLogo className="w-[28px] h-[28px] drop-shadow-[0_2px_4px_rgba(37,99,235,0.22)]" />
          <span className="text-[17px] font-bold tracking-tight text-[#1e293b]">智纹浏览器</span>
          <span className="px-2 py-[2px] text-[11px] font-medium rounded-full bg-white/75 text-[#2563eb] border border-[#cde0ff]/80 shadow-[0_1px_2px_rgba(37,99,235,0.06)] leading-tight">
            1.0.0
          </span>
        </div>

        {/* Right actions: Kernel pill, Refresh, User Account dropdown, Window controls */}
        <div className="app-no-drag flex items-center gap-1.5">
          <button
            onClick={onOpenKernelModal}
            title="C++ 指纹内核与本地配置"
            className={`flex items-center gap-1.5 h-[30px] px-3 rounded-full text-[12px] border backdrop-blur-sm transition ${
              kernel?.ready
                ? 'bg-white/80 border-white text-[#334155] shadow-[0_1px_4px_rgba(37,99,235,0.08)] hover:bg-white hover:text-[#2563eb]'
                : 'bg-amber-50/90 border-amber-200 text-amber-700 hover:bg-amber-50'
            }`}
          >
            <span
              className={`w-2 h-2 rounded-full ${
                kernel?.ready ? 'bg-emerald-500' : 'bg-amber-400 animate-pulse'
              }`}
            />
            <Cpu className="w-3.5 h-3.5 text-[#2563eb]" />
            <span className="font-medium">
              {kernel?.downloading
                ? `内核下载中 ${Math.round(kernel.downloadPercent)}%`
                : kernel?.ready
                ? `Chrome ${kernel.version} 就绪`
                : '未配置内核'}
            </span>
          </button>

          <button
            onClick={onRefreshAll}
            title="刷新数据"
            className="w-8 h-8 flex items-center justify-center rounded-full text-[#475569] hover:bg-white/80 hover:text-[#2563eb] transition"
          >
            <RefreshCw className="w-[15px] h-[15px]" />
          </button>

          {/* Logged-in User Account Dropdown (1:1 match to BitBrowser top-right) */}
          <div className="relative">
            <button
              onClick={() => setMenuOpen((v) => !v)}
              className="flex items-center gap-1.5 h-[30px] pl-2 pr-2.5 rounded-full bg-white/80 border border-white text-[#334155] text-[12px] shadow-[0_1px_4px_rgba(37,99,235,0.08)] hover:bg-white transition"
            >
              <span className="w-5 h-5 rounded-full bg-gradient-to-br from-[#2563eb] to-[#0ea5e9] text-white flex items-center justify-center">
                <UserIcon className="w-3 h-3" />
              </span>
              <span className="font-medium max-w-[90px] truncate">{user.username}</span>
              <span className="px-1.5 py-[1px] text-[10px] rounded-full bg-[#eff5ff] text-[#2563eb] border border-[#d6e4ff]">
                {ROLE_TAG[user.userType] || '成员'}
              </span>
              <ChevronDown className="w-3.5 h-3.5 text-[#64748b]" />
            </button>

            {menuOpen && (
              <>
                <div className="fixed inset-0 z-30" onClick={() => setMenuOpen(false)} />
                <div className="absolute right-0 mt-1.5 w-[180px] z-40 rounded-xl bg-white shadow-xl border border-[#e5ebf5] py-1.5 text-[12.5px]">
                  <div className="px-3.5 py-2 border-b border-[#f1f5f9]">
                    <div className="font-semibold text-[#1e293b] truncate">{user.name || user.username}</div>
                    <div className="text-[11px] text-[#64748b]">{user.roleName || ROLE_TAG[user.userType]}</div>
                  </div>
                  <button
                    onClick={() => {
                      setMenuOpen(false);
                      setPwdModalOpen(true);
                    }}
                    className="w-full px-3.5 py-2 text-left text-[#334155] hover:bg-[#f4f8ff] hover:text-[#2563eb] flex items-center gap-2"
                  >
                    <KeyRound className="w-3.5 h-3.5" />
                    <span>修改密码</span>
                  </button>
                  <button
                    onClick={() => {
                      setMenuOpen(false);
                      onLogout();
                    }}
                    className="w-full px-3.5 py-2 text-left text-red-600 hover:bg-red-50 flex items-center gap-2"
                  >
                    <LogOut className="w-3.5 h-3.5" />
                    <span>退出登录</span>
                  </button>
                </div>
              </>
            )}
          </div>

          <div className="w-[1px] h-3.5 bg-[#cbd8ee] mx-1" />

          <button
            onClick={() => window.bitElectron?.minimize()}
            title="最小化"
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-white/75 text-[#475569] transition"
          >
            <Minus className="w-4 h-4" />
          </button>
          <button
            onClick={() => window.bitElectron?.toggleMaximize()}
            title="最大化 / 还原"
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-white/75 text-[#475569] transition"
          >
            <Square className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => window.bitElectron?.close()}
            title="关闭"
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-red-500 hover:text-white text-[#475569] transition"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Change Password Modal */}
      {pwdModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <form onSubmit={handleChangePwd} className="w-[380px] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#f0f4fa]">
              <span className="font-semibold text-[14.5px]">修改登录密码</span>
              <button type="button" onClick={() => setPwdModalOpen(false)} className="text-[#64748b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3 text-[13px]">
              <div>
                <label className="block text-[12px] text-[#475569] mb-1">原密码</label>
                <input
                  required
                  type="password"
                  value={oldPwd}
                  onChange={(e) => setOldPwd(e.target.value)}
                  className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                />
              </div>
              <div>
                <label className="block text-[12px] text-[#475569] mb-1">新密码（至少 6 位）</label>
                <input
                  required
                  minLength={6}
                  type="password"
                  value={newPwd}
                  onChange={(e) => setNewPwd(e.target.value)}
                  className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                />
              </div>
              <div>
                <label className="block text-[12px] text-[#475569] mb-1">确认新密码</label>
                <input
                  required
                  minLength={6}
                  type="password"
                  value={confirmPwd}
                  onChange={(e) => setConfirmPwd(e.target.value)}
                  className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                />
              </div>
            </div>
            <div className="px-5 py-3 border-t border-[#f0f4fa] flex justify-end gap-2">
              <button type="button" onClick={() => setPwdModalOpen(false)} className="h-8 px-4 rounded-lg border border-[#d6dfee] text-[12.5px]">
                取消
              </button>
              <button type="submit" className="h-8 px-4 rounded-lg bg-[#2563eb] text-white text-[12.5px] font-medium">
                保存修改
              </button>
            </div>
          </form>
        </div>
      )}
    </>
  );
};
