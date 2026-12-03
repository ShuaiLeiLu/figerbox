import React, { useEffect, useState } from 'react';
import { AlertCircle, Eye, EyeOff, Loader2, Minus, Square, X } from 'lucide-react';
import { BrandLogo } from '../components/BrandLogo';
import { api, setAuthToken } from '../api';
import type { UserAccount } from '../types';

interface LoginPageProps {
  onSuccess: (user: UserAccount) => void;
}

const REMEMBER_KEY = 'fingerbox_remember_creds';

const SLIDES = [
  {
    title: '独立指纹 · 物理防关联',
    subtitle: '内核级 Canvas / WebGL / Audio / 时区 / WebRTC 拟真隔离，每个窗口都是独立真实设备。',
  },
  {
    title: '团队协作 · 细粒度权限',
    subtitle: '支持主账号、管理员、经理与成员多级身份体系，角色权限与分组授权灵活掌控。',
  },
  {
    title: '全球代理 · 多开高效编排',
    subtitle: '兼容 HTTP / HTTPS / SOCKS5 / SSH 代理池与一键宫格平铺，轻松管理批量多账号矩阵。',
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
    } catch { }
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

  const switchMode = (next: 'login' | 'register') => {
    setMode(next);
    setError('');
  };

  return (
    <div className="w-full h-full flex flex-col bg-canvas select-none overflow-hidden">
      {/* Global nav */}
      <header className="app-drag h-[44px] shrink-0 flex items-center justify-between pl-5 pr-2 bg-black text-white">
        <div className="flex items-center gap-2.5">
          <BrandLogo className="w-[22px] h-[22px]" />
          <span className="text-caption font-semibold">智纹浏览器</span>
        </div>
        <div className="app-no-drag flex items-center gap-1">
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

      <div className="flex-1 flex min-h-0">
        {/* Parchment tile: the product resting on a surface */}
        <section className="w-1/2 shrink-0 bg-parchment flex flex-col items-center justify-center text-center px-12">
          <BrandLogo className="w-[132px] h-[132px] drop-shadow-product" />
          <h2 className="mt-10 text-display-md lg:text-display-lg font-semibold text-ink break-keep">{activeSlide.title}</h2>
          <p className="mt-4 text-body text-ink-80 max-w-[420px] min-h-[75px]">{activeSlide.subtitle}</p>
          <div className="mt-6 flex items-center gap-2.5">
            {SLIDES.map((s, idx) => (
              <button
                key={s.title}
                type="button"
                onClick={() => setSlideIdx(idx)}
                aria-label={s.title}
                className={`w-2 h-2 rounded-full ${idx === slideIdx ? 'bg-ink' : 'bg-chip hover:bg-ink-48'}`}
              />
            ))}
          </div>
        </section>

        {/* White tile: form */}
        <section className="flex-1 min-w-0 overflow-y-auto flex">
          <div className="w-full max-w-[380px] m-auto px-6 py-8">
            <h1 className="text-display-md font-semibold text-ink">{mode === 'login' ? '登录' : '注册'}</h1>
            <p className="mt-1 text-body text-ink-60">
              {mode === 'login' ? '使用团队账号进入工作台' : '创建账号和独立的团队空间'}
            </p>

            <form onSubmit={handleSubmit} className="mt-7 space-y-4">
              <div>
                <label className="form-label" htmlFor="login-username">用户名</label>
                <input
                  id="login-username"
                  autoFocus
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder={mode === 'login' ? '请输入用户名' : '3~30位字母、数字或下划线'}
                  className="field field-lg w-full"
                />
              </div>

              {mode === 'register' && (
                <div>
                  <label className="form-label" htmlFor="login-name">姓名 / 昵称</label>
                  <input
                    id="login-name"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder="选填，默认使用用户名"
                    className="field field-lg w-full"
                  />
                </div>
              )}

              <div>
                <label className="form-label" htmlFor="login-password">登录密码</label>
                <div className="relative">
                  <input
                    id="login-password"
                    type={showPwd ? 'text' : 'password'}
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={mode === 'login' ? '请输入登录密码' : '请设置至少 6 位登录密码'}
                    className="field field-lg w-full pr-12"
                  />
                  <button
                    type="button"
                    onClick={() => setShowPwd((v) => !v)}
                    title={showPwd ? '隐藏密码' : '显示密码'}
                    className="btn-icon absolute right-1.5 top-1.5"
                  >
                    {showPwd ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
                  </button>
                </div>
              </div>

              {mode === 'register' && (
                <div>
                  <label className="form-label" htmlFor="login-confirm">确认密码</label>
                  <input
                    id="login-confirm"
                    type={showPwd ? 'text' : 'password'}
                    value={confirmPwd}
                    onChange={(e) => setConfirmPwd(e.target.value)}
                    placeholder="请再次输入登录密码"
                    className="field field-lg w-full"
                  />
                </div>
              )}

              {mode === 'login' && require2fa && (
                <div>
                  <label className="form-label" htmlFor="login-totp">双重验证 2FA 验证码（6 位数字）</label>
                  <input
                    id="login-totp"
                    autoFocus
                    maxLength={6}
                    value={totpCode}
                    onChange={(e) => setTotpCode(e.target.value.replace(/\D/g, ''))}
                    placeholder="请输入验证器中的 6 位动态码"
                    className="field field-lg w-full tnum"
                  />
                </div>
              )}

              {mode === 'login' && (
                <div className="space-y-2">
                  <label className="inline-flex items-center gap-2 text-ink-80 cursor-pointer">
                    <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
                    <span>记住登录密码</span>
                  </label>
                  <p className="text-fine text-ink-60">忘记密码请联系团队管理员重置</p>
                </div>
              )}

              {error && (
                <div role="alert" className="flex items-start gap-2 text-danger">
                  <AlertCircle className="w-4 h-4 mt-0.5 shrink-0" />
                  <span>{error}</span>
                </div>
              )}

              <button type="submit" disabled={loading} className="btn btn-primary btn-lg w-full">
                {loading && <Loader2 className="w-4 h-4 animate-spin" />}
                <span>
                  {mode === 'login' ? (loading ? '正在登录...' : '登录') : loading ? '正在注册...' : '立即注册'}
                </span>
              </button>
            </form>

            <p className="mt-6 text-center text-ink-60">
              {mode === 'login' ? '还没有账号？' : '已有账号？'}
              <button
                type="button"
                onClick={() => switchMode(mode === 'login' ? 'register' : 'login')}
                className="link ml-1"
              >
                {mode === 'login' ? '立即注册' : '返回登录'}
              </button>
            </p>
          </div>
        </section>
      </div>
    </div>
  );
};
