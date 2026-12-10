import { desktopHost } from '../desktopHost';
import React, { useEffect, useRef, useState } from 'react';
import { AlertCircle, Eye, EyeOff, Globe, Loader2, Minus, ShieldCheck, Square, Users, X } from 'lucide-react';
import { BrandLogo } from '../components/BrandLogo';
import { Segment } from '../components/ui';
import { forgetAccount, legacyUsername, markAccountExpired, readSavedToken, rememberAccount, savedAccounts } from '../savedAccounts';
import { api, ExpiredSessionError, getBackendUrl, setAuthToken } from '../api';

interface LoginPageProps {
  onSuccess: () => void;
}

const SLIDES = [
  {
    icon: ShieldCheck,
    title: '独立指纹 · 物理防关联',
    subtitle: '内核级 Canvas / WebGL / Audio / 时区 / WebRTC 拟真隔离，每个窗口都是独立真实设备。',
  },
  {
    icon: Users,
    title: '团队协作 · 细粒度权限',
    subtitle: '支持主账号、管理员、经理与成员多级身份体系，角色权限与分组授权灵活掌控。',
  },
  {
    icon: Globe,
    title: '全球代理 · 多开高效编排',
    subtitle: '兼容 HTTP / HTTPS / SOCKS5 / SSH 代理池与一键宫格平铺，轻松管理批量多账号矩阵。',
  },
];

export const LoginPage: React.FC<LoginPageProps> = ({ onSuccess }) => {
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [slideIdx, setSlideIdx] = useState(0);
  const [username, setUsername] = useState(legacyUsername);
  const passwordInput = useRef<HTMLInputElement>(null);
  const [password, setPassword] = useState('');
  const [confirmPwd, setConfirmPwd] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [remember, setRemember] = useState(true);
  const [showPwd, setShowPwd] = useState(false);
  const [require2fa, setRequire2fa] = useState(false);
  const [totpCode, setTotpCode] = useState('');

  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [accounts, setAccounts] = useState<Awaited<ReturnType<typeof savedAccounts>>>([]);
  const server = getBackendUrl();

  useEffect(() => {
    let active = true;
    savedAccounts(server).then(rows => { if (active) setAccounts(rows); })
      .catch(() => { if (active) setError('无法读取本机账号记录'); });
    return () => { active = false; };
  }, [server]);

  const removeAccount = async (id: string) => {
    await forgetAccount(server, id);
    setAccounts(rows => rows.filter(row => row.id !== id));
  };

  const enterAccount = async (account: typeof accounts[number]) => {
    setError('');
    setUsername(account.username);
    setPassword('');
    setRequire2fa(false);
    setTotpCode('');
    if (account.requiresLogin) {
      passwordInput.current?.focus();
      return;
    }
    setLoading(true);
    try {
      const token = await readSavedToken(server, account.id);
      if (!token) throw new ExpiredSessionError('账号记录已失效，请重新登录');
      const user = await api.me(token);
      if (user.id !== account.id) throw new ExpiredSessionError('账号记录已失效，请重新登录');
      await setAuthToken(token);
      onSuccess();
    } catch (err) {
      if (err instanceof ExpiredSessionError) {
        await markAccountExpired(server, account).catch(() => {});
        setAccounts(rows => rows.map(row => row.id === account.id ? { ...row, requiresLogin: true } : row));
        passwordInput.current?.focus();
      }
      setError(err instanceof Error ? err.message : '无法切换账号，请重试');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    const timer = setInterval(() => {
      setSlideIdx((i) => (i + 1) % SLIDES.length);
    }, 5200);
    return () => clearInterval(timer);
  }, []);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (loading) return;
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

      if (remember) {
        await rememberAccount(server, res.user, res.token).catch(() => {
          throw new Error('无法保存本机登录会话，请取消勾选「在本机记住账号」后重试');
        });
      } else if (accounts.some(account => account.id === res.user?.id)) {
        await forgetAccount(server, res.user.id);
      }
      await setAuthToken(res.token, { remember });
      onSuccess();
    } catch (err: unknown) {
      const msg = String((err as Error).message || err);
      setError(msg.includes('Failed to fetch') ? '无法连接到服务，请检查网络后重试' : msg);
    } finally {
      setLoading(false);
    }
  };

  const activeSlide = SLIDES[slideIdx];

  const switchMode = (next: 'login' | 'register') => {
    if (loading) return;
    setMode(next);
    setRequire2fa(false);
    setTotpCode('');
    setError('');
  };

  return (
    <div className="w-full h-full flex flex-col bg-parchment select-none overflow-hidden">
      {/* Light macOS frosted titlebar */}
      <header className="app-drag h-[46px] shrink-0 flex items-center justify-between pl-4 pr-2 bg-parchment/95 backdrop-blur-xl text-ink border-b border-black/[0.06]">
        <div className="flex items-center gap-2.5">
          <BrandLogo className="w-[22px] h-[22px]" />
          <span className="text-caption font-semibold text-ink tracking-[-0.01em]">智纹浏览器</span>
          <span className="px-1.5 py-0.5 rounded-xs bg-black/[0.05] text-micro text-ink-60 tnum">1.0.0</span>
        </div>
        <div className="app-no-drag flex items-center gap-1">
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

      <div className="flex-1 flex min-h-0">
        {/* Left showcase: refined macOS surface */}
        <section className="hidden md:flex w-[48%] shrink-0 bg-parchment border-r border-black/[0.06] flex-col items-center justify-center px-12 py-10">
          <div className="w-full max-w-[400px] flex flex-col items-center text-center">
            <div className="w-[96px] h-[96px] rounded-[24px] bg-canvas border border-black/[0.06] shadow-popover flex items-center justify-center">
              <BrandLogo className="w-[62px] h-[62px]" />
            </div>

            <h2 className="mt-8 text-lead font-semibold text-ink tracking-[-0.02em] break-keep">
              {activeSlide.title}
            </h2>
            <p className="mt-2.5 text-caption text-ink-60 leading-relaxed min-h-[46px]">
              {activeSlide.subtitle}
            </p>

            {/* Interactive capability pills */}
            <div className="mt-7 w-full space-y-2 text-left">
              {SLIDES.map((s, idx) => {
                const Icon = s.icon;
                const active = idx === slideIdx;
                return (
                  <button
                    key={s.title}
                    type="button"
                    onClick={() => setSlideIdx(idx)}
                    className={`w-full px-3.5 py-2.5 rounded-md flex items-center gap-3 transition-all text-left ${
                      active
                        ? 'bg-canvas border border-black/[0.07] shadow-card text-ink'
                        : 'border border-transparent text-ink-60 hover:bg-black/[0.03] hover:text-ink'
                    }`}
                  >
                    <span
                      className={`w-7 h-7 rounded-sm flex items-center justify-center shrink-0 ${
                        active ? 'bg-primary-soft text-primary' : 'bg-black/[0.05] text-ink-60'
                      }`}
                    >
                      <Icon className="w-4 h-4" />
                    </span>
                    <span className={`text-caption truncate ${active ? 'font-semibold' : ''}`}>{s.title}</span>
                  </button>
                );
              })}
            </div>
          </div>
        </section>

        {/* Right form surface */}
        <section className="flex-1 min-w-0 bg-canvas overflow-y-auto flex">
          <div className="w-full max-w-[380px] m-auto px-6 py-8">
            <div className="flex items-center justify-between gap-3">
              <div>
                <h1 className="text-lead font-semibold text-ink tracking-[-0.02em]">
                  {mode === 'login' ? '欢迎回来' : '创建团队账号'}
                </h1>
                <p className="mt-1 text-fine text-ink-60">
                  {mode === 'login' ? '使用团队账号登录智纹浏览器工作台' : '注册主账号并开启独立团队空间'}
                </p>
              </div>
            </div>

            <div className="mt-5">
              <Segment
                value={mode}
                onChange={switchMode}
                label="登录或注册"
                options={[
                  ['login', '账号登录'],
                  ['register', '注册账号'],
                ]}
              />
            </div>

            {mode === 'login' && accounts.length > 0 && (
              <div className="mt-5">
                <h2 className="form-label">本机已登录账号</h2>
                <ul className="max-h-40 overflow-y-auto divide-y divide-black/[0.06]">
                  {accounts.map(account => (
                    <li key={account.id} className="flex items-center gap-2 py-1">
                      <button type="button" disabled={loading} onClick={() => enterAccount(account)}
                        className="btn btn-pearl flex-1 min-w-0 justify-start" aria-label={`登录 ${account.username}`}>
                        <Users className="w-4 h-4 shrink-0" />
                        <span className="truncate">{account.username}</span>
                        {account.requiresLogin && <span className="ml-auto shrink-0 text-fine text-ink-60">需重新登录</span>}
                      </button>
                      <button type="button" disabled={loading} className="btn-icon" title="移除此账号"
                        aria-label={`移除 ${account.username}`} onClick={() => removeAccount(account.id).catch(() => setError('移除失败，请重试'))}>
                        <X className="w-4 h-4" />
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            <form onSubmit={handleSubmit} className="mt-6 space-y-4">
              <div>
                <label className="form-label" htmlFor="login-username">用户名</label>
                <input
                  id="login-username"
                  autoFocus
                  value={username}
                  onChange={(e) => { setUsername(e.target.value); setRequire2fa(false); setTotpCode(''); }}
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
                    ref={passwordInput}
                    type={showPwd ? 'text' : 'password'}
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={mode === 'login' ? '请输入登录密码' : '请设置至少 6 位登录密码'}
                    className="field field-lg w-full pr-10"
                  />
                  <button
                    type="button"
                    onClick={() => setShowPwd((v) => !v)}
                    title={showPwd ? '隐藏密码' : '显示密码'}
                    aria-label={showPwd ? '隐藏密码' : '显示密码'}
                    className="btn-icon absolute right-1 top-1"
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
                    className="field field-lg w-full font-mono tnum"
                  />
                </div>
              )}

              {mode === 'login' && (
                <div className="flex items-center justify-between gap-2 text-fine">
                  <label className="inline-flex items-center gap-2 text-ink-80 cursor-pointer">
                    <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
                    <span>在本机记住账号</span>
                  </label>
                  <span className="text-ink-48">忘记密码请联系管理员</span>
                </div>
              )}

              {error && (
                <div
                  role="alert"
                  className="flex items-start gap-2 px-3 py-2.5 rounded-sm bg-danger-soft border border-danger/15 text-fine text-danger"
                >
                  <AlertCircle className="w-4 h-4 mt-0.5 shrink-0" />
                  <span>{error}</span>
                </div>
              )}

              <button type="submit" disabled={loading} className="btn btn-primary h-10 w-full text-caption font-semibold">
                {loading && <Loader2 className="w-4 h-4 animate-spin" />}
                <span>
                  {mode === 'login' ? (loading ? '正在登录...' : '登录') : loading ? '正在注册...' : '立即注册'}
                </span>
              </button>
            </form>
          </div>
        </section>
      </div>
    </div>
  );
};
