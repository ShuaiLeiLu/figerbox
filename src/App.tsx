import React, { useCallback, useEffect, useState } from 'react';
import { AlertCircle, CheckCircle2 } from 'lucide-react';
import {
  api,
  getAuthToken,
  getBackendUrl,
  initBackendUrl,
  setAuthToken,
  setOnUnauthorized,
} from './api';
import type { AppMeta, Group, KernelStatus, NavTab, ProxyItem, UserAccount } from './types';
import { DialogHost } from './components/ui';
import { TopBar } from './components/TopBar';
import { Sidebar } from './components/Sidebar';
import { KernelModal } from './components/KernelModal';
import { FeedbackModal } from './components/FeedbackModal';
import { DashboardPage } from './pages/DashboardPage';
import { BrowserWindowsPage } from './pages/BrowserWindowsPage';
import { SynchronizerPage } from './pages/SynchronizerPage';
import { RpaPage } from './pages/RpaPage';
import { GroupsPage } from './pages/GroupsPage';
import { ProxiesPage } from './pages/ProxiesPage';
import { ExtensionsPage } from './pages/ExtensionsPage';
import { EmployeesPage } from './pages/EmployeesPage';
import { RecyclePage } from './pages/RecyclePage';
import { LogsPage } from './pages/LogsPage';
import { SettingsPage } from './pages/SettingsPage';
import { LoginPage } from './pages/LoginPage';

interface ToastItem {
  id: number;
  msg: string;
  type: 'success' | 'error' | 'info';
}

export const App: React.FC = () => {
  const [booting, setBooting] = useState(true);
  const [user, setUser] = useState<UserAccount | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>('browsers');
  const [jumpGroupId, setJumpGroupId] = useState('');
  const [jumpOwnerId, setJumpOwnerId] = useState('');

  const [groups, setGroups] = useState<Group[]>([]);
  const [proxies, setProxies] = useState<ProxyItem[]>([]);
  const [teamUsers, setTeamUsers] = useState<UserAccount[]>([]);
  const [kernel, setKernel] = useState<KernelStatus | null>(null);
  const [appMeta, setAppMeta] = useState<AppMeta | null>(null);
  const [kernelModalOpen, setKernelModalOpen] = useState(false);
  const [feedbackModalOpen, setFeedbackModalOpen] = useState(false);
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
    setOnUnauthorized(() => {
      setUser(null);
      notify('登录已失效，请重新登录', 'info');
    });
    initBackendUrl().then(async () => {
      window.bitElectron?.getAppMeta?.().then(setAppMeta).catch(() => {});
      if (getAuthToken()) {
        try {
          const me = await api.me();
          setUser(me);
        } catch {
          await setAuthToken('');
          setUser(null);
        }
      }
      setBooting(false);
    });
    return () => setOnUnauthorized(null);
  }, [notify]);

  useEffect(() => {
    if (!user) return;
    let es: EventSource | null = null;
    loadMeta();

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

  const handleLogout = async () => {
    await api.logout().catch(() => { });
    await setAuthToken('');
    setUser(null);
    setActiveTab('browsers');
  };

  if (booting) {
    return (
      <div className="w-full h-full flex items-center justify-center bg-parchment text-ink-60 text-caption">
        正在初始化智纹浏览器...
      </div>
    );
  }

  if (!user) {
    return (
      <LoginPage
        onSuccess={(u) => {
          setUser(u);
          setActiveTab('browsers');
          notify(`欢迎回来，${u.name || u.username}`, 'success');
        }}
      />
    );
  }

  return (
    <div className="w-full h-full flex flex-col bg-parchment overflow-hidden">
      <TopBar
        user={user}
        kernel={kernel}
        appVersion={appMeta?.version}
        onRefreshAll={handleRefreshAll}
        onOpenKernelModal={() => setKernelModalOpen(true)}
        onOpenFeedback={() => setFeedbackModalOpen(true)}
        onLogout={handleLogout}
        onNotify={notify}
      />

      <div className="flex-1 flex min-h-0 overflow-hidden">
        <Sidebar activeTab={activeTab} onSelectTab={setActiveTab} user={user} />

        <main className="flex-1 min-w-0 overflow-hidden">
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
            <SettingsPage currentUser={user} onNotify={notify} />
          )}
        </main>
      </div>

      <DialogHost />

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
