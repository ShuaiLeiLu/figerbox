import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, Cookie, Eraser, FolderInput, Globe, Play, Plus, Square, Trash2 } from 'lucide-react';
import {
  confirmDialog,
  Menu,
  PageHeader,
  Pagination,
  RefreshButton,
  SearchBox,
  Segment,
  SelectionBar,
  type MenuEntry,
} from '../components/ui';
import { api, getAuthToken, getBackendUrl } from '../api';
import { isMyGoDesktop, openMyGoOrdinaryWindow, pendingNativeWindows } from '../desktopHost';
import type { BrowserProfile, Group, ProxyItem, UserAccount, WindowTag } from '../types';
import { ProfileModal } from '../components/windows/ProfileModal';
import { WindowArrangeModal } from '../components/windows/WindowArrangeModal';
import { WindowTable, type SortColumn } from '../components/windows/WindowTable';
import {
  BatchGroupDialog,
  BatchProxyDialog,
  GiftDialog,
  ShareDialog,
  TransferDialog,
} from '../components/windows/WindowActionDialogs';
import {
  BatchConfigModal,
  BatchCreateModal,
  CloneWindowModal,
  ImportExportModal,
  TagManagerModal,
} from '../components/windows/BatchWindowModals';
import { ExternalImportModal } from '../components/ExternalImportModal';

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
  const [pendingWindows, setPendingWindows] = useState(pendingNativeWindows);
  useEffect(() => {
    const update = () => setPendingWindows(pendingNativeWindows());
    window.addEventListener('native-opening-changed', update);
    update();
    return () => window.removeEventListener('native-opening-changed', update);
  }, []);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(50);
  const [loading, setLoading] = useState(false);

  const [filterTab, setFilterTab] = useState<'all' | 'mine' | 'favorite' | 'opened' | 'shared'>('all');
  const [batchCreateOpen, setBatchCreateOpen] = useState(false);
  const [batchCreateInitialMode, setBatchCreateInitialMode] = useState<'count' | 'text' | undefined>(undefined);
  const [cloneTarget, setCloneTarget] = useState<BrowserProfile | null>(null);
  const [batchConfigOpen, setBatchConfigOpen] = useState(false);
  const [ioMode, setIoMode] = useState<'none' | 'import' | 'batchUpdate' | 'export' | 'exportCookies' | 'importCookies'>('none');
  const [tagModalOpen, setTagModalOpen] = useState(false);
  const [tags, setTags] = useState<WindowTag[]>([]);
  const [groupId, setGroupId] = useState(initialGroupFilter);
  const [ownerId, setOwnerId] = useState(initialOwnerFilter);
  const [searchText, setSearchText] = useState('');
  const searchDraft = useRef('');
  const [keyword, setKeyword] = useState('');
  const [sortBy, setSortBy] = useState<SortColumn>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem('fingerbox_windows_sort_v1') || '{}');
      if (saved.sortBy === 'seq' || saved.sortBy === 'createdTime' || saved.sortBy === 'lastOpenTime') {
        return saved.sortBy;
      }
    } catch {}
    return 'seq';
  });
  const [sortDir, setSortDir] = useState<'desc' | 'asc'>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem('fingerbox_windows_sort_v1') || '{}');
      if (saved.sortDir === 'asc' || saved.sortDir === 'desc') {
        return saved.sortDir;
      }
    } catch {}
    return 'asc';
  });

  const [selectedIds, setSelectedIds] = useState<string[]>([]);

  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [editingProfile, setEditingProfile] = useState<BrowserProfile | null>(null);
  const [arrangeModalOpen, setArrangeModalOpen] = useState(false);
  const [externalImportOpen, setExternalImportOpen] = useState(false);

  // Batch modals
  const [batchGroupOpen, setBatchGroupOpen] = useState(false);
  const [batchProxyOpen, setBatchProxyOpen] = useState(false);

  const [shareTarget, setShareTarget] = useState<BrowserProfile | null>(null);
  const [transferTarget, setTransferTarget] = useState<BrowserProfile | null>(null);
  const [giftTargets, setGiftTargets] = useState<BrowserProfile[]>([]);

  const isPrimaryOwner = currentUser.userType === 1;
  const hasPerm = (code: string) =>
    isPrimaryOwner || currentUser.permissions.includes(code);
  const canCreateWindow = hasPerm('browser:create:single');
  const canUpdatePerm = hasPerm('browser:update:single');
  const canRecyclePerm = hasPerm('browser:delete:recycle') || hasPerm('browser:delete:forever');
  const canClearCachePerm = hasPerm('browser:clear:cache');
  const canCreateGroup = hasPerm('group:add');

  const isOwnWindow = (item: BrowserProfile) =>
    Boolean(item.ownerId) && item.ownerId === currentUser.id;
  const canEditWindow = (item: BrowserProfile) =>
    isPrimaryOwner || (canUpdatePerm && isOwnWindow(item));
  const canDeleteWindow = (item: BrowserProfile) =>
    isPrimaryOwner || (canRecyclePerm && isOwnWindow(item));
  const canShareWindow = (item: BrowserProfile) =>
    isPrimaryOwner || (hasPerm('browser:share') && isOwnWindow(item));
  const canTransferWindow = (item: BrowserProfile) =>
    isPrimaryOwner || (hasPerm('browser:transform') && isOwnWindow(item));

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

  const listQuery = useMemo(() => ({
    page,
    pageSize,
    groupId: groupId || undefined,
    ownerId: ownerId || undefined,
    scopeTab: filterTab,
    keyword: keyword || undefined,
    sortBy,
    sort: sortDir,
    opened: filterTab === 'opened',
  }), [page, pageSize, groupId, ownerId, filterTab, keyword, sortBy, sortDir]);
  const activeQuery = useRef<typeof listQuery | null>(null);
  const listRequest = useRef(0);

  useLayoutEffect(() => {
    activeQuery.current = listQuery;
    return () => {
      activeQuery.current = null;
      listRequest.current += 1;
    };
  }, [listQuery, refreshToken, currentUser.id, currentUser.teamId]);

  const loadList = useCallback(async () => {
    const query = activeQuery.current;
    if (!query) return;
    const request = ++listRequest.current;
    const session = getAuthToken();
    const backend = getBackendUrl();
    const isCurrent = () => listRequest.current === request && session === getAuthToken() && backend === getBackendUrl();
    setLoading(true);
    try {
      const res = await api.listBrowsers(query);
      if (!isCurrent()) return;
      setList(res.list || []);
      setTotal(res.totalNum || 0);
    } catch (e: unknown) {
      if (isCurrent()) onNotify(String((e as Error).message || e), 'error');
    } finally {
      if (isCurrent()) setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void loadList();
  }, [listQuery, refreshToken, currentUser.id, currentUser.teamId, loadList]);

  const toggleSort = (col: SortColumn) => {
    let nextBy: SortColumn = col;
    let nextDir: 'asc' | 'desc' = col === 'seq' ? 'asc' : 'desc';
    if (sortBy === col) {
      nextDir = sortDir === 'desc' ? 'asc' : 'desc';
    }
    setSortBy(nextBy);
    setSortDir(nextDir);
    try {
      localStorage.setItem('fingerbox_windows_sort_v1', JSON.stringify({ sortBy: nextBy, sortDir: nextDir }));
    } catch {}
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

  const handleOpenBrowser = async (item: BrowserProfile, ordinary = false) => {
    if (!isMyGoDesktop) {
      setList((prev) => prev.map((p) => (p.id === item.id ? { ...p, status: 2 } : p)));
    }
    try {
      if (ordinary) await openMyGoOrdinaryWindow(item.id);
      else await api.openBrowser(item.id);
      onStatsChange();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
      await loadList();
    }
  };

  const handleOpenOrdinary = async (item: BrowserProfile) => {
    const session = getAuthToken();
    const server = getBackendUrl();
    const accepted = await confirmDialog({
      title: `以普通模式打开「${item.name}」`,
      message: '本次使用 Chromium 的普通配置，继续使用原资料目录、代理及启动前清理设置。需要原配置时仍可使用正式版打开。',
      confirmText: '打开',
    });
    if (!accepted || session !== getAuthToken() || server !== getBackendUrl()) return;
    await handleOpenBrowser(item, true);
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

  const handleBatchClose = async (targets: string[]) => {
    if (!targets.length) return onNotify('没有正在运行的窗口', 'info');
    try {
      const { confirmed, failed, firstError } = await api.closeSelectedBrowsers(targets);
      if (failed.length) {
        onNotify(`已确认关闭 ${confirmed.length} 个窗口，${failed.length} 个未确认关闭。${firstError}`, 'error');
      } else {
        onNotify(`已确认关闭 ${confirmed.length} 个窗口`, 'success');
      }
    } catch (e) {
      notifyError(e);
    } finally {
      onStatsChange();
      await loadList();
    }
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
    const ok = await confirmDialog({
      title: `清除 ${ids.length} 个窗口的 Cookie`,
      message: '这些窗口里的登录状态会全部失效。',
      confirmText: '清除',
      danger: true,
    });
    if (!ok) return;
    try {
      const result = await api.clearBrowsersCookies(ids);
      onNotify(`已清理 ${result.count} 个窗口的 Cookie`, result.count ? 'success' : 'info');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleMoveToRecycle = async (ids: string[]) => {
    if (!ids.length) return onNotify('请选择窗口', 'info');
    if (ids.some((id) => {
      const target = list.find((x) => x.id === id);
      return target ? !canDeleteWindow(target) : !isPrimaryOwner;
    })) {
      return onNotify('无权删除他人授权窗口，仅主账号或窗口创建者可删除', 'error');
    }
    if (list.some((x) => ids.includes(x.id) && x.status === 1)) {
      return onNotify('所选窗口中包含已打开的窗口，请先关闭窗口后再进行操作', 'error');
    }
    const ok = await confirmDialog({
      title: `移至回收站（${ids.length} 个窗口）`,
      message: '移入窗口回收站后可随时恢复，如需彻底清除请在「窗口回收站」内操作。',
      confirmText: '移至回收站',
      danger: true,
    });
    if (!ok) return;
    try {
      const res = await api.recycleBrowsers(ids);
      const moved = res?.count ?? 0;
      setSelectedIds((prev) => prev.filter((x) => !ids.includes(x)));
      onStatsChange();
      await loadList();
      if (moved > 0) {
        onNotify(`已将 ${moved} 个窗口移至回收站`, 'success');
      } else {
        onNotify('未能将所选窗口移至回收站，请刷新后重试', 'error');
      }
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
      const saved = await api.saveBrowser({
        ...item,
        id: '',
        seq: 0,
        name: `${item.name} - 副本`,
        browserFingerPrint: fp,
      });
      onStatsChange();
      await loadList();
      onNotify(saved.localSaveWarning || '已复制窗口并重新随机化指纹', saved.localSaveWarning ? 'error' : 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const notifyError = (e: unknown) => onNotify(String((e as Error).message || e), 'error');

  const refreshAll = () => {
    onStatsChange();
    loadList();
  };

  const resetPage = <T,>(set: (v: T) => void) => (v: T) => {
    set(v);
    setPage(0);
  };

  const openEditor = (item: BrowserProfile | null) => {
    if (item && !canEditWindow(item)) {
      onNotify('无权编辑该窗口，被授权窗口仅支持打开使用', 'error');
      return;
    }
    if (!item && !canCreateWindow) {
      onNotify('无创建窗口权限，请联系账号管理员开通', 'error');
      return;
    }
    setEditingProfile(item);
    setProfileModalOpen(true);
  };

  const handleSetFavorite = async (ids: string[], favorite: boolean) => {
    try {
      await api.setBrowsersFavorite(ids, favorite);
      await loadList();
    } catch (e: unknown) {
      notifyError(e);
      return false;
    }
    return true;
  };

  const handleBatchFavorite = async (favorite: boolean) => {
    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
    if (await handleSetFavorite(selectedIds, favorite)) {
      onNotify(favorite ? '已设为常用窗口' : '已取消常用窗口', 'success');
    }
  };

  const handleBatchRestart = async () => {
    if (!selectedIds.length) return onNotify('请先勾选窗口', 'info');
    try {
      const { confirmed, failed, firstError } = await api.restartSelectedBrowsers(selectedIds);
      if (failed.length) {
        onNotify(`${confirmed.length} 个窗口已加入启动队列，${failed.length} 个未确认关闭。${firstError}`, 'error');
      } else {
        onNotify(`已加入启动队列，共 ${confirmed.length} 个窗口`, 'info');
      }
    } catch (e: unknown) {
      notifyError(e);
    } finally {
      onStatsChange();
      await loadList();
    }
  };

  const handlePushSync = async () => {
    if (selectedIds.length !== 1) return onNotify('请勾选 1 个窗口进行云端快照上传', 'info');
    try {
      const res = await api.pushProfileSync(selectedIds[0]);
      onNotify(`已上传云端快照（${Math.round((res.sizeBytes || 0) / 1024)} KB）`, 'success');
    } catch (e: unknown) {
      notifyError(e);
    }
  };

  const handlePullSync = async () => {
    if (selectedIds.length !== 1) return onNotify('请勾选 1 个窗口从云端拉取快照', 'info');
    try {
      const res = await api.pullProfileSync(selectedIds[0]);
      onNotify(
        res.restored > 0 ? `已从云端还原 ${res.restored} 项环境数据` : '该窗口暂无云端快照',
        res.restored > 0 ? 'success' : 'info'
      );
    } catch (e: unknown) {
      notifyError(e);
    }
  };

  const handleClone = () => {
    if (selectedIds.length !== 1) return onNotify('克隆窗口仅允许选择一个窗口', 'info');
    const found = list.find((x) => x.id === selectedIds[0]);
    if (found) setCloneTarget(found);
  };

  const handleCopyTotp = async (item: BrowserProfile) => {
    try {
      const r = await api.generateTotp(item.faSecretKey!);
      navigator.clipboard?.writeText(r.code);
      onNotify(`#${item.seq} 2FA 码：${r.code}（剩余 ${r.remainingSeconds}s，已复制）`, 'success');
    } catch (e: unknown) {
      notifyError(e);
    }
  };

  const handleInlineChangeGroup = async (item: BrowserProfile, newGroupId: string) => {
    if (!canEditWindow(item)) {
      onNotify('无权编辑该窗口，被授权窗口仅支持打开使用', 'error');
      return;
    }
    const targetName = newGroupId ? groups.find((g) => g.id === newGroupId)?.groupName || '' : '';
    const prevList = list;
    setList((curr) =>
      curr.map((row) =>
        row.id === item.id ? { ...row, groupId: newGroupId, groupName: targetName } : row
      )
    );
    try {
      await api.batchUpdateGroup([item.id], newGroupId);
      onNotify(`#${item.seq} 已移至「${targetName || '默认分组'}」`, 'success');
      onStatsChange();
      if (groupId && groupId !== newGroupId) {
        loadList().catch(() => {});
      }
    } catch (e: unknown) {
      setList(prevList);
      notifyError(e);
    }
  };

  const handleQuickCreateGroup = async (item: BrowserProfile, groupName: string) => {
    if (!canEditWindow(item) || !canCreateGroup) {
      onNotify('无权编辑该窗口或新建分组', 'error');
      return;
    }
    try {
      const existing = groups.find((g) => g.groupName.trim().toLowerCase() === groupName.trim().toLowerCase());
      const created = existing || (await api.addGroup({ groupName: groupName.trim(), sortNum: 0, remark: '' }));
      await api.batchUpdateGroup([item.id], created.id);
      setList((curr) =>
        curr.map((row) =>
          row.id === item.id ? { ...row, groupId: created.id, groupName: created.groupName } : row
        )
      );
      onNotify(`#${item.seq} 已移至分组「${created.groupName}」`, 'success');
      onStatsChange();
    } catch (e: unknown) {
      notifyError(e);
    }
  };

  const handleInlineUpdateRemark = async (item: BrowserProfile, remark: string) => {
    if (!canEditWindow(item)) {
      onNotify('无权编辑该窗口，被授权窗口仅支持打开使用', 'error');
      return;
    }
    const prevList = list;
    setList((curr) => curr.map((row) => (row.id === item.id ? { ...row, remark } : row)));
    try {
      await api.batchUpdateRemarkMode([item.id], remark, false);
      onNotify(remark ? `#${item.seq} 备注已更新` : `#${item.seq} 备注已清空`, 'success');
    } catch (e: unknown) {
      setList(prevList);
      notifyError(e);
    }
  };

  const handleRandomFingerprint = async (item: BrowserProfile) => {
    if (!canEditWindow(item)) {
      onNotify('无权编辑该窗口，被授权窗口仅支持打开使用', 'error');
      return;
    }
    try {
      await api.randomFingerprint(item.browserFingerPrint.osName, item.id);
      await loadList();
      onNotify('已更换随机指纹', 'success');
    } catch (e: unknown) {
      notifyError(e);
    }
  };

  const openTagManager = async () => {
    const t = await api.listTags().catch(() => []);
    setTags(t || []);
    setTagModalOpen(true);
  };

  const single = selectedIds.length === 1;
  const selectedItems = useMemo(
    () => list.filter((x) => selectedIds.includes(x.id)),
    [list, selectedIds]
  );
  const allSelectedEditable =
    selectedIds.length > 0 &&
    selectedItems.length === selectedIds.length &&
    selectedItems.every(canEditWindow);
  const allSelectedDeletable =
    selectedIds.length > 0 &&
    selectedItems.length === selectedIds.length &&
    selectedItems.every(canDeleteWindow);
  const allSelectedTransferable =
    selectedIds.length > 0 &&
    selectedItems.length === selectedIds.length &&
    selectedItems.every(canTransferWindow);

  const headerBatchMenuItems: MenuEntry[] = [
    canCreateWindow && {
      label: '批量创建窗口',
      onSelect: () => {
        setBatchCreateInitialMode(undefined);
        setBatchCreateOpen(true);
      },
    },
    canCreateWindow && { label: '批量导入 (CSV / TXT)', onSelect: () => setIoMode('import') },
    canCreateWindow && { label: '从其他指纹浏览器导入…', onSelect: () => setExternalImportOpen(true) },
    canCreateWindow && canUpdatePerm && 'divider',
    canUpdatePerm && { label: '批量更新窗口信息', onSelect: () => setIoMode('batchUpdate') },
  ];
  const hasHeaderBatchMenu = headerBatchMenuItems.some((item) => Boolean(item) && item !== 'divider');

  const rowMenu = (item: BrowserProfile): MenuEntry[] => {
    const editable = canEditWindow(item);
    const deletable = canDeleteWindow(item);
    const shareable = canShareWindow(item);
    const transferable = canTransferWindow(item);
    const primaryItems: MenuEntry[] = [
      editable && { label: '编辑窗口', onSelect: () => openEditor(item) },
      editable && { label: '随机新指纹', onSelect: () => handleRandomFingerprint(item) },
      canCreateWindow && { label: '复制窗口', onSelect: () => handleDuplicate(item) },
      canClearCachePerm && { label: '清理缓存', onSelect: () => handleBatchClearCache([item.id]) },
      (canClearCachePerm || editable) && { label: '清除 Cookie', onSelect: () => handleBatchClearCookies([item.id]) },
      shareable && { label: '分享窗口', onSelect: () => setShareTarget(item) },
      transferable && { label: '转移窗口（团队内）', onSelect: () => setTransferTarget(item) },
      transferable && { label: '赠送窗口（全局）', onSelect: () => setGiftTargets([item]) },
    ];
    const hasPrimary = primaryItems.some(Boolean);
    return [
      ...primaryItems,
      hasPrimary && deletable && 'divider',
      deletable && { label: '移至回收站', danger: true, onSelect: () => handleMoveToRecycle([item.id]) },
    ];
  };

  return (
    <div className="page">
      <PageHeader
        title="浏览器窗口"
        tabs={
          <Segment
            label="窗口范围"
            value={filterTab}
            onChange={resetPage(setFilterTab)}
            options={[
              ['all', '全部'],
              ['mine', '自建'],
              ['favorite', '常用'],
              ['opened', '已打开'],
              ['shared', '分享'],
            ]}
          />
        }
      >
        {hasHeaderBatchMenu && (
          <Menu width={184} items={headerBatchMenuItems}>
            <span>批量与导入</span>
            <ChevronDown className="w-4 h-4" />
          </Menu>
        )}
        {canCreateWindow && (
          <button onClick={() => openEditor(null)} className="btn btn-primary">
            <Plus className="w-4 h-4" />
            <span>创建窗口</span>
          </button>
        )}
      </PageHeader>

      <div className="toolbar">
        <div className="flex items-center gap-2 flex-wrap">
          <SearchBox
            value={searchText}
            onChange={(value) => {
              searchDraft.current = value;
              setSearchText(value);
            }}
            onSearch={() => {
              const nextKeyword = searchDraft.current.trim();
              if (page === 0 && nextKeyword === keyword) {
                void loadList();
              } else {
                setKeyword(nextKeyword);
                setPage(0);
              }
            }}
            placeholder="搜索名称、序号、IP 或备注"
            className="w-64 max-lg:w-40"
          />
          <select
            value={groupId}
            onChange={(e) => resetPage(setGroupId)(e.target.value)}
            aria-label="分组"
            className="field max-w-[168px] max-lg:max-w-[112px]"
          >
            <option value="">全部分组</option>
            {groups.map((g) => (
              <option key={g.id} value={g.id}>
                {g.groupName} ({g.profileCount})
              </option>
            ))}
          </select>
          {currentUser.userType <= 3 && teamUsers.length > 0 && (
            <select
              value={ownerId}
              onChange={(e) => resetPage(setOwnerId)(e.target.value)}
              aria-label="员工"
              className="field max-w-[168px] max-lg:max-w-[112px]"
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
        </div>
        <div className="flex items-center gap-2">
          <Menu
            width={176}
            items={[
              { label: '自动平铺已打开窗口', onSelect: handleFlexArrange },
              { label: '自定义排列…', onSelect: () => setArrangeModalOpen(true) },
              'divider',
              {
                label: '关闭本页运行中的窗口',
                disabled: !list.some((x) => x.status === 1),
                onSelect: () => handleBatchClose(list.filter((x) => x.status === 1).map((x) => x.id)),
              },
            ]}
          >
            <span>排列</span>
            <ChevronDown className="w-4 h-4" />
          </Menu>
          <Menu
            width={160}
            items={[
              (canUpdatePerm || canCreateWindow) && { label: '标签管理', onSelect: openTagManager },
              hasPerm('recycle:list') && onOpenRecycle && { label: '窗口回收站', onSelect: onOpenRecycle },
              ((canUpdatePerm || canCreateWindow) || (hasPerm('recycle:list') && Boolean(onOpenRecycle))) && 'divider',
              { label: '导出窗口', onSelect: () => setIoMode('export') },
              { label: '导出 Cookie', onSelect: () => setIoMode('exportCookies') },
              canUpdatePerm && { label: '更新 Cookie', onSelect: () => setIoMode('importCookies') },
            ]}
          >
            <span>更多</span>
            <ChevronDown className="w-4 h-4" />
          </Menu>
          <RefreshButton loading={loading} onClick={loadList} />
        </div>
      </div>

      <WindowTable
        list={pendingWindows.size ? list.map(item => pendingWindows.has(item.id) && item.status === 0 ? { ...item, status: 2 } : item) : list}
        groups={groups}
        loading={loading}
        filtered={filterTab !== 'all' || Boolean(groupId || ownerId || keyword)}
        showOwner={currentUser.userType <= 3}
        canCreate={canCreateWindow}
        canCreateGroup={canCreateGroup}
        canEdit={canEditWindow}
        selectedIds={selectedIds}
        sortBy={sortBy}
        sortDir={sortDir}
        openingMessages={openingMessages}
        nativeProgress={pendingWindows}
        onSort={toggleSort}
        onToggleAll={toggleAll}
        onToggleOne={toggleOne}
        onCreate={() => openEditor(null)}
        onEdit={(item) => openEditor(item)}
        onChangeGroup={handleInlineChangeGroup}
        onQuickCreateGroup={handleQuickCreateGroup}
        onUpdateRemark={handleInlineUpdateRemark}
        onOpen={handleOpenBrowser}
        onClose={handleCloseBrowser}
        onStopOpening={(item) => api.stopOpeningBrowser(item.id).catch(notifyError)}
        onBringToFront={(item) => api.bringToFront(item.id).catch(notifyError)}
        onToggleFavorite={(item) => handleSetFavorite([item.id], !item.isFavorite)}
        onCopyTotp={handleCopyTotp}
        rowMenu={rowMenu}
      />

      <SelectionBar count={selectedIds.length} unit="个窗口" onClear={() => setSelectedIds([])}>
        <button onClick={handleBatchOpen} className="btn btn-pearl">
          <Play className="w-4 h-4" />
          <span>打开</span>
        </button>
        <button onClick={() => handleBatchClose(selectedIds)} className="btn btn-pearl">
          <Square className="w-4 h-4" />
          <span>关闭</span>
        </button>
        {allSelectedEditable && (
          <button onClick={() => setBatchGroupOpen(true)} className="btn btn-pearl">
            <FolderInput className="w-4 h-4" />
            <span>分组</span>
          </button>
        )}
        {allSelectedEditable && (
          <button onClick={() => setBatchProxyOpen(true)} className="btn btn-pearl">
            <Globe className="w-4 h-4" />
            <span>代理</span>
          </button>
        )}
        {(canClearCachePerm || allSelectedEditable) && (
          <button onClick={() => handleBatchClearCookies(selectedIds)} className="btn btn-pearl">
            <Cookie className="w-4 h-4" />
            <span>清 Cookie</span>
          </button>
        )}
        {canClearCachePerm && (
          <button onClick={() => handleBatchClearCache(selectedIds)} className="btn btn-pearl">
            <Eraser className="w-4 h-4" />
            <span>清缓存</span>
          </button>
        )}
        <Menu
          width={184}
          items={[
            { label: '重启', onSelect: handleBatchRestart },
            allSelectedEditable && { label: '修改配置 / UA', onSelect: () => setBatchConfigOpen(true) },
            { label: '设为常用', onSelect: () => handleBatchFavorite(true) },
            { label: '取消常用', onSelect: () => handleBatchFavorite(false) },
            'divider',
            canCreateWindow && { label: '克隆', disabled: !single, hint: '只能选一个窗口', onSelect: handleClone },
            allSelectedTransferable && { label: '赠送窗口（全局）', onSelect: () => setGiftTargets(selectedItems) },
            { label: '上传云端环境快照', disabled: !single, hint: '只能选一个窗口', onSelect: handlePushSync },
            { label: '拉取云端环境快照', disabled: !single, hint: '只能选一个窗口', onSelect: handlePullSync },
          ]}
        >
          <span>更多</span>
          <ChevronDown className="w-4 h-4" />
        </Menu>
        {allSelectedDeletable && (
          <button onClick={() => handleMoveToRecycle(selectedIds)} className="btn btn-danger">
            <Trash2 className="w-4 h-4" />
            <span>移至回收站</span>
          </button>
        )}
      </SelectionBar>

      <Pagination
        page={page}
        pageSize={pageSize}
        total={total}
        unit="个窗口"
        onPage={setPage}
        onPageSize={resetPage(setPageSize)}
      />

      <ProfileModal
        open={profileModalOpen}
        editing={editingProfile}
        groups={groups}
        proxies={proxies}
        onClose={() => setProfileModalOpen(false)}
        onSaved={refreshAll}
        onNotify={onNotify}
      />
      <WindowArrangeModal open={arrangeModalOpen} onClose={() => setArrangeModalOpen(false)} onNotify={onNotify} />

      {batchGroupOpen && (
        <BatchGroupDialog
          ids={selectedIds}
          groups={groups}
          onClose={() => setBatchGroupOpen(false)}
          onDone={refreshAll}
          onNotify={onNotify}
        />
      )}
      {batchProxyOpen && (
        <BatchProxyDialog
          ids={selectedIds}
          proxies={proxies}
          onClose={() => setBatchProxyOpen(false)}
          onDone={refreshAll}
          onNotify={onNotify}
        />
      )}
      {shareTarget && (
        <ShareDialog
          target={shareTarget}
          currentUser={currentUser}
          teamUsers={teamUsers}
          onClose={() => setShareTarget(null)}
          onNotify={onNotify}
        />
      )}
      {transferTarget && (
        <TransferDialog
          target={transferTarget}
          groups={groups}
          onClose={() => setTransferTarget(null)}
          onDone={refreshAll}
          onNotify={onNotify}
        />
      )}
      {giftTargets.length > 0 && (
        <GiftDialog
          targets={giftTargets}
          currentUser={currentUser}
          onClose={() => setGiftTargets([])}
          onDone={(giftedIds) => {
            setSelectedIds((prev) => prev.filter((id) => !giftedIds.includes(id)));
            refreshAll();
          }}
          onNotify={onNotify}
        />
      )}

      <BatchCreateModal
        open={batchCreateOpen}
        initialMode={batchCreateInitialMode}
        groups={groups}
        proxies={proxies}
        onClose={() => {
          setBatchCreateOpen(false);
          setBatchCreateInitialMode(undefined);
        }}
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
        onSwitchToTextImport={() => {
          setIoMode('none');
          setBatchCreateInitialMode('text');
          setBatchCreateOpen(true);
        }}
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
      <ExternalImportModal
        open={externalImportOpen}
        groups={groups}
        proxies={proxies}
        onClose={() => setExternalImportOpen(false)}
        onSuccess={refreshAll}
        onNotify={onNotify}
      />
    </div>
  );
};
