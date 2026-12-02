import React, { useEffect, useState } from 'react';
import {
  ShieldCheck,
  Users,
  Layers,
  Lock,
  User,
  Server,
  Minus,
  Square,
  X,
  Eye,
  EyeOff,
  CheckCircle2,
  AlertCircle,
  Loader2,
} from 'lucide-react';
import { BrandLogo } from '../components/BrandLogo';
import { api, getBackendUrl, setAuthToken, setBackendUrl } from '../api';
import type { UserAccount } from '../types';

interface LoginPageProps {
  onSuccess: (user: UserAccount) => void;
}

const REMEMBER_KEY = 'fingerbox_remember_creds';

export const LoginPage: React.FC<LoginPageProps> = ({ onSuccess }) => {
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPwd, setConfirmPwd] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [remember, setRemember] = useState(true);
  const [showPwd, setShowPwd] = useState(false);

  const [showServerCfg, setShowServerCfg] = useState(false);
  const [serverUrl, setServerUrl] = useState(getBackendUrl());
  const [serverOk, setServerOk] = useState<boolean | null>(null);

  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    try {
      const saved = localStorage.getItem(REMEMBER_KEY);
      if (saved) {
        const parsed = JSON.parse(saved);
        if (parsed.username) setUsername(parsed.username);
        if (parsed.password) setPassword(parsed.password);
        setRemember(true);
      } else {
        setUsername('admin');
      }
    } catch {}
    checkServer(getBackendUrl());
  }, []);

  const checkServer = async (urlToTest: string) => {
    setServerOk(null);
    await setBackendUrl(urlToTest);
    try {
      const h = await api.health();
      setServerOk(h && h.service === 'bitbrowser-lite-rust');
    } catch {
      setServerOk(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    if (!username.trim() || !password) {
      setError('请输入用户名和密码');
      return;
    }
    if (mode === 'register') {
      if (password.length < 6) {
        setError('登录密码至少 6 位');
        return;
      }
      if (password !== confirmPwd) {
        setError('两次输入的密码不一致');
        return;
      }
    }

    setLoading(true);
    try {
      await setBackendUrl(serverUrl);
      const res =
        mode === 'login'
          ? await api.login(username.trim(), password)
          : await api.register(username.trim(), password, displayName.trim());

      await setAuthToken(res.token);
      if (remember && mode === 'login') {
        localStorage.setItem(REMEMBER_KEY, JSON.stringify({ username: username.trim(), password }));
      } else if (!remember) {
        localStorage.removeItem(REMEMBER_KEY);
      }
      onSuccess(res.user);
    } catch (err: unknown) {
      setError(String((err as Error).message || err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="w-full h-full flex flex-col app-shell-bg select-none overflow-hidden">
      {/* Frameless Window Drag Header */}
      <header className="app-drag h-[46px] shrink-0 flex items-center justify-between px-4">
        <div className="flex items-center gap-2">
          <BrandLogo className="w-[24px] h-[24px]" />
          <span className="text-[15px] font-bold text-[#1e293b]">智纹浏览器</span>
          <span className="px-1.5 py-[1px] text-[10.5px] font-medium rounded-full bg-white/80 text-[#2563eb] border border-[#cde0ff]">
            1.0.0
          </span>
        </div>
        <div className="app-no-drag flex items-center gap-1">
          <button
            onClick={() => window.bitElectron?.minimize()}
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-white/75 text-[#475569] transition"
          >
            <Minus className="w-4 h-4" />
          </button>
          <button
            onClick={() => window.bitElectron?.toggleMaximize()}
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-white/75 text-[#475569] transition"
          >
            <Square className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => window.bitElectron?.close()}
            className="w-8 h-8 flex items-center justify-center rounded-lg hover:bg-red-500 hover:text-white text-[#475569] transition"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </header>

      {/* Main Centered Split Auth Card */}
      <div className="flex-1 flex items-center justify-center p-6">
        <div className="w-[860px] max-w-[94vw] min-h-[520px] rounded-[20px] bg-white shadow-[0_20px_60px_rgba(30,64,175,0.12)] border border-white/90 overflow-hidden flex">
          {/* Left Brand Showcase (matching BitBrowser login carousel aesthetic) */}
          <div className="w-[44%] shrink-0 bg-gradient-to-br from-[#0ea5e9] via-[#2563eb] to-[#1e3a8a] text-white p-9 flex flex-col justify-between relative overflow-hidden">
            <div className="absolute -right-16 -top-16 w-56 h-56 rounded-full bg-white/10 blur-2xl" />
            <div className="absolute -left-16 -bottom-16 w-64 h-64 rounded-full bg-sky-300/15 blur-2xl" />

            <div className="relative z-10">
              <div className="flex items-center gap-3 mb-6">
                <div className="w-11 h-11 rounded-2xl bg-white/15 backdrop-blur-md flex items-center justify-center border border-white/25">
                  <BrandLogo className="w-7 h-7" />
                </div>
                <div>
                  <div className="text-[20px] font-bold tracking-tight">智纹浏览器</div>
                  <div className="text-[11.5px] text-sky-100/90">FingerBox Team Edition</div>
                </div>
              </div>
              <h2 className="text-[22px] font-bold leading-snug mb-2">
                独立指纹防关联
                <br />
                高效团队权限协作
              </h2>
              <p className="text-[12.5px] text-sky-100/85 leading-relaxed">
                基于 C++ 内核底层指纹引擎与 Docker 独立服务端，安全隔离每一个账号环境与团队成员权限。
              </p>
            </div>

            <div className="relative z-10 space-y-3.5 text-[12.5px]">
              <div className="flex items-center gap-3 bg-white/10 backdrop-blur-sm rounded-xl px-3.5 py-2.5 border border-white/15">
                <ShieldCheck className="w-5 h-5 text-sky-200 shrink-0" />
                <div>
                  <div className="font-semibold">C++ 底层指纹隔离</div>
                  <div className="text-[11px] text-sky-100/80">Canvas / WebGL / Audio / 时区 / WebRTC 原生伪装</div>
                </div>
              </div>
              <div className="flex items-center gap-3 bg-white/10 backdrop-blur-sm rounded-xl px-3.5 py-2.5 border border-white/15">
                <Users className="w-5 h-5 text-sky-200 shrink-0" />
                <div>
                  <div className="font-semibold">多级角色与员工权限</div>
                  <div className="text-[11px] text-sky-100/80">主账号 / 管理员 / 经理 / 成员 细粒度 RBAC 管控</div>
                </div>
              </div>
              <div className="flex items-center gap-3 bg-white/10 backdrop-blur-sm rounded-xl px-3.5 py-2.5 border border-white/15">
                <Layers className="w-5 h-5 text-sky-200 shrink-0" />
                <div>
                  <div className="font-semibold">窗口分享与归属转移</div>
                  <div className="text-[11px] text-sky-100/80">授权分组协同作业，一键分享或转移账号环境</div>
                </div>
              </div>
            </div>
          </div>

          {/* Right Auth Form */}
          <div className="flex-1 p-9 flex flex-col justify-between bg-white">
            <div>
              <div className="flex items-center justify-between mb-6">
                <div>
                  <h1 className="text-[22px] font-bold text-[#1e293b]">
                    {mode === 'login' ? 'Hi，欢迎登录' : 'Hi，欢迎注册'}
                  </h1>
                  <p className="text-[12.5px] text-[#64748b] mt-1">
                    {mode === 'login'
                      ? '使用主账号或团队员工账号登录工作台'
                      : '注册新主账号并自动创建独立团队空间'}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => setShowServerCfg((v) => !v)}
                  title="服务端地址配置"
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[11.5px] border transition ${
                    serverOk === true
                      ? 'bg-emerald-50 border-emerald-200 text-emerald-700'
                      : serverOk === false
                      ? 'bg-red-50 border-red-200 text-red-600'
                      : 'bg-[#f8fafd] border-[#e2e8f5] text-[#64748b]'
                  }`}
                >
                  <Server className="w-3.5 h-3.5" />
                  <span>{serverOk === true ? '服务在线' : serverOk === false ? '未连接' : '检测中'}</span>
                </button>
              </div>

              {showServerCfg && (
                <div className="mb-4 p-3 rounded-xl bg-[#f8fafd] border border-[#e3eaf5] space-y-2">
                  <div className="text-[11.5px] font-medium text-[#475569]">Docker 服务端地址</div>
                  <div className="flex items-center gap-2">
                    <input
                      value={serverUrl}
                      onChange={(e) => setServerUrl(e.target.value)}
                      placeholder="http://127.0.0.1:54545"
                      className="flex-1 h-[32px] px-2.5 rounded-md border border-[#d6dfee] bg-white font-mono text-[12px]"
                    />
                    <button
                      type="button"
                      onClick={() => checkServer(serverUrl)}
                      className="h-[32px] px-3 rounded-md bg-[#2563eb] text-white text-[12px] hover:bg-[#1d4ed8]"
                    >
                      测试连接
                    </button>
                  </div>
                </div>
              )}

              <form onSubmit={handleSubmit} className="space-y-4">
                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">用户名</label>
                  <div className="relative">
                    <User className="w-4 h-4 text-[#94a3b8] absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                      placeholder={mode === 'login' ? '请输入用户名' : '请输入用户名（3~30位字母/数字/下划线）'}
                      className="w-full h-[40px] pl-9 pr-3 rounded-[10px] border border-[#dce4f2] bg-[#f9fbff] focus:bg-white text-[13px] focus:outline-none focus:border-[#2563eb] focus:ring-2 focus:ring-[#2563eb]/15 transition"
                    />
                  </div>
                </div>

                {mode === 'register' && (
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">姓名 / 昵称</label>
                    <input
                      value={displayName}
                      onChange={(e) => setDisplayName(e.target.value)}
                      placeholder="选填，默认使用用户名"
                      className="w-full h-[40px] px-3 rounded-[10px] border border-[#dce4f2] bg-[#f9fbff] focus:bg-white text-[13px] focus:outline-none focus:border-[#2563eb]"
                    />
                  </div>
                )}

                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">登录密码</label>
                  <div className="relative">
                    <Lock className="w-4 h-4 text-[#94a3b8] absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      type={showPwd ? 'text' : 'password'}
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder="请输入登录密码"
                      className="w-full h-[40px] pl-9 pr-9 rounded-[10px] border border-[#dce4f2] bg-[#f9fbff] focus:bg-white text-[13px] focus:outline-none focus:border-[#2563eb] focus:ring-2 focus:ring-[#2563eb]/15 transition"
                    />
                    <button
                      type="button"
                      onClick={() => setShowPwd((v) => !v)}
                      className="absolute right-3 top-1/2 -translate-y-1/2 text-[#94a3b8] hover:text-[#475569]"
                    >
                      {showPwd ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
                    </button>
                  </div>
                </div>

                {mode === 'register' && (
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">确认密码</label>
                    <input
                      type={showPwd ? 'text' : 'password'}
                      value={confirmPwd}
                      onChange={(e) => setConfirmPwd(e.target.value)}
                      placeholder="请再次输入登录密码"
                      className="w-full h-[40px] px-3 rounded-[10px] border border-[#dce4f2] bg-[#f9fbff] focus:bg-white text-[13px] focus:outline-none focus:border-[#2563eb]"
                    />
                  </div>
                )}

                {mode === 'login' && (
                  <div className="flex items-center justify-between text-[12.5px]">
                    <label className="inline-flex items-center gap-1.5 text-[#475569] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={remember}
                        onChange={(e) => setRemember(e.target.checked)}
                        className="rounded accent-[#2563eb]"
                      />
                      <span>记住密码</span>
                    </label>
                    <span className="text-[11.5px] text-[#94a3b8]">初始主账号：admin / admin123</span>
                  </div>
                )}

                {error && (
                  <div className="flex items-center gap-2 px-3 py-2 rounded-lg bg-red-50 border border-red-200 text-red-600 text-[12px]">
                    <AlertCircle className="w-4 h-4 shrink-0" />
                    <span>{error}</span>
                  </div>
                )}

                <button
                  type="submit"
                  disabled={loading}
                  className="w-full h-[42px] rounded-[10px] bg-gradient-to-r from-[#2563eb] to-[#1d4ed8] text-white text-[14px] font-semibold hover:from-[#1d56d8] hover:to-[#1e40af] shadow-[0_6px_18px_rgba(37,99,235,0.32)] disabled:opacity-60 flex items-center justify-center gap-2 transition"
                >
                  {loading && <Loader2 className="w-4 h-4 animate-spin" />}
                  <span>{mode === 'login' ? (loading ? '正在登录...' : '登录') : loading ? '正在注册...' : '注册并进入'}</span>
                </button>
              </form>
            </div>

            <div className="pt-4 border-t border-[#f1f5f9] flex items-center justify-between text-[12.5px] text-[#64748b]">
              <span>
                {mode === 'login' ? '还没有团队账号？' : '已有账号？'}
                <button
                  type="button"
                  onClick={() => {
                    setMode(mode === 'login' ? 'register' : 'login');
                    setError('');
                  }}
                  className="ml-1 text-[#2563eb] font-medium hover:underline"
                >
                  {mode === 'login' ? '去注册主账号' : '返回登录'}
                </button>
              </span>
              {serverOk && (
                <span className="inline-flex items-center gap-1 text-[11.5px] text-emerald-600">
                  <CheckCircle2 className="w-3.5 h-3.5" />
                  Docker 服务端就绪
                </span>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
