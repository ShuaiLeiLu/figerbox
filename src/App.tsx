import { desktopHost, getMyGoAppUpdateStatus, isMyGoDesktop, type BatchOpeningResult } from './desktopHost';
import { forgetAccount, rememberAccount, savedAccounts } from './savedAccounts';
import React, { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { AlertCircle, CheckCircle2 } from 'lucide-react';
import {
  api,
  getAuthToken,
  getBackendUrl,
  initBackendUrl,
  isRememberedLogin,
  setAuthToken,
  setOnUnauthorized,
} from './api';
import type { AppMeta, AppUpdateStatus, Group, KernelStatus, NavTab, ProxyItem, UserAccount } from './types';
import { DialogHost } from './components/ui';
import { TopBar } from './components/TopBar';
import { Sidebar } from './components/Sidebar';
import { KernelModal } from './components/KernelModal';
import { FeedbackModal } from './components/FeedbackModal';
import { UpdateModal } from './components/UpdateModal';
import { AiAgentDrawer } from './components/AiAgentDrawer';
import { LoginPage } from './pages/LoginPage';

const DashboardPage = lazy(() => import('./pages/DashboardPage').then(m => ({ default: m.DashboardPage })));
const BrowserWindowsPage = lazy(() => import('./pages/BrowserWindowsPage').then(m => ({ default: m.BrowserWindowsPage })));
const SynchronizerPage = lazy(() => import('./pages/SynchronizerPage').then(m => ({ default: m.SynchronizerPage })));
const RpaPage = lazy(() => import('./pages/RpaPage').then(m => ({ default: m.RpaPage })));
const GroupsPage = lazy(() => import('./pages/GroupsPage').then(m => ({ default: m.GroupsPage })));
const ProxiesPage = lazy(() => import('./pages/ProxiesPage').then(m => ({ default: m.ProxiesPage })));
const ExtensionsPage = lazy(() => import('./pages/ExtensionsPage').then(m => ({ default: m.ExtensionsPage })));
const FavoritesPage = lazy(() => import('./pages/FavoritesPage').then(m => ({ default: m.FavoritesPage })));
const EmployeesPage = lazy(() => import('./pages/EmployeesPage').then(m => ({ default: m.EmployeesPage })));
const RecyclePage = lazy(() => import('./pages/RecyclePage').then(m => ({ default: m.RecyclePage })));
const LogsPage = lazy(() => import('./pages/LogsPage').then(m => ({ default: m.LogsPage })));
const SettingsPage = lazy(() => import('./pages/SettingsPage').then(m => ({ default: m.SettingsPage })));

class PageBoundary extends React.Component<React.PropsWithChildren, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() { return { failed: true }; }

  render() {
    if (this.state.failed) {
      return (
        <div role="alert" className="flex items-center gap-3 p-6 text-caption">
          <span>页面加载失败，请重新加载后重试。</span>
          <button type="button" className="btn btn-pearl" onClick={() => window.location.reload()}>重新加载</button>
        </div>
      );
    }
    return this.props.children;
  }
}

interface ToastItem {
  id: number;
  msg: string;
  type: 'success' | 'error' | 'info';
}

export const App: React.FC = () => {
  const [booting, setBooting] = useState(true);
  const [bootError, setBootError] = useState('');
  const [bootAttempt, setBootAttempt] = useState(0);
  const [user, setUser] = useState<UserAccount | null>(null);
  const leavingAccount = useRef(false);
  const [activeTab, setActiveTab] = useState<NavTab>('browsers');
  const [jumpGroupId, setJumpGroupId] = useState('');
  const [jumpOwnerId, setJumpOwnerId] = useState('');

  const [groups, setGroups] = useState<Group[]>([]);
  const [proxies, setProxies] = useState<ProxyItem[]>([]);
  const [teamUsers, setTeamUsers] = useState<UserAccount[]>([]);
  const [kernel, setKernel] = useState<KernelStatus | null>(null);
  const [appMeta, setAppMeta] = useState<AppMeta | null>(null);
  const [updateStatus, setUpdateStatus] = useState<AppUpdateStatus | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [kernelModalOpen, setKernelModalOpen] = useState(false);
  const [feedbackModalOpen, setFeedbackModalOpen] = useState(false);
  const [aiAgentOpen, setAiAgentOpen] = useState(false);
  const [feedbackRefreshSignal, setFeedbackRefreshSignal] = useState(0);
  const [refreshToken, setRefreshToken] = useState(0);
  const [openingMessages, setOpeningMessages] = useState<Record<string, string>>({});
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const notify = useCallback((msg: string, type: 'success' | 'error' | 'info' = 'info') => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, msg, type }]);
    setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3600);
  }, []);

  const loadMeta = useCallback(async () => {
    try {
      const [g, p, u, k] = await Promise.all([
        api.listGroups({ page: 0, pageSize: 200 }).catch(() => ({ list: [] as Group[] })),
        api.listProxies({ page: 0, pageSize: 500 }).catch(() => ({ list: [] as ProxyItem[] })),
        api.listUsers('').catch(() => [] as UserAccount[]),
        api.kernelStatus().catch(() => null),
      ]);
      setGroups(g.list || []);
      setProxies(p.list || []);
      setTeamUsers(u || []);
      if (k) setKernel(k);
    } catch {
      // ignore transient errors
    }
  }, []);

  useEffect(() => {
    let active = true;
    setOnUnauthorized(() => {
      setUser(null);
      notify('登录已失效，请重新登录', 'info');
    });
    setBooting(true);
    setBootError('');
    initBackendUrl().then(async () => {
      if (!active) return;
      desktopHost?.getAppMeta?.().then(meta => { if (active) setAppMeta(meta); }).catch(() => {});
      if (isMyGoDesktop) {
        getMyGoAppUpdateStatus().then(st => { if (active) setUpdateStatus(st); }).catch(() => {});
      }
      if (getAuthToken()) {
        const me = await api.me();
        if (!active) return;
        if (isRememberedLogin()) {
          const server = getBackendUrl();
          try {
            if (!(await savedAccounts(server)).some(account => account.id === me.id && !account.requiresLogin)) {
              await rememberAccount(server, me, getAuthToken());
            }
          } catch {
            notify('本机未能保存账号，下次切换时需要重新登录', 'error');
          }
        }
        if (active) setUser(me);
      }
    }).catch((err: Error) => {
      if (active && getAuthToken()) setBootError(err.message || '服务端暂时不可用');
    }).finally(() => {
      if (active) setBooting(false);
    });
    return () => { active = false; setOnUnauthorized(null); };
  }, [notify, bootAttempt]);

  useEffect(() => {
    if (!user) return;
    let es: EventSource | null = null;
    loadMeta();

    const onNativeOpenError = (event: Event) => notify((event as CustomEvent<string>).detail, 'error');
    const onBatchResult = (event: Event) => {
      const { opened, failures, cancelled } = (event as CustomEvent<BatchOpeningResult>).detail;
      const parts = [`已打开 ${opened} 个窗口`];
      if (cancelled) parts.push(`已取消 ${cancelled} 个`);
      if (failures.length) {
        parts.push(`失败 ${failures.length} 个。窗口 ${failures[0].id}：${failures[0].message}`);
      }
      notify(parts.join('，'), failures.length ? 'error' : cancelled ? 'info' : 'success');
      setRefreshToken(n => n + 1);
      loadMeta();
    };
    window.addEventListener('native-opening-error', onNativeOpenError);
    window.addEventListener('native-batch-opening-result', onBatchResult);
    const token = getAuthToken();
    es = new EventSource(`${getBackendUrl()}/sse?token=${encodeURIComponent(token)}`);
    es.addEventListener('open', () => setRefreshToken((n) => n + 1));
    es.addEventListener('browser-opening-msg', (ev) => {
      try {
        const data = JSON.parse((ev as MessageEvent).data);
        if (data.browserId && data.msg) {
          setOpeningMessages((prev) => ({ ...prev, [data.browserId]: data.msg }));
          if (data.type === 'error') {
            notify(data.msg, 'error');
          }
        }
      } catch { }
    });
    es.addEventListener('browser-opened', (ev) => {
      try {
        const data = JSON.parse((ev as MessageEvent).data);
        setOpeningMessages((prev) => {
          const copy = { ...prev };
          delete copy[data.id];
          return copy;
        });
      } catch { }
      setRefreshToken((n) => n + 1);
      loadMeta();
    });
    es.addEventListener('browser-closed', (ev) => {
      try {
        const data = JSON.parse((ev as MessageEvent).data);
        setOpeningMessages((prev) => {
          const copy = { ...prev };
          delete copy[data.id];
          return copy;
        });
      } catch { }
      setRefreshToken((n) => n + 1);
      loadMeta();
    });
    es.addEventListener('sync-last-ip', () => {
      setRefreshToken((n) => n + 1);
    });
    es.addEventListener('feedback-updated', () => {
      setFeedbackRefreshSignal((n) => n + 1);
    });

    return () => {
      window.removeEventListener('native-opening-error', onNativeOpenError);
      window.removeEventListener('native-batch-opening-result', onBatchResult);
      es && es.close();
    };
  }, [user, loadMeta, notify]);

  useEffect(() => {
    if (!user || !kernel?.downloading) return;
    const iv = setInterval(() => {
      api.kernelStatus().then(setKernel).catch(() => {});
    }, 900);
    return () => clearInterval(iv);
  }, [user, kernel?.downloading]);

  const handleRefreshAll = () => {
    loadMeta();
    setRefreshToken((n) => n + 1);
    notify('数据已刷新', 'info');
  };

  const leaveAccount = async (logout: boolean) => {
    if (!user || leavingAccount.current) return;
    leavingAccount.current = true;
    try {
      if (logout) {
        const [local, remote] = await Promise.allSettled([
          forgetAccount(getBackendUrl(), user.id),
          api.logout(),
        ]);
        if (local.status === 'rejected' && remote.status === 'rejected') {
          throw new Error('退出登录失败，请重试');
        }
      }
      await setAuthToken('', { switchingAccount: !logout });
      window.location.reload();
    } catch (err) {
      notify(err instanceof Error ? err.message : '未能切换登录会话', 'error');
      leavingAccount.current = false;
    }
  };

  if (booting) {
    return (
      <div className="w-full h-full flex items-center justify-center bg-parchment text-ink-60 text-caption">
        正在初始化智纹浏览器...
      </div>
    );
  }

  if (bootError) {
    return (
      <div className="w-full h-full flex flex-col items-center justify-center gap-4 bg-parchment text-ink">
        <h1 className="text-lead font-semibold">暂时无法验证登录会话</h1>
        <p role="alert" className="text-caption">{bootError}</p>
        <div className="flex gap-2">
          <button className="btn btn-primary" onClick={() => setBootAttempt(n => n + 1)}>重新连接</button>
          <button className="btn btn-pearl" onClick={async () => {
            await setAuthToken('');
            setUser(null);
            setBootError('');
          }}>返回登录</button>
        </div>
      </div>
    );
  }
  if (!user) {
    return <LoginPage onSuccess={() => window.location.reload()} />;
  }

  return (
    <div className="w-full h-full flex flex-col bg-parchment overflow-hidden">
      <TopBar
        user={user}
        kernel={kernel}
        appVersion={appMeta?.version}
        updateStatus={updateStatus}
        onRefreshAll={handleRefreshAll}
        onOpenKernelModal={() => setKernelModalOpen(true)}
        onOpenUpdateModal={() => setUpdateModalOpen(true)}
        onOpenFeedback={() => setFeedbackModalOpen(true)}
        onToggleAiAgent={() => setAiAgentOpen((v) => !v)}
        aiAgentOpen={aiAgentOpen}
        onSwitchAccount={() => leaveAccount(false)}
        onLogout={() => leaveAccount(true)}
        onNotify={notify}
      />

      <div className="flex-1 flex min-h-0 overflow-hidden">
        <Sidebar activeTab={activeTab} onSelectTab={setActiveTab} user={user} />

        <main className="flex-1 min-w-0 overflow-hidden">
          <PageBoundary key={activeTab}>
            <Suspense fallback={<p role="status" className="p-6 text-caption text-ink-60">正在加载页面…</p>}>
              {activeTab === 'dashboard' && (
                <DashboardPage
                  currentUser={user}
                  onNavigate={setActiveTab}
                  refreshToken={refreshToken}
                  onNotify={notify}
                />
              )}
              {activeTab === 'browsers' && (
                <BrowserWindowsPage
                  currentUser={user}
                  teamUsers={teamUsers}
                  groups={groups}
                  proxies={proxies}
                  initialGroupFilter={jumpGroupId}
                  initialOwnerFilter={jumpOwnerId}
                  refreshToken={refreshToken}
                  openingMessages={openingMessages}
                  onOpenRecycle={() => setActiveTab('recycle')}
                  onStatsChange={loadMeta}
                  onNotify={notify}
                />
              )}
              {activeTab === 'synchronizer' && <SynchronizerPage onNotify={notify} />}
              {activeTab === 'rpa' && <RpaPage onNotify={notify} />}
              {activeTab === 'groups' && (
                <GroupsPage
                  refreshToken={refreshToken}
                  onJumpToGroup={(gid) => {
                    setJumpGroupId(gid);
                    setActiveTab('browsers');
                  }}
                  onChanged={() => {
                    loadMeta();
                    setRefreshToken((n) => n + 1);
                  }}
                  onNotify={notify}
                />
              )}
              {activeTab === 'proxies' && (
                <ProxiesPage
                  refreshToken={refreshToken}
                  onChanged={() => {
                    loadMeta();
                    setRefreshToken((n) => n + 1);
                  }}
                  onNotify={notify}
                />
              )}
              {activeTab === 'extensions' && (
                <ExtensionsPage currentUser={user} groups={groups} onNotify={notify} />
              )}
              {activeTab === 'bookmarks' && (
                <FavoritesPage currentUser={user} refreshToken={refreshToken} onNotify={notify} />
              )}
              {activeTab === 'employees' && (
                <EmployeesPage
                  currentUser={user}
                  groups={groups}
                  onJumpToEmployee={(oid) => {
                    setJumpOwnerId(oid);
                    setActiveTab('browsers');
                  }}
                  onNotify={notify}
                />
              )}
              {activeTab === 'recycle' && (
                <RecyclePage
                  currentUser={user}
                  groups={groups}
                  refreshToken={refreshToken}
                  onJumpToGroups={() => setActiveTab('groups')}
                  onStatsChange={() => {
                    loadMeta();
                    setRefreshToken((n) => n + 1);
                  }}
                  onNotify={notify}
                />
              )}
              {activeTab === 'logs' && (
                <LogsPage currentUser={user} teamUsers={teamUsers} onNotify={notify} />
              )}
              {activeTab === 'settings' && (
                <SettingsPage
                  currentUser={user}
                  appVersion={appMeta?.version}
                  updateStatus={updateStatus}
                  onOpenUpdateModal={() => setUpdateModalOpen(true)}
                  onOpenFavorites={() => setActiveTab('bookmarks')}
                  onOpenAiAgent={() => setAiAgentOpen(true)}
                  onNotify={notify}
                />
              )}
            </Suspense>
          </PageBoundary>
        </main>
      </div>

      <DialogHost />

      <UpdateModal
        open={updateModalOpen}
        appVersion={appMeta?.version}
        onClose={() => setUpdateModalOpen(false)}
        onStatusChange={setUpdateStatus}
        onNotify={notify}
      />

      <KernelModal
        open={kernelModalOpen}
        kernel={kernel}
        onClose={() => setKernelModalOpen(false)}
        onChanged={handleRefreshAll}
        onNotify={notify}
      />

      <FeedbackModal
        open={feedbackModalOpen}
        user={user}
        kernel={kernel}
        activeTab={activeTab}
        appMeta={appMeta}
        refreshSignal={feedbackRefreshSignal}
        onClose={() => setFeedbackModalOpen(false)}
        onNotify={notify}
      />

      <AiAgentDrawer
        open={aiAgentOpen}
        onClose={() => setAiAgentOpen(false)}
        onNotify={notify}
      />

      {/* Toast stack */}
      <div className="fixed top-14 right-5 z-[60] flex flex-col items-end gap-2 pointer-events-none">
        {toasts.map((t) => (
          <div
            key={t.id}
            role={t.type === 'error' ? 'alert' : 'status'}
            className="flex items-start gap-2.5 max-w-[360px] px-4 py-2.5 rounded-md bg-ink/95 backdrop-blur-md text-white text-caption shadow-popover pointer-events-auto"
          >
            {t.type === 'success' && <CheckCircle2 className="w-4 h-4 mt-0.5 shrink-0 text-success-dark" />}
            {t.type === 'error' && <AlertCircle className="w-4 h-4 mt-0.5 shrink-0 text-warning-dark" />}
            <span>{t.msg}</span>
          </div>
        ))}
      </div>
    </div>
  );
};
