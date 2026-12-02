import React, { useEffect, useState } from 'react';
import {
  ShieldCheck,
  Users,
  Globe,
  Lock,
  User,
  Minus,
  Square,
  X,
  Eye,
  EyeOff,
  AlertCircle,
  Loader2,
  Fingerprint,
} from 'lucide-react';
import { BrandLogo } from '../components/BrandLogo';
import { api, setAuthToken } from '../api';
import type { UserAccount } from '../types';

interface LoginPageProps {
  onSuccess: (user: UserAccount) => void;
}

const REMEMBER_KEY = 'fingerbox_remember_creds';

const SLIDES = [
  {
    icon: Fingerprint,
    title: '独立指纹 · 物理防关联',
    subtitle: '内核级 Canvas / WebGL / Audio / 时区 / WebRTC 拟真隔离，每个窗口都是独立真实设备。',
    tags: ['内核级指纹', '缓存独立隔离', '零注入特征'],
  },
  {
    icon: Users,
    title: '团队协作 · 细粒度权限',
    subtitle: '支持主账号、管理员、经理与成员多级身份体系，角色权限与分组授权灵活掌控。',
    tags: ['多级角色管理', '分组授权可见', '一键分享转移'],
  },
  {
    icon: Globe,
    title: '全球代理 · 多开高效编排',
    subtitle: '兼容 HTTP / HTTPS / SOCKS5 / SSH 代理池与一键宫格平铺，轻松管理批量多账号矩阵。',
    tags: ['多协议代理池', '出口归属检测', '自适应宫格排列'],
  },
];

export const LoginPage: React.FC<LoginPageProps> = ({ onSuccess }) => {
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [slideIdx, setSlideIdx] = useState(0);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPwd, setConfirmPwd] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [remember, setRemember] = useState(true);
  const [showPwd, setShowPwd] = useState(false);
  const [require2fa, setRequire2fa] = useState(false);
  const [totpCode, setTotpCode] = useState('');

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
      }
    } catch {}
  }, []);

  useEffect(() => {
    const timer = setInterval(() => {
      setSlideIdx((i) => (i + 1) % SLIDES.length);
    }, 5200);
    return () => clearInterval(timer);
  }, []);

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
      const res =
        mode === 'login'
          ? await api.login(username.trim(), password, require2fa ? totpCode.trim() : undefined)
          : await api.register(username.trim(), password, displayName.trim());

      if (mode === 'login' && 'require2fa' in res && res.require2fa) {
        setRequire2fa(true);
        setLoading(false);
        return;
      }

      if (!res.token || !res.user) {
        throw new Error('登录返回数据异常');
      }

      await setAuthToken(res.token);
      if (remember && mode === 'login') {
        localStorage.setItem(REMEMBER_KEY, JSON.stringify({ username: username.trim(), password }));
      } else if (!remember) {
        localStorage.removeItem(REMEMBER_KEY);
      }
      onSuccess(res.user);
    } catch (err: unknown) {
      const msg = String((err as Error).message || err);
      setError(msg.includes('Failed to fetch') ? '无法连接到服务，请检查网络后重试' : msg);
    } finally {
      setLoading(false);
    }
  };

  const activeSlide = SLIDES[slideIdx];
  const SlideIcon = activeSlide.icon;

  return (
    <div className="w-full h-full flex flex-col app-shell-bg select-none overflow-hidden">
      {/* Minimal Frameless Drag Bar */}
      <header className="app-drag h-[44px] shrink-0 flex items-center justify-between px-4">
        <div className="flex items-center gap-2 opacity-90">
          <BrandLogo className="w-[22px] h-[22px]" />
          <span className="text-[14px] font-semibold text-[#1e293b]">智纹浏览器</span>
        </div>
        <div className="app-no-drag flex items-center gap-1">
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

      {/* Main Centered Split Auth Card */}
      <div className="flex-1 flex items-center justify-center px-6 pb-6">
        <div className="w-[880px] max-w-[94vw] h-[548px] rounded-[22px] bg-white shadow-[0_24px_64px_rgba(30,64,175,0.13)] border border-white/95 overflow-hidden flex">
          {/* Left Visual Brand Showcase + Interactive Carousel */}
          <div className="w-[45%] shrink-0 bg-gradient-to-br from-[#0ea5e9] via-[#2563eb] to-[#1e3a8a] text-white p-10 flex flex-col justify-between relative overflow-hidden">
            {/* Soft geometric glows */}
            <div className="absolute -right-20 -top-20 w-64 h-64 rounded-full bg-sky-300/20 blur-3xl pointer-events-none" />
            <div className="absolute -left-20 bottom-6 w-72 h-72 rounded-full bg-indigo-400/20 blur-3xl pointer-events-none" />
            <div className="absolute right-8 bottom-24 w-44 h-44 rounded-full border border-white/10 pointer-events-none" />
            <div className="absolute right-14 bottom-30 w-32 h-32 rounded-full border border-white/10 pointer-events-none" />

            {/* Brand Mark */}
            <div className="relative z-10 flex items-center gap-3">
              <div className="w-11 h-11 rounded-[14px] bg-white/15 backdrop-blur-md flex items-center justify-center border border-white/25 shadow-lg">
                <BrandLogo className="w-7 h-7" />
              </div>
              <div>
                <div className="text-[20px] font-bold tracking-tight leading-tight">智纹浏览器</div>
                <div className="text-[11px] text-sky-100/85 tracking-wide">FINGERBOX BROWSER</div>
              </div>
            </div>

            {/* Center Feature Visual Card */}
            <div className="relative z-10 my-auto py-4">
              <div className="w-14 h-14 rounded-2xl bg-white/15 backdrop-blur-md border border-white/25 flex items-center justify-center mb-6 shadow-[0_8px_24px_rgba(15,23,42,0.16)]">
                <SlideIcon className="w-7 h-7 text-white" />
              </div>
              <h2 className="text-[23px] font-bold tracking-tight leading-snug mb-3">
                {activeSlide.title}
              </h2>
              <p className="text-[13px] text-sky-100/90 leading-relaxed mb-5">
                {activeSlide.subtitle}
              </p>
              <div className="flex flex-wrap gap-2">
                {activeSlide.tags.map((tag) => (
                  <span
                    key={tag}
                    className="px-2.5 py-1 rounded-full text-[11px] font-medium bg-white/15 backdrop-blur-sm border border-white/20 text-white"
                  >
                    {tag}
                  </span>
                ))}
              </div>
            </div>

            {/* Carousel Dots + Trust line */}
            <div className="relative z-10 flex items-center justify-between">
              <div className="flex items-center gap-2">
                {SLIDES.map((s, idx) => (
                  <button
                    key={s.title}
                    type="button"
                    onClick={() => setSlideIdx(idx)}
                    aria-label={s.title}
                    className={`h-[6px] rounded-full transition-all duration-300 ${
                      idx === slideIdx ? 'w-7 bg-white' : 'w-2 bg-white/40 hover:bg-white/65'
                    }`}
                  />
                ))}
              </div>
              <span className="inline-flex items-center gap-1 text-[11px] text-sky-100/75">
                <ShieldCheck className="w-3.5 h-3.5" />
                安全加密通道
              </span>
            </div>
          </div>

          {/* Right Clean Auth Form */}
          <div className="flex-1 px-11 py-10 flex flex-col justify-between bg-white">
            <div>
              {/* Mode Switch Tabs */}
              <div className="flex items-center justify-between mb-7">
                <div>
                  <h1 className="text-[24px] font-bold text-[#0f172a] tracking-tight">
                    {mode === 'login' ? 'Hi，欢迎登录' : 'Hi，欢迎注册'}
                  </h1>
                  <p className="text-[12.5px] text-[#64748b] mt-1">
                    {mode === 'login' ? '请使用您的账号密码登录工作台' : '创建新账号并开启独立团队空间'}
                  </p>
                </div>
                <div className="inline-flex p-1 rounded-[10px] bg-[#f1f5fb] text-[12px]">
                  <button
                    type="button"
                    onClick={() => {
                      setMode('login');
                      setError('');
                    }}
                    className={`px-3 py-1.5 rounded-[7px] font-medium transition ${
                      mode === 'login' ? 'bg-white text-[#2563eb] shadow-sm' : 'text-[#64748b] hover:text-[#1e293b]'
                    }`}
                  >
                    登录
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMode('register');
                      setError('');
                    }}
                    className={`px-3 py-1.5 rounded-[7px] font-medium transition ${
                      mode === 'register' ? 'bg-white text-[#2563eb] shadow-sm' : 'text-[#64748b] hover:text-[#1e293b]'
                    }`}
                  >
                    注册
                  </button>
                </div>
              </div>

              <form onSubmit={handleSubmit} className="space-y-4">
                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">用户名</label>
                  <div className="relative">
                    <User className="w-4 h-4 text-[#94a3b8] absolute left-3.5 top-1/2 -translate-y-1/2" />
                    <input
                      autoFocus
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                      placeholder={mode === 'login' ? '请输入用户名' : '3~30位字母、数字或下划线'}
                      className="w-full h-[44px] pl-10 pr-3.5 rounded-[10px] border border-[#e2e8f5] bg-[#f8fafd] focus:bg-white text-[13.5px] text-[#0f172a] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] focus:ring-3 focus:ring-[#2563eb]/12 transition"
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
                      className="w-full h-[42px] px-3.5 rounded-[10px] border border-[#e2e8f5] bg-[#f8fafd] focus:bg-white text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] transition"
                    />
                  </div>
                )}

                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">登录密码</label>
                  <div className="relative">
                    <Lock className="w-4 h-4 text-[#94a3b8] absolute left-3.5 top-1/2 -translate-y-1/2" />
                    <input
                      type={showPwd ? 'text' : 'password'}
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder={mode === 'login' ? '请输入登录密码' : '请设置至少 6 位登录密码'}
                      className="w-full h-[44px] pl-10 pr-10 rounded-[10px] border border-[#e2e8f5] bg-[#f8fafd] focus:bg-white text-[13.5px] text-[#0f172a] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] focus:ring-3 focus:ring-[#2563eb]/12 transition"
                    />
                    <button
                      type="button"
                      onClick={() => setShowPwd((v) => !v)}
                      className="absolute right-3.5 top-1/2 -translate-y-1/2 text-[#94a3b8] hover:text-[#475569] transition"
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
                      className="w-full h-[42px] px-3.5 rounded-[10px] border border-[#e2e8f5] bg-[#f8fafd] focus:bg-white text-[13px] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] transition"
                    />
                  </div>
                )}

                {mode === 'login' && require2fa && (
                  <div>
                    <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">
                      双重验证 2FA 验证码（6 位数字）
                    </label>
                    <input
                      autoFocus
                      maxLength={6}
                      value={totpCode}
                      onChange={(e) => setTotpCode(e.target.value.replace(/\D/g, ''))}
                      placeholder="请输入验证器中的 6 位动态码"
                      className="w-full h-[44px] px-3.5 rounded-[10px] border border-[#2563eb] bg-[#f8fafd] focus:bg-white text-[15px] tracking-[0.35em] font-mono text-[#0f172a] focus:outline-none focus:ring-3 focus:ring-[#2563eb]/15 transition"
                    />
                  </div>
                )}

                {mode === 'login' && (
                  <div className="flex items-center justify-between pt-0.5 text-[12.5px]">
                    <label className="inline-flex items-center gap-2 text-[#475569] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={remember}
                        onChange={(e) => setRemember(e.target.checked)}
                        className="rounded accent-[#2563eb]"
                      />
                      <span>记住登录密码</span>
                    </label>
                    <span className="text-[12px] text-[#94a3b8]">忘记密码请联系团队管理员重置</span>
                  </div>
                )}

                {error && (
                  <div className="flex items-center gap-2 px-3.5 py-2.5 rounded-[10px] bg-red-50 border border-red-200/80 text-red-600 text-[12.5px]">
                    <AlertCircle className="w-4 h-4 shrink-0" />
                    <span>{error}</span>
                  </div>
                )}

                <button
                  type="submit"
                  disabled={loading}
                  className="w-full h-[44px] mt-1 rounded-[10px] bg-gradient-to-r from-[#2563eb] via-[#2563eb] to-[#1d4ed8] text-white text-[14.5px] font-semibold hover:brightness-105 active:scale-[0.99] shadow-[0_8px_20px_rgba(37,99,235,0.28)] disabled:opacity-60 flex items-center justify-center gap-2 transition"
                >
                  {loading && <Loader2 className="w-4 h-4 animate-spin" />}
                  <span>
                    {mode === 'login'
                      ? loading
                        ? '正在登录...'
                        : '登 录'
                      : loading
                      ? '正在注册...'
                      : '立即注册'}
                  </span>
                </button>
              </form>
            </div>

            <div className="pt-4 border-t border-[#f1f5f9] flex items-center justify-center text-[12.5px] text-[#64748b]">
              {mode === 'login' ? (
                <span>
                  还没有账号？
                  <button
                    type="button"
                    onClick={() => {
                      setMode('register');
                      setError('');
                    }}
                    className="ml-1 text-[#2563eb] font-medium hover:underline"
                  >
                    立即注册
                  </button>
                </span>
              ) : (
                <span>
                  已有账号？
                  <button
                    type="button"
                    onClick={() => {
                      setMode('login');
                      setError('');
                    }}
                    className="ml-1 text-[#2563eb] font-medium hover:underline"
                  >
                    返回登录
                  </button>
                </span>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
