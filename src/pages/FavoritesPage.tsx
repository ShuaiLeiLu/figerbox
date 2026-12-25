import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Bookmark,
  Copy,
  ExternalLink,
  Folder,
  Globe,
  Pencil,
  Plus,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api';
import type { BookmarkItem, UserAccount } from '../types';
import {
  confirmDialog,
  Field,
  Modal,
  PageHeader,
  RefreshButton,
  SearchBox,
  Segment,
  SelectionBar,
  Switch,
  TableEmpty,
} from '../components/ui';

interface FavoritesPageProps {
  currentUser: UserAccount;
  refreshToken: number;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

interface BookmarkFormState {
  id: string;
  title: string;
  url: string;
  folder: string;
  showOnBookmarkBar: boolean;
  remark: string;
}

const EMPTY_FORM: BookmarkFormState = {
  id: '',
  title: '',
  url: '',
  folder: '',
  showOnBookmarkBar: false,
  remark: '',
};

function normalizeClientUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const candidate = trimmed.includes('://') ? trimmed : `https://${trimmed}`;
  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
    if (!parsed.hostname) return null;
    return parsed.toString();
  } catch {
    return null;
  }
}

function itemKey(bm: BookmarkItem, fallbackIdx: number): string {
  return bm.id || `${bm.url}-${fallbackIdx}`;
}

function hostFromUrl(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}

export const FavoritesPage: React.FC<FavoritesPageProps> = ({
  currentUser,
  refreshToken,
  onNotify,
}) => {
  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>([]);
  const [mode, setMode] = useState<'merge' | 'replace'>('merge');
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);

  const [keyword, setKeyword] = useState('');
  const [folderFilter, setFolderFilter] = useState<string>('__all__');
  const [barFilter, setBarFilter] = useState<'all' | 'bar' | 'hidden'>('all');
  const [selectedKeys, setSelectedKeys] = useState<string[]>([]);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingIndex, setEditingIndex] = useState<number | null>(null);
  const [form, setForm] = useState<BookmarkFormState>(EMPTY_FORM);

  const canManage =
    currentUser.userType <= 2 || currentUser.permissions.includes('setting:manage');

  const loadList = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.getBookmarks();
      setBookmarks(res.bookmarks || []);
      setMode(res.mode === 'replace' ? 'replace' : 'merge');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void loadList();
  }, [loadList, refreshToken]);

  const persistBookmarks = async (
    nextList: BookmarkItem[],
    nextMode: 'merge' | 'replace' = mode,
    successMsg?: string
  ) => {
    setSaving(true);
    try {
      const res = await api.saveBookmarks({ bookmarks: nextList, mode: nextMode });
      setBookmarks(res.bookmarks || []);
      setMode(res.mode === 'replace' ? 'replace' : 'merge');
      if (successMsg) onNotify(successMsg, 'success');
      return true;
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const folders = useMemo(() => {
    const counts = new Map<string, number>();
    let ungrouped = 0;
    for (const bm of bookmarks) {
      const f = (bm.folder || '').trim();
      if (!f) {
        ungrouped += 1;
      } else {
        counts.set(f, (counts.get(f) || 0) + 1);
      }
    }
    return {
      list: Array.from(counts.entries()),
      ungrouped,
    };
  }, [bookmarks]);

  const onBarCount = useMemo(
    () => bookmarks.filter((bm) => Boolean(bm.showOnBookmarkBar)).length,
    [bookmarks]
  );

  const filtered = useMemo(() => {
    const q = keyword.trim().toLowerCase();
    return bookmarks
      .map((item, idx) => ({ item, idx, key: itemKey(item, idx) }))
      .filter(({ item }) => {
        const f = (item.folder || '').trim();
        if (folderFilter === '__none__' && f !== '') return false;
        if (folderFilter !== '__all__' && folderFilter !== '__none__' && f !== folderFilter) {
          return false;
        }
        if (barFilter === 'bar' && !item.showOnBookmarkBar) return false;
        if (barFilter === 'hidden' && item.showOnBookmarkBar) return false;
        if (!q) return true;
        return (
          item.title.toLowerCase().includes(q) ||
          item.url.toLowerCase().includes(q) ||
          (item.folder || '').toLowerCase().includes(q) ||
          (item.remark || '').toLowerCase().includes(q)
        );
      });
  }, [bookmarks, folderFilter, barFilter, keyword]);

  const openAddModal = () => {
    setEditingIndex(null);
    setForm({
      ...EMPTY_FORM,
      folder:
        folderFilter !== '__all__' && folderFilter !== '__none__' ? folderFilter : '',
    });
    setModalOpen(true);
  };

  const openEditModal = (idx: number) => {
    const target = bookmarks[idx];
    if (!target) return;
    setEditingIndex(idx);
    setForm({
      id: target.id || '',
      title: target.title || '',
      url: target.url || '',
      folder: target.folder || '',
      showOnBookmarkBar: Boolean(target.showOnBookmarkBar),
      remark: target.remark || '',
    });
    setModalOpen(true);
  };

  const handleSubmitForm = async (e: React.FormEvent) => {
    e.preventDefault();
    const normalizedUrl = normalizeClientUrl(form.url);
    if (!normalizedUrl) {
      onNotify('请输入有效的网站地址（支持 http/https 或域名）', 'error');
      return;
    }
    const title = form.title.trim() || hostFromUrl(normalizedUrl);
    const dupIdx = bookmarks.findIndex(
      (bm, idx) => idx !== editingIndex && bm.url === normalizedUrl
    );
    if (dupIdx >= 0) {
      onNotify('收藏夹中已存在相同网址', 'error');
      return;
    }

    const entry: BookmarkItem = {
      id: form.id || undefined,
      title,
      url: normalizedUrl,
      folder: form.folder.trim(),
      showOnBookmarkBar: form.showOnBookmarkBar,
      remark: form.remark.trim(),
    };
    const nextList =
      editingIndex === null
        ? [...bookmarks, entry]
        : bookmarks.map((bm, idx) => (idx === editingIndex ? entry : bm));

    const ok = await persistBookmarks(
      nextList,
      mode,
      editingIndex === null ? '已添加到共享收藏夹' : '收藏夹网站已更新'
    );
    if (ok) {
      setModalOpen(false);
    }
  };

  const handleToggleBar = async (idx: number, checked: boolean) => {
    const nextList = bookmarks.map((bm, i) =>
      i === idx ? { ...bm, showOnBookmarkBar: checked } : bm
    );
    await persistBookmarks(
      nextList,
      mode,
      checked ? '已开启在浏览器书签栏显示（窗口下次启动生效）' : '已取消在浏览器书签栏显示（窗口下次启动生效）'
    );
  };

  const handleDeleteOne = async (idx: number) => {
    const target = bookmarks[idx];
    if (!target) return;
    const ok = await confirmDialog({
      title: `删除收藏网站「${target.title}」`,
      message: '删除后该网站将不再共享给账户下的浏览器窗口，确定删除吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    const removedKey = itemKey(target, idx);
    const nextList = bookmarks.filter((_, i) => i !== idx);
    const saved = await persistBookmarks(nextList, mode, '已删除');
    if (saved) {
      setSelectedKeys((prev) => prev.filter((k) => k !== removedKey));
    }
  };

  const handleBatchToggleBar = async (checked: boolean) => {
    if (!selectedKeys.length) return;
    const selectedSet = new Set(selectedKeys);
    const nextList = bookmarks.map((bm, idx) =>
      selectedSet.has(itemKey(bm, idx)) ? { ...bm, showOnBookmarkBar: checked } : bm
    );
    const ok = await persistBookmarks(
      nextList,
      mode,
      checked
        ? `已将 ${selectedKeys.length} 个网站设为书签栏显示`
        : `已将 ${selectedKeys.length} 个网站取消书签栏显示`
    );
    if (ok) setSelectedKeys([]);
  };

  const handleBatchDelete = async () => {
    if (!selectedKeys.length) return;
    const ok = await confirmDialog({
      title: `删除选中的 ${selectedKeys.length} 个收藏网站`,
      message: '删除后这些网站将不再共享给账户下的浏览器窗口，确定删除吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    const selectedSet = new Set(selectedKeys);
    const nextList = bookmarks.filter((bm, idx) => !selectedSet.has(itemKey(bm, idx)));
    const saved = await persistBookmarks(nextList, mode, `已删除 ${selectedKeys.length} 个网站`);
    if (saved) setSelectedKeys([]);
  };

  const handleImportHtml = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    ev.target.value = '';
    if (!file) return;
    try {
      const text = await file.text();
      const res = await api.importBookmarksHtml(text, mode, false);
      setBookmarks(res.bookmarks || []);
      setMode(res.mode === 'replace' ? 'replace' : 'merge');
      setSelectedKeys([]);
      onNotify(
        `已导入书签，当前共 ${res.count} 个共享网站（默认不显示在书签栏，可按需开启）`,
        'success'
      );
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleModeChange = async (nextMode: 'merge' | 'replace') => {
    setMode(nextMode);
    await persistBookmarks(
      bookmarks,
      nextMode,
      nextMode === 'merge'
        ? '已切换为合并模式（保留各窗口个人书签）'
        : '已切换为替换模式（仅保留账户共享收藏夹）'
    );
  };

  const copyUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      onNotify('网址已复制', 'success');
    } catch {
      onNotify('复制失败，请手动复制', 'error');
    }
  };

  const allFilteredSelected =
    filtered.length > 0 && filtered.every((row) => selectedKeys.includes(row.key));

  const toggleAllFiltered = () => {
    if (allFilteredSelected) {
      const filteredSet = new Set(filtered.map((r) => r.key));
      setSelectedKeys((prev) => prev.filter((k) => !filteredSet.has(k)));
    } else {
      setSelectedKeys((prev) => Array.from(new Set([...prev, ...filtered.map((r) => r.key)])));
    }
  };

  const toggleOneSelection = (key: string) => {
    setSelectedKeys((prev) =>
      prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key]
    );
  };

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-parchment">
      <PageHeader
        title="收藏夹"
        tabs={
          <span className="text-fine text-ink-60 truncate">
            共 {bookmarks.length} 个账户共享网站（其中 {onBarCount} 个在浏览器书签栏展示）· 窗口启动时自动同步
          </span>
        }
      >
        <RefreshButton onClick={() => void loadList()} loading={loading} />
        {canManage && (
          <>
            <select
              value={mode}
              disabled={saving}
              onChange={(e) =>
                void handleModeChange(e.target.value === 'replace' ? 'replace' : 'merge')
              }
              className="field"
              title="窗口启动时的书签同步模式"
            >
              <option value="merge">合并模式（保留个人书签）</option>
              <option value="replace">替换模式（仅保留共享收藏夹）</option>
            </select>
            <label className="btn btn-pearl cursor-pointer">
              <Upload className="w-3.5 h-3.5" />
              <span>导入 Chrome 书签</span>
              <input
                type="file"
                accept=".html,.htm"
                className="hidden"
                disabled={saving}
                onChange={(e) => void handleImportHtml(e)}
              />
            </label>
            <button
              type="button"
              onClick={openAddModal}
              disabled={saving}
              className="btn btn-primary"
            >
              <Plus className="w-4 h-4" />
              <span>添加网站</span>
            </button>
          </>
        )}
      </PageHeader>

      {/* Toolbar: Search + Bar visibility filter + Folder chips */}
      <div className="px-6 py-3 bg-canvas border-b border-divider space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 flex-wrap">
            <SearchBox
              value={keyword}
              onChange={setKeyword}
              placeholder="搜索网站名称、网址、文件夹或备注..."
              className="w-72"
            />
            <Segment
              value={barFilter}
              onChange={(v) => setBarFilter(v)}
              label="按书签栏展示筛选"
              options={[
                ['all', `全部 (${bookmarks.length})`] as const,
                ['bar', `书签栏显示 (${onBarCount})`] as const,
                ['hidden', `不在书签栏 (${bookmarks.length - onBarCount})`] as const,
              ]}
            />
          </div>
          <div className="text-micro text-ink-48">
            未勾选「显示在书签栏」的网站会同步到各窗口的「其他书签」与「账号安全台」
          </div>
        </div>

        {folders.list.length > 0 && (
          <div className="flex items-center gap-1.5 flex-wrap">
            <button
              type="button"
              onClick={() => setFolderFilter('__all__')}
              className={`px-2.5 py-1 rounded-full text-micro transition-colors ${
                folderFilter === '__all__'
                  ? 'bg-primary text-white font-semibold'
                  : 'bg-black/[0.04] text-ink-60 hover:text-ink'
              }`}
            >
              全部文件夹 ({bookmarks.length})
            </button>
            {folders.list.map(([name, count]) => (
              <button
                key={name}
                type="button"
                onClick={() => setFolderFilter(name)}
                className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-micro transition-colors ${
                  folderFilter === name
                    ? 'bg-primary text-white font-semibold'
                    : 'bg-black/[0.04] text-ink-60 hover:text-ink'
                }`}
              >
                <Folder className="w-3 h-3" />
                <span>
                  {name} ({count})
                </span>
              </button>
            ))}
            {folders.ungrouped > 0 && (
              <button
                type="button"
                onClick={() => setFolderFilter('__none__')}
                className={`px-2.5 py-1 rounded-full text-micro transition-colors ${
                  folderFilter === '__none__'
                    ? 'bg-primary text-white font-semibold'
                    : 'bg-black/[0.04] text-ink-60 hover:text-ink'
                }`}
              >
                未分组 ({folders.ungrouped})
              </button>
            )}
          </div>
        )}
      </div>

      {canManage && selectedKeys.length > 0 && (
        <SelectionBar count={selectedKeys.length} unit="个网站" onClear={() => setSelectedKeys([])}>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleBatchToggleBar(true)}
            className="btn btn-pearl btn-sm"
          >
            显示到书签栏
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleBatchToggleBar(false)}
            className="btn btn-pearl btn-sm"
          >
            取消书签栏显示
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleBatchDelete()}
            className="btn btn-danger btn-sm"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>批量删除</span>
          </button>
        </SelectionBar>
      )}

      {/* Table */}
      <div className="flex-1 min-h-0 overflow-auto p-6">
        <div className="bg-canvas rounded-md border border-divider overflow-hidden shadow-card">
          <table className="w-full text-left border-collapse">
            <thead>
              <tr className="border-b border-divider bg-parchment/70 text-micro text-ink-60">
                {canManage && (
                  <th className="w-10 px-3 py-2.5">
                    <input
                      type="checkbox"
                      checked={allFilteredSelected}
                      onChange={toggleAllFiltered}
                      aria-label="全选当前列表"
                      className="rounded border-divider"
                    />
                  </th>
                )}
                <th className="px-3 py-2.5 font-semibold">网站名称</th>
                <th className="px-3 py-2.5 font-semibold">网址</th>
                <th className="px-3 py-2.5 font-semibold w-36">文件夹</th>
                <th className="px-3 py-2.5 font-semibold w-44">浏览器书签栏</th>
                <th className="px-3 py-2.5 font-semibold w-32 text-right">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-divider text-caption">
              {filtered.length === 0 ? (
                <TableEmpty
                  colSpan={canManage ? 6 : 5}
                  loading={loading}
                  icon={Bookmark}
                  title={
                    bookmarks.length === 0
                      ? '暂无共享收藏网站'
                      : '没有匹配的收藏网站'
                  }
                  description={
                    bookmarks.length === 0
                      ? '添加常用网站后，该账户下的所有浏览器窗口都会自动共享；默认不在浏览器书签栏显示，可在添加时按需勾选。'
                      : '请调整搜索关键词或筛选条件。'
                  }
                  action={
                    canManage && bookmarks.length === 0 ? (
                      <button
                        type="button"
                        onClick={openAddModal}
                        className="btn btn-primary"
                      >
                        <Plus className="w-4 h-4" />
                        <span>添加第一个网站</span>
                      </button>
                    ) : undefined
                  }
                />
              ) : (
                filtered.map(({ item, idx, key }) => (
                  <tr
                    key={key}
                    className="hover:bg-black/[0.02] transition-colors"
                  >
                    {canManage && (
                      <td className="px-3 py-2.5">
                        <input
                          type="checkbox"
                          checked={selectedKeys.includes(key)}
                          onChange={() => toggleOneSelection(key)}
                          aria-label={`选择 ${item.title}`}
                          className="rounded border-divider"
                        />
                      </td>
                    )}
                    <td className="px-3 py-2.5 max-w-[260px]">
                      <div className="flex items-center gap-2.5 min-w-0">
                        <span className="w-7 h-7 rounded-sm bg-primary/10 text-primary font-semibold text-fine flex items-center justify-center shrink-0">
                          {(item.title || hostFromUrl(item.url)).slice(0, 1).toUpperCase()}
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold text-ink truncate" title={item.title}>
                            {item.title}
                          </div>
                          {item.remark && (
                            <div className="text-micro text-ink-48 truncate" title={item.remark}>
                              {item.remark}
                            </div>
                          )}
                        </div>
                      </div>
                    </td>
                    <td className="px-3 py-2.5 max-w-[340px]">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <Globe className="w-3.5 h-3.5 text-ink-48 shrink-0" />
                        <span
                          className="font-mono text-fine text-ink-80 truncate"
                          title={item.url}
                        >
                          {item.url}
                        </span>
                        <button
                          type="button"
                          onClick={() => void copyUrl(item.url)}
                          title="复制网址"
                          className="btn-icon shrink-0"
                        >
                          <Copy className="w-3.5 h-3.5" />
                        </button>
                        <a
                          href={item.url}
                          target="_blank"
                          rel="noopener noreferrer"
                          title="在系统默认浏览器中预览打开"
                          className="btn-icon shrink-0"
                        >
                          <ExternalLink className="w-3.5 h-3.5" />
                        </a>
                      </div>
                    </td>
                    <td className="px-3 py-2.5">
                      {item.folder ? (
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-black/[0.05] text-micro text-ink-80 max-w-[128px] truncate">
                          <Folder className="w-3 h-3 shrink-0 text-ink-48" />
                          <span className="truncate">{item.folder}</span>
                        </span>
                      ) : (
                        <span className="text-micro text-ink-48">未分组</span>
                      )}
                    </td>
                    <td className="px-3 py-2.5">
                      <label className="inline-flex items-center gap-2 cursor-pointer">
                        <Switch
                          checked={Boolean(item.showOnBookmarkBar)}
                          disabled={!canManage || saving}
                          onChange={(checked) => void handleToggleBar(idx, checked)}
                          label={`切换 ${item.title} 是否显示在浏览器书签栏`}
                        />
                        <span
                          className={`text-micro ${
                            item.showOnBookmarkBar ? 'text-primary font-semibold' : 'text-ink-48'
                          }`}
                        >
                          {item.showOnBookmarkBar ? '书签栏显示' : '暂不显示'}
                        </span>
                      </label>
                    </td>
                    <td className="px-3 py-2.5 text-right whitespace-nowrap">
                      {canManage ? (
                        <div className="inline-flex items-center gap-2">
                          <button
                            type="button"
                            disabled={saving}
                            onClick={() => openEditModal(idx)}
                            className="link inline-flex items-center gap-1 text-fine"
                          >
                            <Pencil className="w-3.5 h-3.5" />
                            <span>编辑</span>
                          </button>
                          <button
                            type="button"
                            disabled={saving}
                            onClick={() => void handleDeleteOne(idx)}
                            className="link-danger inline-flex items-center gap-1 text-fine"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                            <span>删除</span>
                          </button>
                        </div>
                      ) : (
                        <span className="text-micro text-ink-48">只读</span>
                      )}
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Add / Edit Modal */}
      {modalOpen && (
        <Modal
          title={editingIndex === null ? '添加收藏网站' : '编辑收藏网站'}
          description="保存后将共享给当前账户内的所有浏览器窗口（下次打开窗口时自动同步）。"
          icon={<Bookmark className="w-4 h-4 text-primary" />}
          width={500}
          onClose={() => setModalOpen(false)}
          onSubmit={handleSubmitForm}
          footer={
            <>
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="btn btn-pearl"
              >
                取消
              </button>
              <button
                type="submit"
                disabled={saving}
                className="btn btn-primary"
              >
                {saving ? '保存中...' : editingIndex === null ? '确认添加' : '保存修改'}
              </button>
            </>
          }
        >
          <Field label="网站名称" required>
            <input
              type="text"
              value={form.title}
              onChange={(e) => setForm({ ...form, title: e.target.value })}
              placeholder="例如：Google 广告后台"
              className="field w-full"
              required
            />
          </Field>

          <Field label="网站地址" required hint="支持 http://、https:// 或直接输入域名（自动补全 https://）">
            <input
              type="text"
              value={form.url}
              onChange={(e) => setForm({ ...form, url: e.target.value })}
              placeholder="https://ads.google.com"
              className="field w-full font-mono"
              required
            />
          </Field>

          <Field label="所属文件夹" hint="留空则直接放在根目录；可输入新名称自动创建文件夹">
            <input
              type="text"
              list="fingerbox-bookmark-folders"
              value={form.folder}
              onChange={(e) => setForm({ ...form, folder: e.target.value })}
              placeholder="可选，例如：广告后台、常用工具"
              className="field w-full"
            />
            <datalist id="fingerbox-bookmark-folders">
              {folders.list.map(([name]) => (
                <option key={name} value={name} />
              ))}
            </datalist>
          </Field>

          <Field label="备注">
            <input
              type="text"
              value={form.remark}
              onChange={(e) => setForm({ ...form, remark: e.target.value })}
              placeholder="可选备注说明"
              className="field w-full"
            />
          </Field>

          <div className="rounded-sm border border-divider bg-parchment/70 px-3.5 py-3 flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-caption font-semibold text-ink">
                显示在浏览器书签栏
              </div>
              <p className="mt-0.5 text-micro text-ink-60 leading-relaxed">
                默认关闭（不在浏览器顶部书签栏展示，但仍会共享到每个窗口的「其他书签」和「账号安全台」）；开启后将在所有窗口的书签栏直接显示。
              </p>
            </div>
            <div className="pt-0.5 shrink-0">
              <Switch
                checked={form.showOnBookmarkBar}
                onChange={(checked) => setForm({ ...form, showOnBookmarkBar: checked })}
                label="显示在浏览器书签栏"
              />
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
};
