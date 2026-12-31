import { desktopHost, isMyGoDesktop } from '../desktopHost';
import React, { useState } from 'react';
import {
  ChevronDown,
  Copy,
  Download,
  KeyRound,
  LogOut,
  MessageSquarePlus,
  Minus,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Users,
  Square,
  X,
} from 'lucide-react';
import { BrandLogo } from './BrandLogo';
import { api } from '../api';
import { Field, Menu, Modal, Switch } from './ui';
import type { AppUpdateStatus, KernelStatus, UserAccount, UserSecurityInfo } from '../types';

interface TopBarProps {
  user: UserAccount;
  kernel: KernelStatus | null;
  appVersion?: string;
  updateStatus?: AppUpdateStatus | null;
  onRefreshAll: () => void;
  onOpenKernelModal: () => void;
  onOpenUpdateModal: () => void;
  onOpenFeedback: () => void;
  onToggleAiAgent?: () => void;
  aiAgentOpen?: boolean;
  onSwitchAccount: () => void;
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
  appVersion,
  updateStatus,
  onRefreshAll,
  onOpenKernelModal,
  onOpenUpdateModal,
  onOpenFeedback,
  onToggleAiAgent,
  aiAgentOpen,
  onSwitchAccount,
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

  const avatarLetter = (user.name || user.username || 'U').trim().charAt(0).toUpperCase();

  return (
    <>
      <header className="app-drag h-[46px] shrink-0 flex items-center justify-between pl-4 pr-2 bg-parchment/95 backdrop-blur-xl text-ink border-b border-black/[0.06] text-fine select-none">
        {/* Brand section */}
        <div className="flex items-center gap-2.5">
          <BrandLogo className="w-[22px] h-[22px]" />
          <span className="text-caption font-semibold text-ink tracking-[-0.01em]">智纹浏览器</span>
          {isMyGoDesktop ? (
            <button
              type="button"
              onClick={onOpenUpdateModal}
              title="查看客户端版本与检查更新"
              className="app-no-drag inline-flex items-center gap-1.5 px-1.5 py-0.5 rounded-xs bg-black/[0.05] hover:bg-black/[0.1] text-micro text-ink-80 tnum"
            >
              <span>v{appVersion || '1.0.0'}</span>
              {updateStatus && ['available', 'ready', 'deferred'].includes(updateStatus.state) && (
                <span className="w-1.5 h-1.5 rounded-full bg-primary" title={`发现新版本 v${updateStatus.availableVersion}`} />
              )}
            </button>
          ) : (
            <span className="px-1.5 py-0.5 rounded-xs bg-black/[0.05] text-micro text-ink-60 tnum">
              {appVersion || '1.0.0'}
            </span>
          )}
        </div>

        {/* Right actions: Kernel status, Refresh, User Account dropdown, Window controls */}
        <div className="app-no-drag flex items-center gap-1.5">
          <button
            onClick={onOpenKernelModal}
            title="C++ 指纹内核与本地配置"
            className="flex items-center gap-2 h-7 px-2.5 rounded-full bg-canvas border border-black/[0.07] shadow-xs text-ink-80 hover:text-ink hover:border-black/[0.14]"
          >
            <span
              className={`w-[7px] h-[7px] rounded-full ${
                kernel?.ready ? 'bg-success-dark' : 'bg-warning-dark animate-pulse'
              }`}
            />
            <span className="tnum text-fine">
              {kernel?.downloading
                ? `下载 Chrome ${kernel.downloadingMajor || ''} ${Math.round(kernel.downloadPercent)}%`
                : kernel?.ready
                  ? kernel.installedCount && kernel.installedCount > 1
                    ? `Chrome ${kernel.installedVersions?.slice(0, 2).join('/')} 等 ${kernel.installedCount} 个内核`
                    : `Chrome ${kernel.version} 就绪`
                  : '未配置内核'}
            </span>
          </button>

          {onToggleAiAgent && (
            <button
              type="button"
              onClick={onToggleAiAgent}
              title="打开内置 AI 控窗助手（Side Agent）"
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-full border text-fine transition-colors ${
                aiAgentOpen
                  ? 'bg-primary text-white border-primary shadow-xs'
                  : 'bg-canvas border-black/[0.07] text-ink-80 hover:text-primary hover:border-primary/40 shadow-xs'
              }`}
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>AI 助手</span>
            </button>
          )}

          <button
            onClick={onOpenFeedback}
            title="需求与问题反馈"
            aria-label="需求与问题反馈"
            className="w-7 h-7 flex items-center justify-center rounded-full text-ink-60 hover:text-primary hover:bg-primary-soft"
          >
            <MessageSquarePlus className="w-[15px] h-[15px]" />
          </button>

          <button
            onClick={onRefreshAll}
            title="刷新数据"
            aria-label="刷新数据"
            className="w-7 h-7 flex items-center justify-center rounded-full text-ink-60 hover:text-ink hover:bg-black/[0.06]"
          >
            <RefreshCw className="w-[14px] h-[14px]" />
          </button>

          {/* Logged-in User Account Dropdown */}
          <Menu
            title="账号菜单"
            width={196}
            className="flex items-center gap-2 h-7 pl-1.5 pr-2.5 rounded-full bg-canvas border border-black/[0.07] shadow-xs text-ink hover:border-black/[0.14]"
            items={[
              {
                heading: (
                  <span className="min-w-0">
                    <span className="block font-semibold truncate text-ink">{user.name || user.username}</span>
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
              ...(isMyGoDesktop
                ? [
                    {
                      label: (
                        <>
                          <Download className="w-4 h-4 text-ink-60" />
                          <span>检查客户端更新</span>
                        </>
                      ),
                      onSelect: onOpenUpdateModal,
                    },
                  ]
                : []),
              {
                label: <><Users className="w-4 h-4 text-ink-60" /><span>切换账号</span></>,
                onSelect: onSwitchAccount,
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
            <span className="w-[20px] h-[20px] rounded-full bg-primary-soft text-primary text-micro font-semibold flex items-center justify-center shrink-0">
              {avatarLetter}
            </span>
            <span className="max-w-[92px] truncate text-fine font-semibold text-ink">{user.username}</span>
            <span className="text-micro text-ink-60">{ROLE_TAG[user.userType] || '成员'}</span>
            <ChevronDown className="w-3 h-3 text-ink-48" />
          </Menu>

          <div className="w-px h-4 bg-black/[0.08] mx-1" />

          <button
            onClick={() => desktopHost?.minimize()}
            title="最小化"
            aria-label="最小化"
            className="w-8 h-7 flex items-center justify-center rounded-xs text-ink-60 hover:text-ink hover:bg-black/[0.06]"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => desktopHost?.toggleMaximize()}
            title="最大化 / 还原"
            aria-label="最大化或还原"
            className="w-8 h-7 flex items-center justify-center rounded-xs text-ink-60 hover:text-ink hover:bg-black/[0.06]"
          >
            <Square className="w-3 h-3" />
          </button>
          <button
            onClick={() => desktopHost?.close()}
            title="关闭"
            aria-label="关闭"
            className="w-8 h-7 flex items-center justify-center rounded-xs text-ink-60 hover:text-white hover:bg-danger"
          >
            <X className="w-3.5 h-3.5" />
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
          <div className="panel space-y-2.5">
            <div className="text-caption font-semibold text-ink">敏感操作二次密码保护</div>
            <div className="flex items-center justify-between gap-3">
              <span className="text-caption text-ink-80">彻底删除窗口 / 清空回收站时校验登录密码</span>
              <Switch
                checked={reqDelPwd}
                onChange={setReqDelPwd}
                label="彻底删除窗口或清空回收站时校验登录密码"
              />
            </div>
            <div className="flex items-center justify-between gap-3">
              <span className="text-caption text-ink-80">转移或分享窗口给他人时校验登录密码</span>
              <Switch
                checked={reqTransPwd}
                onChange={setReqTransPwd}
                label="转移或分享窗口给他人时校验登录密码"
              />
            </div>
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
          <div className="panel space-y-3">
            <div className="flex items-center justify-between gap-2">
              <div>
                <div className="text-caption font-semibold text-ink">登录双重验证（Google Authenticator / 2FA）</div>
                <div className="text-fine text-ink-60 mt-0.5">
                  开启后，每次登录需额外输入验证器中的 6 位动态验证码。
                </div>
              </div>
              <span className={`tag ${secInfo?.twoFactorEnabled ? 'tag-success' : ''}`}>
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
