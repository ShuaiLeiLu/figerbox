import React, { useEffect, useState, useRef } from 'react';
import {
  Plus,
  Search,
  LayoutGrid,
  SlidersHorizontal,
  RefreshCw,
  Trash2,
  Play,
  Square,
  FolderInput,
  Globe,
  Eraser,
  MoreVertical,
  Loader2,
  Monitor,
  Apple,
  Terminal,
  ExternalLink,
  ChevronLeft,
  ChevronRight,
  ArrowUpDown,
  FolderOpen,
  Cookie,
  ChevronDown,
  Star,
  Tag,
} from 'lucide-react';
import { api } from '../api';
import type { BrowserProfile, Group, ProfileShareItem, ProxyItem, UserAccount, WindowTag } from '../types';
import { ProfileModal } from '../components/ProfileModal';
import { WindowArrangeModal } from '../components/WindowArrangeModal';
import {
  BatchConfigModal,
  BatchCreateModal,
  CloneWindowModal,
  ImportExportModal,
  TagManagerModal,
} from '../components/BatchWindowModals';

interface BrowserWindowsPageProps {
  currentUser: UserAccount;
  teamUsers: UserAccount[];
  groups: Group[];
  proxies: ProxyItem[];
  initialGroupFilter?: string;
  initialOwnerFilter?: string;
  refreshToken: number;
  openingMessages: Record<string, string>;
  onOpenRecycle?: () => void;
  onStatsChange: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const BrowserWindowsPage: React.FC<BrowserWindowsPageProps> = ({
  currentUser,
  teamUsers,
  groups,
  proxies,
  initialGroupFilter = '',
  initialOwnerFilter = '',
  refreshToken,
  openingMessages,
  onOpenRecycle,
  onStatsChange,
  onNotify,
}) => {
  const [list, setList] = useState<BrowserProfile[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(10);
  const [jumpPage, setJumpPage] = useState('1');
  const [loading, setLoading] = useState(false);

  const [filterTab, setFilterTab] = useState<'all' | 'mine' | 'favorite' | 'opened' | 'shared'>('all');
  const [showGroupBar, setShowGroupBar] = useState(false);
  const [createMenuOpen, setCreateMenuOpen] = useState(false);
  const [moreBatchOpen, setMoreBatchOpen] = useState(false);
  const [batchCreateOpen, setBatchCreateOpen] = useState(false);
  const [cloneTarget, setCloneTarget] = useState<BrowserProfile | null>(null);
  const [batchConfigOpen, setBatchConfigOpen] = useState(false);
  const [ioMode, setIoMode] = useState<'none' | 'import' | 'batchUpdate' | 'export' | 'exportCookies' | 'importCookies'>('none');
  const [tagModalOpen, setTagModalOpen] = useState(false);
  const [tags, setTags] = useState<WindowTag[]>([]);
  const [groupId, setGroupId] = useState(initialGroupFilter);
  const [ownerId, setOwnerId] = useState(initialOwnerFilter);
  const [keyword, setKeyword] = useState('');
  const [sortBy, setSortBy] = useState<'seq' | 'createdTime' | 'lastOpenTime'>('seq');
  const [sortDir, setSortDir] = useState<'desc' | 'asc'>('desc');

  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [menuOpenId, setMenuOpenId] = useState<string | null>(null);

  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [editingProfile, setEditingProfile] = useState<BrowserProfile | null>(null);
  const [arrangeModalOpen, setArrangeModalOpen] = useState(false);

  // Batch modals
  const [batchGroupOpen, setBatchGroupOpen] = useState(false);
  const [batchGroupTarget, setBatchGroupTarget] = useState('');
  const [batchProxyOpen, setBatchProxyOpen] = useState(false);
  const [batchProxyId, setBatchProxyId] = useState('');

  // Share & Transfer modals (1:1 BitBrowser team collaboration)
  const [shareTarget, setShareTarget] = useState<BrowserProfile | null>(null);
  const [shareList, setShareList] = useState<ProfileShareItem[]>([]);
  const [shareUsername, setShareUsername] = useState('');
  const [shareRemark, setShareRemark] = useState('');

  const [transferTarget, setTransferTarget] = useState<BrowserProfile | null>(null);
  const [transferUsername, setTransferUsername] = useState('');
  const [transferGroupId, setTransferGroupId] = useState('');

  const menuRef = useRef<HTMLDivElement | null>(null);

  const hasPerm = (code: string) =>
    currentUser.userType === 1 || currentUser.permissions.includes(code);

  useEffect(() => {
    if (initialGroupFilter !== undefined) {
      setGroupId(initialGroupFilter);
      setPage(0);
    }
  }, [initialGroupFilter]);

  useEffect(() => {
    if (initialOwnerFilter !== undefined) {
      setOwnerId(initialOwnerFilter);
      setPage(0);
    }
  }, [initialOwnerFilter]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpenId(null);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, []);

  const loadList = async () => {
    setLoading(true);
    try {
      const res = await api.listBrowsers({
        page,
        pageSize,
        groupId: groupId || undefined,
        ownerId: ownerId || undefined,
        scopeTab: filterTab,
        keyword: keyword.trim() || undefined,
        sortBy,
        sort: sortDir,
        opened: filterTab === 'opened',
      });
      setList(res.list || []);
      setTotal(res.totalNum || 0);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadList();
  }, [page, pageSize, groupId, ownerId, filterTab, sortBy, sortDir, refreshToken]);

  const openShareModal = async (p: BrowserProfile) => {
    setShareTarget(p);
    setShareUsername('');
    setShareRemark('');
    try {
      const list = await api.listBrowserShares(p.id);
      setShareList(list || []);
    } catch {
      setShareList([]);
    }
  };

  const toggleSort = (col: 'seq' | 'createdTime' | 'lastOpenTime') => {
    if (sortBy === col) {
      setSortDir((d) => (d === 'desc' ? 'asc' : 'desc'));
    } else {
      setSortBy(col);
      setSortDir('desc');
    }
  };

  const allChecked = list.length > 0 && list.every((item) => selectedIds.includes(item.id));
  const toggleAll = () => {
    if (allChecked) {
      setSelectedIds([]);
    } else {
      setSelectedIds(list.map((x) => x.id));
    }
  };
  const toggleOne = (id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const handleOpenBrowser = async (item: BrowserProfile) => {
    setList((prev) => prev.map((p) => (p.id === item.id ? { ...p, status: 2 } : p)));
    try {
      await api.openBrowser(item.id);
      onStatsChange();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
      await loadList();
    }
  };

  const handleCloseBrowser = async (item: BrowserProfile) => {
    try {
      await api.closeBrowser(item.id);
      onStatsChange();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleBatchOpen = async () => {
    if (!selectedIds.length) return onNotify('请先勾选要打开的窗口', 'info');
    try {
      await api.batchOpenBrowsers(selectedIds);
      onNotify(`已加入批量启动队列（共 ${selectedIds.length} 个窗口）`, 'info');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleBatchClose = async () => {
    const targets = selectedIds.length ? selectedIds : list.filter((x) => x.status === 1).map((x) => x.id);
    if (!targets.length) return onNotify('没有正在运行的窗口', 'info');
    for (const id of targets) {
      await api.closeBrowser(id).catch(() => {});
    }
    onStatsChange();
    await loadList();
    onNotify('已关闭选中窗口', 'success');
  };

  const handleBatchClearCache = async (ids: string[]) => {
    if (!ids.length) return onNotify('请先勾选要清理缓存的窗口', 'info');
    try {
      const res = await api.clearCache(ids, false);
      onNotify(`已清理 ${res.length} 个未运行窗口的本地缓存`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleBatchClearCookies = async (ids: string[]) => {
    if (!ids.length) return onNotify('请选择窗口', 'info');
    if (list.some((x) => ids.includes(x.id) && x.status === 1)) {
      return onNotify('所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作', 'error');
    }
    if (!window.confirm('清除浏览器Cookie会导致相关登录状态等全部失效。确定要清空吗？')) return;
    try {
      await api.clearBrowsersCookies(ids);
      onNotify('清除窗口Cookie成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleMoveToRecycle = async (ids: string[]) => {
    if (!ids.length) return onNotify('请选择窗口', 'info');
    if (list.some((x) => ids.includes(x.id) && x.status === 1)) {
      return onNotify('所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作', 'error');
    }
    if (!window.confirm(`确认删除选中的 ${ids.length} 个窗口吗？删除后可在窗口回收站中恢复！`)) return;
    try {
      await api.recycleBrowsers(ids);
      setSelectedIds((prev) => prev.filter((x) => !ids.includes(x)));
      onStatsChange();
      await loadList();
      onNotify('窗口回收成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleBatchDeleteForever = async (ids: string[]) => {
    if (!ids.length) return onNotify('请先勾选要删除的窗口', 'info');
    if (list.some((x) => ids.includes(x.id) && x.status === 1)) {
      return onNotify('所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作', 'error');
    }
    if (!window.confirm(`窗口彻底删除后不可恢复，确认要彻底删除选中的 ${ids.length} 个窗口吗？`)) return;
    try {
      await api.deleteBrowsers(ids);
      setSelectedIds((prev) => prev.filter((x) => !ids.includes(x)));
      onStatsChange();
      await loadList();
      onNotify('删除成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleFlexArrange = async () => {
    try {
      const res = await api.arrangeFlexable([], 'asc');
      if (res.arranged === 0) {
        onNotify('当前没有运行中的窗口可排列', 'info');
      } else {
        onNotify(`已自动网格平铺 ${res.arranged} 个窗口`, 'success');
      }
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleDuplicate = async (item: BrowserProfile) => {
    try {
      const fp = await api.randomFingerprint(item.browserFingerPrint.osName);
      await api.saveBrowser({
        ...item,
        id: '',
        seq: 0,
        name: `${item.name} - 副本`,
        browserFingerPrint: fp,
      });
      onStatsChange();
      await loadList();
      onNotify('已复制窗口并重新随机化指纹', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const totalPages = Math.max(1, Math.ceil(total / pageSize));

  const renderOsIcon = (osName?: string) => {
    const s = (osName || '').toLowerCase();
    if (s.includes('mac')) return <Apple className="w-4 h-4 text-[#475569]" />;
    if (s.includes('linux')) return <Terminal className="w-4 h-4 text-[#475569]" />;
    return <Monitor className="w-4 h-4 text-[#2468f2]" />;
  };

  const formatShortTime = (t: string) => {
    if (!t) return '-';
    return t.length >= 16 ? t.slice(5, 16) : t;
  };

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Row 1: Primary action bar */}
      <div className="px-5 pt-4 pb-3 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <div className="relative inline-flex items-center">
            <button
              onClick={() => {
                setEditingProfile(null);
                setProfileModalOpen(true);
              }}
              className="inline-flex items-center gap-1.5 h-[36px] pl-4 pr-3 rounded-l-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
            >
              <Plus className="w-4 h-4" />
              <span>创建窗口</span>
            </button>
            <button
              onClick={() => setCreateMenuOpen((v) => !v)}
              className="h-[36px] px-2 rounded-r-[8px] border-l border-white/25 bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
              title="批量创建与导入"
            >
              <ChevronDown className="w-3.5 h-3.5" />
            </button>
            {createMenuOpen && (
              <div className="absolute left-0 top-10 z-30 w-40 rounded-lg bg-white border border-[#e2e8f0] shadow-lg py-1 text-[12.5px]">
                <button
                  onClick={() => {
                    setCreateMenuOpen(false);
                    setBatchCreateOpen(true);
                  }}
                  className="w-full text-left px-3.5 py-2 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量创建窗口
                </button>
                <button
                  onClick={() => {
                    setCreateMenuOpen(false);
                    setIoMode('import');
                  }}
                  className="w-full text-left px-3.5 py-2 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量导入窗口
                </button>
                <button
                  onClick={() => {
                    setCreateMenuOpen(false);
                    setIoMode('batchUpdate');
                  }}
                  className="w-full text-left px-3.5 py-2 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量更新窗口信息
                </button>
              </div>
            )}
          </div>

          <div className="relative">
            <button
              onClick={() => setMoreBatchOpen((v) => !v)}
              className="inline-flex items-center gap-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[12.5px] text-[#334155] hover:border-[#2563eb] hover:text-[#2563eb] transition"
            >
              <span>更多操作</span>
              <ChevronDown className="w-3.5 h-3.5" />
            </button>
            {moreBatchOpen && (
              <div className="absolute left-0 top-10 z-30 w-44 rounded-lg bg-white border border-[#e2e8f0] shadow-lg py-1 text-[12.5px]">
                <button
                  onClick={() => {
                    setMoreBatchOpen(false);
                    if (selectedIds.length !== 1) return onNotify('克隆窗口仅允许选择一个窗口', 'info');
                    const found = list.find((x) => x.id === selectedIds[0]);
                    if (found) setCloneTarget(found);
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  克隆指定窗口
                </button>
                <button
                  onClick={async () => {
                    setMoreBatchOpen(false);
                    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
                    await api.setBrowsersFavorite(selectedIds, true);
                    await loadList();
                    onNotify('已设为常用窗口', 'success');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  设为常用窗口
                </button>
                <button
                  onClick={async () => {
                    setMoreBatchOpen(false);
                    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
                    await api.setBrowsersFavorite(selectedIds, false);
                    await loadList();
                    onNotify('已取消常用窗口', 'success');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  取消常用窗口
                </button>
                <button
                  onClick={() => {
                    setMoreBatchOpen(false);
                    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
                    setBatchConfigOpen(true);
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量修改配置 / UA
                </button>
                <button
                  onClick={async () => {
                    setMoreBatchOpen(false);
                    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
                    for (const id of selectedIds) {
                      await api.closeBrowser(id).catch(() => {});
                    }
                    await api.batchOpenBrowsers(selectedIds);
                    onNotify(`正在批量重启 ${selectedIds.length} 个窗口`, 'info');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量重启选中窗口
                </button>
                <div className="my-1 border-t border-[#f1f5f9]" />
                <button
                  onClick={async () => {
                    setMoreBatchOpen(false);
                    if (selectedIds.length !== 1) return onNotify('请勾选 1 个窗口进行云端快照上传', 'info');
                    try {
                      const res = await api.pushProfileSync(selectedIds[0]);
                      onNotify(`已上传云端快照（${Math.round((res.sizeBytes || 0) / 1024)} KB）`, 'success');
                    } catch (err: unknown) {
                      onNotify(String((err as Error).message || err), 'error');
                    }
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  上传云端环境快照
                </button>
                <button
                  onClick={async () => {
                    setMoreBatchOpen(false);
                    if (selectedIds.length !== 1) return onNotify('请勾选 1 个窗口从云端拉取快照', 'info');
                    try {
                      const res = await api.pullProfileSync(selectedIds[0]);
                      onNotify(
                        res.restored > 0 ? `已从云端还原 ${res.restored} 项环境数据` : '该窗口暂无云端快照',
                        res.restored > 0 ? 'success' : 'info'
                      );
                    } catch (err: unknown) {
                      onNotify(String((err as Error).message || err), 'error');
                    }
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  拉取云端环境快照
                </button>
                <div className="my-1 border-t border-[#f1f5f9]" />
                <button
                  onClick={() => {
                    setMoreBatchOpen(false);
                    setIoMode('export');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量导出窗口
                </button>
                <button
                  onClick={() => {
                    setMoreBatchOpen(false);
                    setIoMode('exportCookies');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量导出 Cookie
                </button>
                <button
                  onClick={() => {
                    setMoreBatchOpen(false);
                    setIoMode('importCookies');
                  }}
                  className="w-full text-left px-3.5 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                >
                  批量更新 Cookie
                </button>
              </div>
            )}
          </div>

          <button
            onClick={async () => {
              const t = await api.listTags().catch(() => []);
              setTags(t || []);
              setTagModalOpen(true);
            }}
            className="inline-flex items-center gap-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[12.5px] text-[#334155] hover:border-[#2563eb] hover:text-[#2563eb] transition"
          >
            <Tag className="w-3.5 h-3.5" />
            <span>标签</span>
          </button>
        </div>

        <div className="flex items-center gap-2.5">
          {currentUser.userType <= 3 && teamUsers.length > 0 && (
            <select
              value={ownerId}
              onChange={(e) => {
                setOwnerId(e.target.value);
                setPage(0);
              }}
              className="h-[34px] px-3 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white text-[12.5px] text-[#334155] focus:bg-white focus:outline-none focus:border-[#2563eb] transition"
            >
              <option value="">全部员工</option>
              {teamUsers.map((u) => (
                <option key={u.id} value={u.id}>
                  {u.username}
                  {u.name ? ` (${u.name})` : ''}
                </option>
              ))}
            </select>
          )}

          <select
            value={groupId}
            onChange={(e) => {
              setGroupId(e.target.value);
              setPage(0);
            }}
            className="h-[34px] px-3 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white text-[12.5px] text-[#334155] focus:bg-white focus:outline-none focus:border-[#2563eb] transition"
          >
            <option value="">全部分组</option>
            {groups.map((g) => (
              <option key={g.id} value={g.id}>
                {g.groupName} ({g.profileCount})
              </option>
            ))}
          </select>

          <div className="relative flex items-center">
            <input
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  setPage(0);
                  loadList();
                }
              }}
              placeholder="直接搜索名称、序号、IP或备注"
              className="w-[248px] h-[34px] pl-3.5 pr-9 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white focus:bg-white text-[12.5px] text-[#1f2937] placeholder:text-[#94a3b8] focus:outline-none focus:border-[#2563eb] transition"
            />
            <button
              onClick={() => {
                setPage(0);
                loadList();
              }}
              className="absolute right-2.5 text-[#64748b] hover:text-[#2563eb]"
            >
              <Search className="w-4 h-4" />
            </button>
          </div>
        </div>
      </div>

      {/* Row 2: Filter tabs (全部 / 自建 / 已打开 / 分享 / 查看分组) + Right icon toolbar */}
      <div className="px-5 border-b border-[#f0f4fa] flex items-center justify-between">
        <div className="flex items-center gap-6 text-[13px]">
          {(
            [
              ['all', '全部'],
              ['mine', '自建'],
              ['favorite', '常用'],
              ['opened', '已打开'],
              ['shared', '分享'],
            ] as const
          ).map(([k, label]) => (
            <button
              key={k}
              onClick={() => {
                setFilterTab(k);
                setPage(0);
              }}
              className={`relative py-2.5 font-medium transition ${
                filterTab === k ? 'text-[#2563eb] font-semibold' : 'text-[#64748b] hover:text-[#2563eb]'
              }`}
            >
              {label}
              {filterTab === k && (
                <span className="absolute left-1/2 -translate-x-1/2 bottom-0 w-5 h-[2.5px] bg-[#2563eb] rounded-full" />
              )}
            </button>
          ))}

          <button
            onClick={() => setShowGroupBar((v) => !v)}
            className={`inline-flex items-center gap-1.5 py-2.5 text-[12.5px] transition ${
              showGroupBar || groupId ? 'text-[#2563eb] font-medium' : 'text-[#64748b] hover:text-[#2563eb]'
            }`}
          >
            <FolderOpen className="w-3.5 h-3.5" />
            <span>查看分组</span>
          </button>
        </div>

        {/* Right icon toolbar */}
        <div className="flex items-center gap-1 text-[#56647a]">
          <button
            onClick={handleFlexArrange}
            title="一键自适应宫格排列已打开窗口"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#eef4ff] hover:text-[#2468f2]"
          >
            <LayoutGrid className="w-4 h-4" />
          </button>
          <button
            onClick={() => setArrangeModalOpen(true)}
            title="自定义排列窗口"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#eef4ff] hover:text-[#2468f2]"
          >
            <SlidersHorizontal className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleBatchClearCookies(selectedIds)}
            title="清除选中窗口Cookie"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#eef4ff] hover:text-[#2468f2]"
          >
            <Cookie className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleBatchClearCache(selectedIds)}
            title="清理选中窗口缓存"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#eef4ff] hover:text-[#2468f2]"
          >
            <Eraser className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleMoveToRecycle(selectedIds)}
            title="删除选中窗口至回收站"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-red-50 hover:text-red-500"
          >
            <Trash2 className="w-4 h-4" />
          </button>
          {hasPerm('recycle:list') && onOpenRecycle && (
            <button
              onClick={onOpenRecycle}
              title="窗口回收站"
              className="h-7 px-2 inline-flex items-center gap-1 rounded border border-[#dce4f2] bg-white text-[12px] text-[#475569] hover:border-[#2468f2] hover:text-[#2468f2]"
            >
              <span>回收站</span>
            </button>
          )}
          <button
            onClick={loadList}
            title="刷新列表"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#eef4ff] hover:text-[#2468f2]"
          >
            <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Optional collapsible quick group pills bar */}
      {showGroupBar && (
        <div className="px-4 py-2 bg-[#f8faff] border-b border-[#edf2fa] flex items-center gap-2 flex-wrap text-[12px]">
          <button
            onClick={() => {
              setGroupId('');
              setPage(0);
            }}
            className={`px-2.5 py-1 rounded-full transition ${
              groupId === ''
                ? 'bg-[#2468f2] text-white'
                : 'bg-white border border-[#dce4f2] text-[#475569] hover:border-[#2468f2]'
            }`}
          >
            全部
          </button>
          {groups.map((g) => (
            <button
              key={g.id}
              onClick={() => {
                setGroupId(g.id);
                setPage(0);
              }}
              className={`px-2.5 py-1 rounded-full transition ${
                groupId === g.id
                  ? 'bg-[#2468f2] text-white'
                  : 'bg-white border border-[#dce4f2] text-[#475569] hover:border-[#2468f2]'
              }`}
            >
              {g.groupName} ({g.profileCount})
            </button>
          ))}
        </div>
      )}

      {/* Main Data Table */}
      <div className="flex-1 overflow-auto">
        <table className="w-full border-collapse text-left">
          <thead className="sticky top-0 z-10 bg-[#f7f9fc] text-[#64748b] text-[12px] border-b border-[#eff3f9]">
            <tr>
              <th className="w-10 py-3 pl-5 pr-2">
                <input
                  type="checkbox"
                  checked={allChecked}
                  onChange={toggleAll}
                  className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                />
              </th>
              <th
                onClick={() => toggleSort('seq')}
                className="w-16 py-3 px-2 font-medium cursor-pointer hover:text-[#2563eb]"
              >
                <span className="inline-flex items-center gap-1">
                  序号 <ArrowUpDown className="w-3 h-3 opacity-60" />
                </span>
              </th>
              <th className="w-24 py-3 px-2 font-medium">分组</th>
              <th className="min-w-[140px] py-3 px-2 font-medium">窗口名称</th>
              <th className="min-w-[180px] py-3 px-2 font-medium">代理IP</th>
              <th className="min-w-[120px] py-3 px-2 font-medium">备注</th>
              <th
                onClick={() => toggleSort('createdTime')}
                className="w-32 py-3 px-2 font-medium cursor-pointer hover:text-[#2563eb]"
              >
                <span className="inline-flex items-center gap-1">
                  创建时间 <ArrowUpDown className="w-3 h-3 opacity-60" />
                </span>
              </th>
              <th className="w-24 py-3 px-2 font-medium">配置</th>
              <th className="w-36 py-3 px-2 font-medium">打开</th>
              <th
                onClick={() => toggleSort('lastOpenTime')}
                className="w-32 py-3 px-2 font-medium cursor-pointer hover:text-[#2563eb]"
              >
                <span className="inline-flex items-center gap-1">
                  最近打开时间 <ArrowUpDown className="w-3 h-3 opacity-60" />
                </span>
              </th>
            </tr>
          </thead>

          <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
            {list.length === 0 ? (
              <tr>
                <td colSpan={10} className="py-24 text-center">
                  {loading ? (
                    <span className="text-[#94a3b8]">正在加载窗口列表...</span>
                  ) : (
                    <div className="inline-flex flex-col items-center gap-3">
                      <div className="w-12 h-12 rounded-2xl bg-[#f1f6ff] flex items-center justify-center text-[#2563eb]">
                        <Monitor className="w-6 h-6" />
                      </div>
                      <div className="text-[13.5px] text-[#64748b]">暂无浏览器窗口</div>
                      <button
                        onClick={() => {
                          setEditingProfile(null);
                          setProfileModalOpen(true);
                        }}
                        className="inline-flex items-center gap-1.5 h-[32px] px-3.5 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12.5px] font-medium hover:bg-[#e0ecff] transition"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        <span>立即创建窗口</span>
                      </button>
                    </div>
                  )}
                </td>
              </tr>
            ) : (
              list.map((item) => {
                const isSelected = selectedIds.includes(item.id);
                const openMsg = openingMessages[item.id];
                return (
                  <tr
                    key={item.id}
                    className={`transition hover:bg-[#f7faff] ${isSelected ? 'bg-[#f0f6ff]' : ''}`}
                  >
                    <td className="py-3.5 pl-5 pr-2">
                      <input
                        type="checkbox"
                        checked={isSelected}
                        onChange={() => toggleOne(item.id)}
                        className="rounded border-[#cbd5e1] accent-[#2468f2] cursor-pointer"
                      />
                    </td>
                    <td className="py-2.5 px-2 font-mono text-[#475569]">{item.seq}</td>
                    <td className="py-2.5 px-2">
                      {item.groupName ? (
                        <span className="inline-block max-w-[90px] truncate text-[#334155]">
                          {item.groupName}
                        </span>
                      ) : (
                        <span className="text-[#94a3b8]">-</span>
                      )}
                    </td>
                    <td className="py-2.5 px-2">
                      <div className="flex items-center gap-1.5">
                        <button
                          onClick={async () => {
                            await api.setBrowsersFavorite([item.id], !item.isFavorite);
                            await loadList();
                          }}
                          title={item.isFavorite ? '取消常用' : '设为常用'}
                          className={`shrink-0 ${item.isFavorite ? 'text-amber-400' : 'text-[#cbd5e1] hover:text-amber-400'}`}
                        >
                          <Star className={`w-3.5 h-3.5 ${item.isFavorite ? 'fill-amber-400' : ''}`} />
                        </button>
                        {item.status === 1 && (
                          <span className="w-2 h-2 rounded-full bg-emerald-500 shrink-0" title="运行中" />
                        )}
                        <span className="font-medium text-[#1f2937] truncate max-w-[160px]" title={item.name}>
                          {item.name}
                        </span>
                        {item.isShared && (
                          <span className="px-1.5 py-[1px] rounded bg-purple-50 text-purple-600 border border-purple-200 text-[10px]">
                            分享
                          </span>
                        )}
                        {item.faSecretKey && (
                          <button
                            onClick={async () => {
                              try {
                                const r = await api.generateTotp(item.faSecretKey!);
                                navigator.clipboard?.writeText(r.code);
                                onNotify(`#${item.seq} 2FA 码：${r.code}（剩余 ${r.remainingSeconds}s，已复制）`, 'success');
                              } catch (err: unknown) {
                                onNotify(String((err as Error).message || err), 'error');
                              }
                            }}
                            title="点击一键复制实时 2FA 验证码"
                            className="px-1.5 py-[1px] rounded bg-emerald-50 text-emerald-700 border border-emerald-200 text-[10px] hover:bg-emerald-100"
                          >
                            2FA
                          </button>
                        )}
                      </div>
                      {item.ownerName && currentUser.userType <= 3 && (
                        <div className="text-[11px] text-[#94a3b8] mt-0.5">归属：{item.ownerName}</div>
                      )}
                      {openMsg && item.status === 2 && (
                        <div className="text-[11px] text-[#2468f2] truncate max-w-[200px] mt-0.5">
                          {openMsg}
                        </div>
                      )}
                    </td>
                    <td className="py-2.5 px-2">
                      {item.proxyType === 'noproxy' || !item.host ? (
                        <div>
                          <div className="flex items-center gap-1.5 text-[#475569]">
                            <span className="inline-flex items-center justify-center w-5 h-5 rounded bg-[#edf3ff] text-[#2468f2] text-[10px] font-semibold">
                              直
                            </span>
                            <span>{item.lastIp || '直连本地'}</span>
                          </div>
                          {item.lastCountry && (
                            <div className="text-[11px] text-[#94a3b8] pl-6">
                              {item.lastCountry}
                              {item.lastCountryCode ? `(${item.lastCountryCode})` : ''}
                            </div>
                          )}
                        </div>
                      ) : (
                        <div>
                          <div className="flex items-center gap-1.5 text-[#1f2937]">
                            <span className="inline-flex items-center justify-center px-1 h-4 rounded bg-amber-500 text-white text-[10px] font-semibold uppercase">
                              {item.proxyType === 'socks5' ? 'S5' : item.proxyType.slice(0, 2)}
                            </span>
                            <span className="font-mono text-[12px]">
                              {item.lastIp || `${item.host}:${item.port}`}
                            </span>
                          </div>
                          <div className="text-[11px] text-[#94a3b8] pl-7 truncate max-w-[180px]">
                            {item.lastCountry
                              ? `${item.lastCountry}${item.lastCountryCode ? `(${item.lastCountryCode})` : ''}`
                              : `${item.host}:${item.port}`}
                          </div>
                        </div>
                      )}
                    </td>
                    <td className="py-2.5 px-2">
                      <span className="text-[#64748b] truncate block max-w-[140px]" title={item.remark}>
                        {item.remark || '-'}
                      </span>
                    </td>
                    <td className="py-2.5 px-2 text-[#64748b] text-[12px]">
                      {formatShortTime(item.createdTime)}
                    </td>
                    <td className="py-2.5 px-2">
                      <div
                        className="inline-flex items-center gap-1.5 text-[12px] text-[#475569]"
                        title={`${item.browserFingerPrint.osName} · ${item.browserFingerPrint.brand} ${item.browserFingerPrint.coreVersion} · Seed ${item.browserFingerPrint.seed}`}
                      >
                        {renderOsIcon(item.browserFingerPrint.osName)}
                        <span>{item.browserFingerPrint.coreVersion}</span>
                      </div>
                    </td>
                    <td className="py-2.5 px-2">
                      <div className="relative flex items-center gap-1">
                        {item.status === 1 ? (
                          <>
                            <button
                              onClick={() => handleCloseBrowser(item)}
                              className="inline-flex items-center gap-1 h-[28px] px-3 rounded bg-emerald-500 text-white text-[12px] font-medium hover:bg-emerald-600 transition"
                            >
                              关闭
                            </button>
                            <button
                              onClick={() => api.bringToFront(item.id).catch(() => {})}
                              title="置顶显示该浏览器窗口"
                              className="w-7 h-7 flex items-center justify-center rounded text-[#2468f2] hover:bg-[#eef4ff]"
                            >
                              <ExternalLink className="w-3.5 h-3.5" />
                            </button>
                          </>
                        ) : item.status === 2 ? (
                          <button
                            onClick={() => api.stopOpeningBrowser(item.id)}
                            className="inline-flex items-center gap-1 h-[28px] px-2.5 rounded bg-[#6b9bff] text-white text-[12px]"
                          >
                            <Loader2 className="w-3 h-3 animate-spin" />
                            启动中
                          </button>
                        ) : (
                          <button
                            onClick={() => handleOpenBrowser(item)}
                            className="inline-flex items-center gap-1 h-[28px] px-3.5 rounded bg-[#2468f2] text-white text-[12px] font-medium hover:bg-[#1d56d8] transition"
                          >
                            打开
                          </button>
                        )}

                        {/* Three-dot action menu */}
                        <div className="relative" ref={menuOpenId === item.id ? menuRef : null}>
                          <button
                            onClick={() => setMenuOpenId(menuOpenId === item.id ? null : item.id)}
                            className="w-6 h-7 flex items-center justify-center rounded text-[#64748b] hover:bg-[#eef4ff] hover:text-[#2468f2]"
                          >
                            <MoreVertical className="w-4 h-4" />
                          </button>
                          {menuOpenId === item.id && (
                            <div className="absolute right-0 top-8 z-30 w-32 rounded-lg bg-white border border-[#e2e8f0] shadow-lg py-1 text-[12px]">
                              <button
                                onClick={() => {
                                  setMenuOpenId(null);
                                  setEditingProfile(item);
                                  setProfileModalOpen(true);
                                }}
                                className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                              >
                                编辑窗口
                              </button>
                              <button
                                onClick={async () => {
                                  setMenuOpenId(null);
                                  await api.randomFingerprint(item.browserFingerPrint.osName, item.id);
                                  await loadList();
                                  onNotify('已更换随机指纹', 'success');
                                }}
                                className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                              >
                                随机新指纹
                              </button>
                              <button
                                onClick={() => {
                                  setMenuOpenId(null);
                                  handleDuplicate(item);
                                }}
                                className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                              >
                                复制窗口
                              </button>
                              <button
                                onClick={() => {
                                  setMenuOpenId(null);
                                  handleBatchClearCache([item.id]);
                                }}
                                className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                              >
                                清理缓存
                              </button>
                              <button
                                onClick={() => {
                                  setMenuOpenId(null);
                                  handleBatchClearCookies([item.id]);
                                }}
                                className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                              >
                                清除窗口Cookie
                              </button>
                              {hasPerm('browser:share') && (
                                <button
                                  onClick={() => {
                                    setMenuOpenId(null);
                                    openShareModal(item);
                                  }}
                                  className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                                >
                                  分享窗口
                                </button>
                              )}
                              {hasPerm('browser:transform') && (
                                <button
                                  onClick={() => {
                                    setMenuOpenId(null);
                                    setTransferTarget(item);
                                    setTransferUsername('');
                                    setTransferGroupId('');
                                  }}
                                  className="w-full text-left px-3 py-1.5 hover:bg-[#f5f8ff] text-[#334155]"
                                >
                                  转移窗口
                                </button>
                              )}
                              <div className="my-1 border-t border-[#f1f5f9]" />
                              {(hasPerm('browser:delete:recycle') || hasPerm('browser:delete:forever')) && (
                                <button
                                  onClick={() => {
                                    setMenuOpenId(null);
                                    handleMoveToRecycle([item.id]);
                                  }}
                                  className="w-full text-left px-3 py-1.5 hover:bg-amber-50 text-amber-600"
                                >
                                  移至回收站
                                </button>
                              )}
                              {hasPerm('browser:delete:forever') && (
                                <button
                                  onClick={() => {
                                    setMenuOpenId(null);
                                    handleBatchDeleteForever([item.id]);
                                  }}
                                  className="w-full text-left px-3 py-1.5 hover:bg-red-50 text-red-500"
                                >
                                  彻底删除
                                </button>
                              )}
                            </div>
                          )}
                        </div>
                      </div>
                    </td>
                    <td className="py-2.5 px-2 text-[#64748b] text-[12px]">
                      {formatShortTime(item.lastOpenTime)}
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {/* Bottom Footer Bar: Batch Icon Bar (Left) + Pagination (Right) — 1:1 match to screenshot */}
      <div className="px-4 py-2.5 border-t border-[#edf2fa] bg-[#fafcff] flex items-center justify-between text-[12px] text-[#64748b]">
        <div className="flex items-center gap-1.5">
          {selectedIds.length > 0 && (
            <span className="px-2 py-0.5 rounded bg-[#e8f0ff] text-[#2468f2] font-medium mr-1">
              已选 {selectedIds.length} 项
            </span>
          )}
          <button
            onClick={handleBatchOpen}
            title="批量打开选中窗口"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <Play className="w-4 h-4" />
          </button>
          <button
            onClick={handleBatchClose}
            title="批量关闭窗口"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <Square className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => {
              if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
              setBatchGroupTarget(groups[0]?.id || '');
              setBatchGroupOpen(true);
            }}
            title="批量修改分组"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <FolderInput className="w-4 h-4" />
          </button>
          <button
            onClick={() => {
              if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
              setBatchProxyId(proxies[0]?.id || '');
              setBatchProxyOpen(true);
            }}
            title="批量修改代理IP"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <Globe className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleBatchClearCookies(selectedIds)}
            title="批量清除Cookie"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <Cookie className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleBatchClearCache(selectedIds)}
            title="批量清理缓存"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-[#e8f0ff] hover:text-[#2468f2]"
          >
            <Eraser className="w-4 h-4" />
          </button>
          <button
            onClick={() => handleMoveToRecycle(selectedIds)}
            title="批量移至回收站"
            className="w-7 h-7 flex items-center justify-center rounded hover:bg-red-50 hover:text-red-500"
          >
            <Trash2 className="w-4 h-4" />
          </button>
        </div>

        {/* Right pagination matching BitBrowser: 共 N 条 | 10条/页 | < 1 > | 前往 1 页 */}
        <div className="flex items-center gap-2.5">
          <span>共 {total} 条</span>
          <select
            value={pageSize}
            onChange={(e) => {
              setPageSize(Number(e.target.value));
              setPage(0);
            }}
            className="h-7 px-2 rounded border border-[#dce4f2] bg-white text-[#334155]"
          >
            {[10, 20, 50, 100].map((s) => (
              <option key={s} value={s}>
                {s}条/页
              </option>
            ))}
          </select>

          <div className="flex items-center gap-1">
            <button
              disabled={page <= 0}
              onClick={() => setPage((p) => Math.max(0, p - 1))}
              className="w-7 h-7 flex items-center justify-center rounded border border-[#dce4f2] bg-white disabled:opacity-40 hover:border-[#2468f2]"
            >
              <ChevronLeft className="w-3.5 h-3.5" />
            </button>
            <span className="px-2.5 py-1 rounded bg-[#2468f2] text-white font-medium">
              {page + 1}
            </span>
            <span className="text-[#94a3b8]">/ {totalPages}</span>
            <button
              disabled={page + 1 >= totalPages}
              onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
              className="w-7 h-7 flex items-center justify-center rounded border border-[#dce4f2] bg-white disabled:opacity-40 hover:border-[#2468f2]"
            >
              <ChevronRight className="w-3.5 h-3.5" />
            </button>
          </div>

          <div className="flex items-center gap-1">
            <span>前往</span>
            <input
              value={jumpPage}
              onChange={(e) => setJumpPage(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  const n = Math.max(1, Math.min(totalPages, Number(jumpPage) || 1));
                  setPage(n - 1);
                  setJumpPage(String(n));
                }
              }}
              className="w-10 h-7 px-1.5 text-center rounded border border-[#dce4f2] bg-white"
            />
            <span>页</span>
          </div>
        </div>
      </div>

      {/* Modals */}
      <ProfileModal
        open={profileModalOpen}
        editing={editingProfile}
        groups={groups}
        proxies={proxies}
        onClose={() => setProfileModalOpen(false)}
        onSaved={() => {
          onStatsChange();
          loadList();
        }}
        onNotify={onNotify}
      />

      <WindowArrangeModal
        open={arrangeModalOpen}
        onClose={() => setArrangeModalOpen(false)}
        onNotify={onNotify}
      />

      {/* Batch Change Group Mini Modal */}
      {batchGroupOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[380px] rounded-xl bg-white shadow-xl border border-[#e5ebf5] p-5 space-y-4">
            <div className="font-semibold text-[14px]">批量修改分组（{selectedIds.length} 个窗口）</div>
            <select
              value={batchGroupTarget}
              onChange={(e) => setBatchGroupTarget(e.target.value)}
              className="w-full h-9 px-3 rounded-md border border-[#d6dfee] bg-white"
            >
              <option value="">移出分组（默认无分组）</option>
              {groups.map((g) => (
                <option key={g.id} value={g.id}>
                  {g.groupName}
                </option>
              ))}
            </select>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setBatchGroupOpen(false)}
                className="px-3.5 py-1.5 rounded-md border border-[#d6dfee]"
              >
                取消
              </button>
              <button
                onClick={async () => {
                  await api.batchUpdateGroup(selectedIds, batchGroupTarget);
                  setBatchGroupOpen(false);
                  onStatsChange();
                  await loadList();
                  onNotify('分组已批量更新', 'success');
                }}
                className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white"
              >
                确定
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Batch Change Proxy Mini Modal */}
      {batchProxyOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[420px] rounded-xl bg-white shadow-xl border border-[#e5ebf5] p-5 space-y-4">
            <div className="font-semibold text-[14px]">批量绑定代理 IP（{selectedIds.length} 个窗口）</div>
            <select
              value={batchProxyId}
              onChange={(e) => setBatchProxyId(e.target.value)}
              className="w-full h-9 px-3 rounded-md border border-[#d6dfee] bg-white"
            >
              <option value="">改为直连（不使用代理）</option>
              {proxies.map((p) => (
                <option key={p.id} value={p.id}>
                  [{p.proxyType.toUpperCase()}] {p.host}:{p.port}
                  {p.countryName ? ` - ${p.countryName}` : ''}
                </option>
              ))}
            </select>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setBatchProxyOpen(false)}
                className="px-3.5 py-1.5 rounded-md border border-[#d6dfee]"
              >
                取消
              </button>
              <button
                onClick={async () => {
                  if (!batchProxyId) {
                    await api.batchUpdateProxy({
                      ids: selectedIds,
                      proxyMethod: 2,
                      proxyType: 'noproxy',
                    });
                  } else {
                    await api.batchUpdateProxy({
                      ids: selectedIds,
                      proxyMethod: 3,
                      proxyId: batchProxyId,
                      proxyType: 'socks5',
                    });
                  }
                  setBatchProxyOpen(false);
                  onStatsChange();
                  await loadList();
                  onNotify('代理配置已批量更新', 'success');
                }}
                className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white"
              >
                确定
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Share Window Modal (1:1 BitBrowser 分享窗口) */}
      {shareTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[460px] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] p-5 space-y-4 text-[13px]">
            <div className="font-semibold text-[15px] text-[#1e293b]">
              分享窗口（#{shareTarget.seq} {shareTarget.name}）
            </div>
            <p className="text-[12px] text-[#64748b]">
              可以分享窗口给同团队成员共同使用，选择成员后点击「添加」即可。
            </p>
            <div className="flex items-center gap-2">
              <select
                value={shareUsername}
                onChange={(e) => setShareUsername(e.target.value)}
                className="flex-1 h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
              >
                <option value="">请选择要分享的团队成员</option>
                {teamUsers
                  .filter((u) => u.id !== currentUser.id)
                  .map((u) => (
                    <option key={u.id} value={u.username}>
                      {u.username} {u.name ? `(${u.name})` : ''}
                    </option>
                  ))}
              </select>
              <button
                onClick={async () => {
                  if (!shareUsername) return onNotify('请选择团队成员', 'error');
                  try {
                    await api.shareBrowser(shareTarget.id, shareUsername, shareRemark);
                    const updated = await api.listBrowserShares(shareTarget.id);
                    setShareList(updated || []);
                    setShareUsername('');
                    setShareRemark('');
                    onNotify('窗口分享成功', 'success');
                  } catch (e: unknown) {
                    onNotify(String((e as Error).message || e), 'error');
                  }
                }}
                className="h-9 px-4 rounded-lg bg-[#2563eb] text-white font-medium hover:bg-[#1d4ed8]"
              >
                添加
              </button>
            </div>
            <input
              value={shareRemark}
              onChange={(e) => setShareRemark(e.target.value)}
              placeholder="分享备注（选填）"
              className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
            />

            <div className="border-t border-[#f0f4fa] pt-3">
              <div className="text-[12px] font-medium text-[#475569] mb-2">已分享成员（{shareList.length}）</div>
              {shareList.length === 0 ? (
                <div className="text-[12px] text-[#94a3b8] py-3 text-center">暂未分享给任何成员</div>
              ) : (
                <div className="space-y-1.5 max-h-[150px] overflow-y-auto">
                  {shareList.map((s) => (
                    <div
                      key={s.id}
                      className="flex items-center justify-between px-3 py-1.5 rounded-lg bg-[#f8fafd] border border-[#edf2fa]"
                    >
                      <div>
                        <span className="font-medium text-[#1e293b]">{s.sharedWithUsername}</span>
                        {s.sharedWithName && <span className="ml-1.5 text-[11.5px] text-[#64748b]">({s.sharedWithName})</span>}
                        {s.remark && <span className="ml-2 text-[11px] text-[#94a3b8]">{s.remark}</span>}
                      </div>
                      <button
                        onClick={async () => {
                          await api.removeBrowserShare(s.id);
                          setShareList((prev) => prev.filter((x) => x.id !== s.id));
                          onNotify('已取消分享', 'info');
                        }}
                        className="text-[12px] text-red-500 hover:underline"
                      >
                        移除
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="flex justify-end">
              <button
                onClick={() => setShareTarget(null)}
                className="h-8 px-4 rounded-lg border border-[#d6dfee] text-[#475569]"
              >
                关闭
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Transfer Window Modal (1:1 BitBrowser 转移窗口) */}
      {transferTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[420px] rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] p-5 space-y-4 text-[13px]">
            <div className="font-semibold text-[15px] text-[#1e293b]">
              转移窗口（#{transferTarget.seq} {transferTarget.name}）
            </div>
            <p className="text-[12px] text-amber-700 bg-amber-50 border border-amber-200 rounded-lg p-2.5">
              转移窗口后，窗口归属权将完全交给目标员工，请谨慎操作。
            </p>
            <div>
              <label className="block text-[12px] text-[#475569] mb-1">转移给用户</label>
              <select
                value={transferUsername}
                onChange={(e) => setTransferUsername(e.target.value)}
                className="w-full h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
              >
                <option value="">请选择目标成员</option>
                {teamUsers.map((u) => (
                  <option key={u.id} value={u.username}>
                    {u.username} {u.name ? `(${u.name})` : ''}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-[12px] text-[#475569] mb-1">目标分组（选填）</label>
              <select
                value={transferGroupId}
                onChange={(e) => setTransferGroupId(e.target.value)}
                className="w-full h-9 px-2.5 rounded-lg border border-[#d6dfee] bg-white"
              >
                <option value="">保持原分组不变</option>
                {groups.map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.groupName}
                  </option>
                ))}
              </select>
            </div>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setTransferTarget(null)}
                className="h-9 px-4 rounded-lg border border-[#d6dfee] text-[#475569]"
              >
                取消
              </button>
              <button
                onClick={async () => {
                  if (!transferUsername) return onNotify('请选择目标成员', 'error');
                  try {
                    await api.transferBrowsers([transferTarget.id], transferUsername, transferGroupId);
                    setTransferTarget(null);
                    await loadList();
                    onStatsChange();
                    onNotify('窗口转移成功', 'success');
                  } catch (e: unknown) {
                    onNotify(String((e as Error).message || e), 'error');
                  }
                }}
                className="h-9 px-5 rounded-lg bg-[#2563eb] text-white font-medium hover:bg-[#1d4ed8]"
              >
                确认转移
              </button>
            </div>
          </div>
        </div>
      )}
      {/* Batch & Advanced Modals (Step 5) */}
      <BatchCreateModal
        open={batchCreateOpen}
        groups={groups}
        onClose={() => setBatchCreateOpen(false)}
        onSuccess={() => {
          onStatsChange();
          loadList();
        }}
        onNotify={onNotify}
      />
      <CloneWindowModal
        target={cloneTarget}
        onClose={() => setCloneTarget(null)}
        onSuccess={() => {
          onStatsChange();
          loadList();
        }}
        onNotify={onNotify}
      />
      <BatchConfigModal
        open={batchConfigOpen}
        ids={selectedIds}
        onClose={() => setBatchConfigOpen(false)}
        onSuccess={() => {
          loadList();
        }}
        onNotify={onNotify}
      />
      <ImportExportModal
        mode={ioMode}
        selectedIds={selectedIds}
        groups={groups}
        onClose={() => setIoMode('none')}
        onSuccess={() => {
          onStatsChange();
          loadList();
        }}
        onNotify={onNotify}
      />
      <TagManagerModal
        open={tagModalOpen}
        tags={tags}
        onClose={() => setTagModalOpen(false)}
        onChanged={async () => {
          const t = await api.listTags().catch(() => []);
          setTags(t || []);
        }}
        onNotify={onNotify}
      />
    </div>
  );
};
