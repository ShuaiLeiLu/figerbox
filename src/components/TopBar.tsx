import React, { useState } from 'react';
import {
  ChevronDown,
  Copy,
  KeyRound,
  LogOut,
  Minus,
  RefreshCw,
  ShieldCheck,
  Square,
  User as UserIcon,
  X,
} from 'lucide-react';
import { BrandLogo } from './BrandLogo';
import { api } from '../api';
import { Field, Menu, Modal } from './ui';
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
      <header className="app-drag h-[44px] shrink-0 flex items-center justify-between pl-5 pr-2 bg-black text-white text-fine select-none">
        {/* Brand section */}
        <div className="flex items-center gap-2.5">
          <BrandLogo className="w-[22px] h-[22px]" />
          <span className="text-caption font-semibold">智纹浏览器</span>
          <span className="text-on-dark-muted tnum">1.0.0</span>
        </div>

        {/* Right actions: Kernel status, Refresh, User Account dropdown, Window controls */}
        <div className="app-no-drag flex items-center gap-1">
          <button
            onClick={onOpenKernelModal}
            title="C++ 指纹内核与本地配置"
            className="flex items-center gap-2 h-8 px-3 rounded-sm text-white/80 hover:text-white hover:bg-white/10"
          >
            <span
              className={`w-[7px] h-[7px] rounded-full ${kernel?.ready ? 'bg-success-dark' : 'bg-warning-dark animate-pulse'
                }`}
            />
            <span className="tnum">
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
            className="w-8 h-8 flex items-center justify-center rounded-sm text-white/80 hover:text-white hover:bg-white/10"
          >
            <RefreshCw className="w-[14px] h-[14px]" />
          </button>

          {/* Logged-in User Account Dropdown */}
          <Menu
            title="账号菜单"
            width={188}
            className="flex items-center gap-2 h-8 px-3 rounded-sm text-white/80 hover:text-white hover:bg-white/10"
            items={[
              {
                heading: (
                  <span className="min-w-0">
                    <span className="block font-semibold truncate">{user.name || user.username}</span>
                    <span className="block text-fine text-ink-60">{user.roleName || ROLE_TAG[user.userType]}</span>
                  </span>
                ),
              },
              'divider',
              {
                label: (
                  <>
                    <ShieldCheck className="w-4 h-4 text-ink-60" />
                    <span>个人中心与安全</span>
                  </>
                ),
                onSelect: openSecurityModal,
              },
              {
                label: (
                  <>
                    <KeyRound className="w-4 h-4 text-ink-60" />
                    <span>修改密码</span>
                  </>
                ),
                onSelect: () => setPwdModalOpen(true),
              },
              {
                label: (
                  <>
                    <LogOut className="w-4 h-4" />
                    <span>退出登录</span>
                  </>
                ),
                danger: true,
                onSelect: onLogout,
              },
            ]}
          >
            <UserIcon className="w-[14px] h-[14px]" />
            <span className="max-w-[90px] truncate">{user.username}</span>
            <span className="text-on-dark-muted">{ROLE_TAG[user.userType] || '成员'}</span>
            <ChevronDown className="w-3 h-3" />
          </Menu>

          <div className="w-px h-4 bg-white/20 mx-1" />

          <button
            onClick={() => window.bitElectron?.minimize()}
            title="最小化"
            className="w-9 h-8 flex items-center justify-center rounded-sm text-white/80 hover:text-white hover:bg-white/10"
          >
            <Minus className="w-4 h-4" />
          </button>
          <button
            onClick={() => window.bitElectron?.toggleMaximize()}
            title="最大化 / 还原"
            className="w-9 h-8 flex items-center justify-center rounded-sm text-white/80 hover:text-white hover:bg-white/10"
          >
            <Square className="w-3 h-3" />
          </button>
          <button
            onClick={() => window.bitElectron?.close()}
            title="关闭"
            className="w-9 h-8 flex items-center justify-center rounded-sm text-white/80 hover:text-white hover:bg-danger"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Change Password Modal */}
      {pwdModalOpen && (
        <Modal
          title="修改登录密码"
          width={380}
          onClose={() => setPwdModalOpen(false)}
          onSubmit={handleChangePwd}
          bodyClassName="space-y-3"
          footer={<>
            <button type="button" onClick={() => setPwdModalOpen(false)} className="btn btn-pearl">
              取消
            </button>
            <button type="submit" className="btn btn-primary">
              保存修改
            </button>
          </>}
        >
          <Field label="原密码">
            <input
              required
              type="password"
              value={oldPwd}
              onChange={(e) => setOldPwd(e.target.value)}
              className="field w-full"
            />
          </Field>
          <Field label="新密码（至少 6 位）">
            <input
              required
              minLength={6}
              type="password"
              value={newPwd}
              onChange={(e) => setNewPwd(e.target.value)}
              className="field w-full"
            />
          </Field>
          <Field label="确认新密码">
            <input
              required
              minLength={6}
              type="password"
              value={confirmPwd}
              onChange={(e) => setConfirmPwd(e.target.value)}
              className="field w-full"
            />
          </Field>
        </Modal>
      )}

      {/* Personal Center & Security (2FA + Secondary Password Policies) */}
      {secModalOpen && (
        <Modal
          title="个人中心与安全验证"
          icon={<ShieldCheck className="w-5 h-5 text-primary" />}
          width={520}
          onClose={() => setSecModalOpen(false)}
          bodyClassName="space-y-4"
        >
          {/* Basic Profile */}
          <div className="grid grid-cols-2 gap-3">
            <Field label="姓名 / 昵称">
              <input
                value={secName}
                onChange={(e) => setSecName(e.target.value)}
                className="field w-full"
              />
            </Field>
            <Field label="绑定邮箱">
              <input
                value={secEmail}
                onChange={(e) => setSecEmail(e.target.value)}
                placeholder="选填"
                className="field w-full"
              />
            </Field>
          </div>

          {/* Sensitive Op Secondary Password Verification */}
          <div className="p-3.5 rounded-lg bg-pearl border border-hairline space-y-2.5">
            <div className="text-caption font-semibold text-ink">敏感操作二次密码保护</div>
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-caption text-ink-80">彻底删除窗口 / 清空回收站时校验登录密码</span>
              <input
                type="checkbox"
                checked={reqDelPwd}
                onChange={(e) => setReqDelPwd(e.target.checked)}
              />
            </label>
            <label className="flex items-center justify-between cursor-pointer">
              <span className="text-caption text-ink-80">转移或分享窗口给他人时校验登录密码</span>
              <input
                type="checkbox"
                checked={reqTransPwd}
                onChange={(e) => setReqTransPwd(e.target.checked)}
              />
            </label>
            <div className="pt-1 flex justify-end">
              <button
                type="button"
                onClick={handleSaveSecurity}
                className="btn btn-primary"
              >
                保存资料与策略
              </button>
            </div>
          </div>

          {/* 2FA TOTP Binding */}
          <div className="p-3.5 rounded-lg bg-pearl border border-hairline space-y-3">
            <div className="flex items-center justify-between">
              <div>
                <div className="text-caption font-semibold text-ink">登录双重验证（Google Authenticator / 2FA）</div>
                <div className="text-fine text-ink-60 mt-0.5">
                  开启后，每次登录需额外输入验证器中的 6 位动态验证码。
                </div>
              </div>
              <span
                className={`px-2 py-0.5 rounded-full text-fine font-semibold ${secInfo?.twoFactorEnabled
                  ? 'bg-success-soft text-success border border-hairline'
                  : 'bg-parchment text-ink-60'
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
                  className="btn btn-pearl"
                >
                  生成 2FA 密钥并绑定
                </button>
              ) : (
                <div className="space-y-2.5 p-3 rounded-sm bg-white border border-hairline">
                  <div className="text-fine text-ink-80">
                    1. 复制下方密钥至 Google Authenticator / 微软验证器（基于时间 TOTP）：
                  </div>
                  <div className="flex items-center gap-2">
                    <code className="flex-1 px-2.5 py-1.5 rounded-xs bg-parchment text-ink font-mono text-caption select-all">
                      {twofaSetupSecret}
                    </code>
                    <button
                      type="button"
                      onClick={() => {
                        navigator.clipboard?.writeText(twofaSetupSecret);
                        onNotify('2FA 密钥已复制', 'success');
                      }}
                      className="btn btn-pearl"
                    >
                      <Copy className="w-3.5 h-3.5" /> 复制
                    </button>
                  </div>
                  <div className="text-fine text-ink-80">2. 输入验证器生成的 6 位动态码以激活：</div>
                  <div className="flex items-center gap-2">
                    <input
                      maxLength={6}
                      value={twofaCode}
                      onChange={(e) => setTwofaCode(e.target.value.replace(/\D/g, ''))}
                      placeholder="6 位数字"
                      className="field w-36 font-mono"
                    />
                    <button
                      type="button"
                      onClick={handleEnable2fa}
                      className="btn btn-primary"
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
                  className="field flex-1"
                />
                <button
                  type="button"
                  onClick={handleDisable2fa}
                  className="btn btn-danger"
                >
                  关闭 2FA
                </button>
              </div>
            )}
          </div>
        </Modal>
      )}
    </>
  );
};
