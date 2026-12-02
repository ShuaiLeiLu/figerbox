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
  ShieldCheck,
  Copy,
  User as UserIcon,
} from 'lucide-react';
import { BrandLogo } from './BrandLogo';
import { api } from '../api';
import type { KernelStatus, UserAccount, UserSecurityInfo } from '../types';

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

  // Personal Center & 2FA Security Modal
  const [secModalOpen, setSecModalOpen] = useState(false);
  const [secInfo, setSecInfo] = useState<UserSecurityInfo | null>(null);
  const [secName, setSecName] = useState('');
  const [secEmail, setSecEmail] = useState('');
  const [reqDelPwd, setReqDelPwd] = useState(false);
  const [reqTransPwd, setReqTransPwd] = useState(false);
  const [twofaSetupSecret, setTwofaSetupSecret] = useState('');
  const [twofaCode, setTwofaCode] = useState('');
  const [disable2faPwd, setDisable2faPwd] = useState('');

  const openSecurityModal = async () => {
    setMenuOpen(false);
    setSecModalOpen(true);
    setTwofaSetupSecret('');
    setTwofaCode('');
    setDisable2faPwd('');
    try {
      const info = await api.getSecurity();
      setSecInfo(info);
      setSecName(info.name || '');
      setSecEmail(info.email || '');
      setReqDelPwd(Boolean(info.requireDeletePwd));
      setReqTransPwd(Boolean(info.requireTransferPwd));
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleSaveSecurity = async () => {
    try {
      await api.updateSecurity({
        name: secName.trim(),
        email: secEmail.trim(),
        requireDeletePwd: reqDelPwd,
        requireTransferPwd: reqTransPwd,
      });
      onNotify('个人资料与安全验证策略已保存', 'success');
      const info = await api.getSecurity();
      setSecInfo(info);
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleStart2fa = async () => {
    try {
      const res = await api.setup2fa();
      setTwofaSetupSecret(res.secret);
      setTwofaCode('');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleEnable2fa = async () => {
    if (!twofaSetupSecret || twofaCode.trim().length < 6) {
      onNotify('请先在验证器中添加密钥并输入 6 位动态码', 'error');
      return;
    }
    try {
      await api.enable2fa(twofaSetupSecret, twofaCode.trim());
      onNotify('登录双重验证 (2FA) 已开启', 'success');
      setTwofaSetupSecret('');
      setTwofaCode('');
      setSecInfo(await api.getSecurity());
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleDisable2fa = async () => {
    if (!disable2faPwd) {
      onNotify('请输入当前登录密码以关闭 2FA', 'error');
      return;
    }
    try {
      await api.disable2fa(disable2faPwd);
      onNotify('已关闭登录双重验证 (2FA)', 'success');
      setDisable2faPwd('');
      setSecInfo(await api.getSecurity());
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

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
                    onClick={openSecurityModal}
                    className="w-full px-3.5 py-2 text-left text-[#334155] hover:bg-[#f4f8ff] hover:text-[#2563eb] flex items-center gap-2"
                  >
                    <ShieldCheck className="w-3.5 h-3.5" />
                    <span>个人中心与安全</span>
                  </button>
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

      {/* Personal Center & Security (2FA + Secondary Password Policies) */}
      {secModalOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[520px] max-w-[94vw] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
            <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#f0f4fa]">
              <span className="font-semibold text-[14.5px] flex items-center gap-2">
                <ShieldCheck className="w-4 h-4 text-[#2563eb]" />
                个人中心与安全验证
              </span>
              <button type="button" onClick={() => setSecModalOpen(false)} className="text-[#64748b] hover:text-[#1e293b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-4 text-[13px] max-h-[75vh] overflow-y-auto">
              {/* Basic Profile */}
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">姓名 / 昵称</label>
                  <input
                    value={secName}
                    onChange={(e) => setSecName(e.target.value)}
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">绑定邮箱</label>
                  <input
                    value={secEmail}
                    onChange={(e) => setSecEmail(e.target.value)}
                    placeholder="选填"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
              </div>

              {/* Sensitive Op Secondary Password Verification */}
              <div className="p-3.5 rounded-xl bg-[#f8fafd] border border-[#e6eef9] space-y-2.5">
                <div className="text-[12.5px] font-semibold text-[#1e293b]">敏感操作二次密码保护</div>
                <label className="flex items-center justify-between cursor-pointer">
                  <span className="text-[12.5px] text-[#475569]">彻底删除窗口 / 清空回收站时校验登录密码</span>
                  <input
                    type="checkbox"
                    checked={reqDelPwd}
                    onChange={(e) => setReqDelPwd(e.target.checked)}
                    className="accent-[#2563eb]"
                  />
                </label>
                <label className="flex items-center justify-between cursor-pointer">
                  <span className="text-[12.5px] text-[#475569]">转移或分享窗口给他人时校验登录密码</span>
                  <input
                    type="checkbox"
                    checked={reqTransPwd}
                    onChange={(e) => setReqTransPwd(e.target.checked)}
                    className="accent-[#2563eb]"
                  />
                </label>
                <div className="pt-1 flex justify-end">
                  <button
                    type="button"
                    onClick={handleSaveSecurity}
                    className="h-8 px-4 rounded-lg bg-[#2563eb] text-white text-[12px] font-medium hover:bg-[#1d4ed8]"
                  >
                    保存资料与策略
                  </button>
                </div>
              </div>

              {/* 2FA TOTP Binding */}
              <div className="p-3.5 rounded-xl bg-[#f8fafd] border border-[#e6eef9] space-y-3">
                <div className="flex items-center justify-between">
                  <div>
                    <div className="text-[12.5px] font-semibold text-[#1e293b]">登录双重验证（Google Authenticator / 2FA）</div>
                    <div className="text-[11.5px] text-[#64748b] mt-0.5">
                      开启后，每次登录需额外输入验证器中的 6 位动态验证码。
                    </div>
                  </div>
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] font-medium ${
                      secInfo?.twoFactorEnabled
                        ? 'bg-emerald-50 text-emerald-700 border border-emerald-200'
                        : 'bg-slate-100 text-slate-600'
                    }`}
                  >
                    {secInfo?.twoFactorEnabled ? '已开启' : '未开启'}
                  </span>
                </div>

                {!secInfo?.twoFactorEnabled ? (
                  !twofaSetupSecret ? (
                    <button
                      type="button"
                      onClick={handleStart2fa}
                      className="h-8 px-3.5 rounded-lg bg-white border border-[#cddaf0] text-[#2563eb] text-[12px] font-medium hover:bg-[#eff6ff]"
                    >
                      生成 2FA 密钥并绑定
                    </button>
                  ) : (
                    <div className="space-y-2.5 p-3 rounded-lg bg-white border border-[#dbe6f6]">
                      <div className="text-[12px] text-[#475569]">
                        1. 复制下方密钥至 Google Authenticator / 微软验证器（基于时间 TOTP）：
                      </div>
                      <div className="flex items-center gap-2">
                        <code className="flex-1 px-2.5 py-1.5 rounded bg-[#f1f5fb] text-[#1e293b] font-mono text-[12.5px] select-all">
                          {twofaSetupSecret}
                        </code>
                        <button
                          type="button"
                          onClick={() => {
                            navigator.clipboard?.writeText(twofaSetupSecret);
                            onNotify('2FA 密钥已复制', 'success');
                          }}
                          className="h-8 px-2.5 rounded border border-[#d6dfee] text-[12px] flex items-center gap-1 hover:bg-[#f8fafc]"
                        >
                          <Copy className="w-3.5 h-3.5" /> 复制
                        </button>
                      </div>
                      <div className="text-[12px] text-[#475569]">2. 输入验证器生成的 6 位动态码以激活：</div>
                      <div className="flex items-center gap-2">
                        <input
                          maxLength={6}
                          value={twofaCode}
                          onChange={(e) => setTwofaCode(e.target.value.replace(/\D/g, ''))}
                          placeholder="6 位数字"
                          className="w-36 h-8 px-3 rounded-lg border border-[#d6dfee] font-mono tracking-widest"
                        />
                        <button
                          type="button"
                          onClick={handleEnable2fa}
                          className="h-8 px-4 rounded-lg bg-[#2563eb] text-white text-[12px] font-medium hover:bg-[#1d4ed8]"
                        >
                          确认开启 2FA
                        </button>
                      </div>
                    </div>
                  )
                ) : (
                  <div className="flex items-center gap-2 pt-1">
                    <input
                      type="password"
                      value={disable2faPwd}
                      onChange={(e) => setDisable2faPwd(e.target.value)}
                      placeholder="输入登录密码以关闭 2FA"
                      className="flex-1 h-8 px-3 rounded-lg border border-[#d6dfee] bg-white text-[12.5px]"
                    />
                    <button
                      type="button"
                      onClick={handleDisable2fa}
                      className="h-8 px-3.5 rounded-lg border border-red-200 bg-red-50 text-red-600 text-[12px] font-medium hover:bg-red-100"
                    >
                      关闭 2FA
                    </button>
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      )}
    </>
  );
};
