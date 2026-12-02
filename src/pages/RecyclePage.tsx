import React, { useCallback, useEffect, useState } from 'react';
import {
  RotateCcw,
  Trash2,
  Search,
  RefreshCw,
  AlertTriangle,
  X,
} from 'lucide-react';
import { api } from '../api';
import type { Group, RecycledProfile, UserAccount } from '../types';

interface RecyclePageProps {
  currentUser: UserAccount;
  groups: Group[];
  onJumpToGroups: () => void;
  onStatsChange: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const RecyclePage: React.FC<RecyclePageProps> = ({
  currentUser,
  groups,
  onJumpToGroups,
  onStatsChange,
  onNotify,
}) => {
  const [list, setList] = useState<RecycledProfile[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(20);
  const [loading, setLoading] = useState(false);

  // Filters (1:1 BitBrowser recycle SearchFilter)
  const [groupId, setGroupId] = useState('');
  const [name, setName] = useState('');
  const [seq, setSeq] = useState('');
  const [remark, setRemark] = useState('');
  const [dateStart, setDateStart] = useState('');
  const [dateEnd, setDateEnd] = useState('');
  const [onlySelf, setOnlySelf] = useState(false);

  const [selectedIds, setSelectedIds] = useState<string[]>([]);

  // Recover dialog
  const [recoverMode, setRecoverMode] = useState<'none' | 'selection' | 'all'>('none');
  const [recoverTargets, setRecoverTargets] = useState<string[]>([]);
  const [recoverGroupId, setRecoverGroupId] = useState('');
  const [submitting, setSubmitting] = useState(false);

  // Confirm delete dialog
  const [deleteDialog, setDeleteDialog] = useState<{
    mode: 'none' | 'selection' | 'all';
    ids: string[];
  }>({ mode: 'none', ids: [] });

  const hasPerm = (code: string) =>
    currentUser.userType === 1 || currentUser.permissions.includes(code);

  const loadList = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.listRecycle({
        page,
        pageSize,
        groupId: groupId || undefined,
        name: name.trim() || undefined,
        seq: seq.trim() || undefined,
        remark: remark.trim() || undefined,
        dateStart: dateStart || undefined,
        dateEnd: dateEnd || undefined,
        onlySelf,
      });
      setList(res.list || []);
      setTotal(res.totalNum || 0);
      setSelectedIds((prev) => prev.filter((id) => (res.list || []).some((x) => x.id === id)));
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  }, [page, pageSize, groupId, name, seq, remark, dateStart, dateEnd, onlySelf, onNotify]);

  useEffect(() => {
    loadList();
  }, [loadList]);

  const allChecked = list.length > 0 && selectedIds.length === list.length;
  const toggleAll = () => {
    setSelectedIds(allChecked ? [] : list.map((x) => x.id));
  };
  const toggleOne = (id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const openRecoverModal = (mode: 'selection' | 'all', ids: string[] = []) => {
    if (mode === 'selection' && ids.length === 0) {
      return onNotify('请选择窗口', 'info');
    }
    setRecoverMode(mode);
    setRecoverTargets(ids);
    setRecoverGroupId(groups[0]?.id || '');
  };

  const handleConfirmRecover = async () => {
    if (!recoverGroupId) {
      return onNotify('请选择分组', 'error');
    }
    setSubmitting(true);
    try {
      if (recoverMode === 'all') {
        await api.recoverAllRecycle(recoverGroupId);
      } else {
        await api.recoverRecycle(recoverTargets, recoverGroupId);
      }
      setRecoverMode('none');
      setSelectedIds([]);
      onStatsChange();
      await loadList();
      onNotify('恢复成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const handleConfirmDelete = async () => {
    setSubmitting(true);
    try {
      if (deleteDialog.mode === 'all') {
        await api.deleteAllRecycleForever();
      } else {
        await api.deleteRecycleForever(deleteDialog.ids);
      }
      setDeleteDialog({ mode: 'none', ids: [] });
      setSelectedIds([]);
      onStatsChange();
      await loadList();
      onNotify('删除成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const handleResetFilters = () => {
    setGroupId('');
    setName('');
    setSeq('');
    setRemark('');
    setDateStart('');
    setDateEnd('');
    setOnlySelf(false);
    setPage(0);
  };

  const totalPages = Math.max(1, Math.ceil(total / pageSize));

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header & Action Bar */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 flex-wrap">
          <h2 className="text-[15px] font-semibold text-[#1e293b] mr-1">窗口回收站</h2>
          {hasPerm('recycle:recover:selection') && (
            <button
              onClick={() => openRecoverModal('selection', selectedIds)}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12.5px] font-medium hover:bg-[#e0ecff] transition"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              <span>恢复选中</span>
            </button>
          )}
          {hasPerm('recycle:recover:all') && (
            <button
              onClick={() => openRecoverModal('all')}
              disabled={total === 0}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[#334155] text-[12.5px] hover:border-[#2563eb] hover:text-[#2563eb] disabled:opacity-50 transition"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              <span>恢复全部</span>
            </button>
          )}
          {hasPerm('recycle:delete:selection') && (
            <button
              onClick={() => {
                if (!selectedIds.length) return onNotify('请选择窗口', 'info');
                setDeleteDialog({ mode: 'selection', ids: selectedIds });
              }}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] border border-red-200 bg-red-50/70 text-red-600 text-[12.5px] hover:bg-red-100 transition"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>删除选中</span>
            </button>
          )}
          {hasPerm('recycle:delete:all') && (
            <button
              onClick={() => setDeleteDialog({ mode: 'all', ids: [] })}
              disabled={total === 0}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] border border-red-200 bg-white text-red-500 text-[12.5px] hover:bg-red-50 disabled:opacity-50 transition"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>删除全部</span>
            </button>
          )}
        </div>

        <div className="flex items-center gap-2">
          <div className="inline-flex rounded-[8px] border border-[#e2e8f0] p-0.5 bg-[#f8fafc] text-[12px]">
            <button
              onClick={() => {
                setOnlySelf(false);
                setPage(0);
              }}
              className={`px-2.5 py-1 rounded-[6px] transition ${
                !onlySelf ? 'bg-white text-[#2563eb] font-medium shadow-xs' : 'text-[#64748b]'
              }`}
            >
              展示全部窗口
            </button>
            <button
              onClick={() => {
                setOnlySelf(true);
                setPage(0);
              }}
              className={`px-2.5 py-1 rounded-[6px] transition ${
                onlySelf ? 'bg-white text-[#2563eb] font-medium shadow-xs' : 'text-[#64748b]'
              }`}
            >
              展示自建窗口
            </button>
          </div>
          <button
            onClick={loadList}
            title="刷新"
            className="w-8 h-8 flex items-center justify-center rounded-[8px] border border-[#e2e8f0] text-[#64748b] hover:text-[#2563eb] hover:border-[#2563eb] transition"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Filter Bar (1:1 BitBrowser SearchFilter) */}
      <div className="px-5 py-2.5 bg-[#fafcff] border-b border-[#f0f4fa] flex flex-wrap items-center gap-2 text-[12px]">
        <select
          value={groupId}
          onChange={(e) => {
            setGroupId(e.target.value);
            setPage(0);
          }}
          className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
        >
          <option value="">全部分组</option>
          <option value="none">未分组</option>
          {groups.map((g) => (
            <option key={g.id} value={g.id}>
              {g.groupName}
            </option>
          ))}
        </select>

        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
          placeholder="输入名称搜索"
          className="h-[30px] w-36 px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
        />

        <input
          value={seq}
          onChange={(e) => setSeq(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
          placeholder="序号(如 1,3,5-20)"
          title="多个序号使用逗号分隔，序号区间使用 - 分隔（例如：1-100）"
          className="h-[30px] w-36 px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
        />

        <input
          value={remark}
          onChange={(e) => setRemark(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
          placeholder="输入备注搜索"
          className="h-[30px] w-36 px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
        />

        <div className="inline-flex items-center gap-1">
          <input
            type="date"
            value={dateStart}
            onChange={(e) => {
              setDateStart(e.target.value);
              setPage(0);
            }}
            className="h-[30px] px-2 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
          />
          <span className="text-[#94a3b8]">至</span>
          <input
            type="date"
            value={dateEnd}
            onChange={(e) => {
              setDateEnd(e.target.value);
              setPage(0);
            }}
            className="h-[30px] px-2 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
          />
        </div>

        <button
          onClick={() => {
            setPage(0);
            loadList();
          }}
          className="inline-flex items-center gap-1 h-[30px] px-3 rounded-[7px] bg-[#2563eb] text-white hover:bg-[#1d4ed8] transition"
        >
          <Search className="w-3.5 h-3.5" />
          <span>搜索</span>
        </button>
        <button
          onClick={handleResetFilters}
          className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#64748b] hover:text-[#334155] transition"
        >
          重置
        </button>
      </div>

      {/* Table */}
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
              <th className="w-20 py-3 px-2 font-medium">序号</th>
              <th className="min-w-[160px] py-3 px-2 font-medium">名称</th>
              <th className="w-28 py-3 px-2 font-medium">原分组</th>
              <th className="min-w-[140px] py-3 px-2 font-medium">备注</th>
              <th className="w-28 py-3 px-2 font-medium">归属</th>
              <th className="w-28 py-3 px-2 font-medium">操作用户</th>
              <th className="w-40 py-3 px-2 font-medium">删除时间</th>
              <th className="w-32 py-3 px-2 font-medium text-right pr-5">操作</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
            {list.length === 0 ? (
              <tr>
                <td colSpan={9} className="py-24 text-center text-[#94a3b8]">
                  {loading ? '加载中...' : '回收站暂无窗口数据'}
                </td>
              </tr>
            ) : (
              list.map((item) => (
                <tr key={item.id} className="hover:bg-[#f8fbff] transition">
                  <td className="py-2.5 pl-5 pr-2">
                    <input
                      type="checkbox"
                      checked={selectedIds.includes(item.id)}
                      onChange={() => toggleOne(item.id)}
                      className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                    />
                  </td>
                  <td className="py-2.5 px-2 font-mono text-[#475569]">{item.seq}</td>
                  <td className="py-2.5 px-2 font-medium text-[#1e293b]">{item.name || `窗口 ${item.seq}`}</td>
                  <td className="py-2.5 px-2 text-[#64748b]">{item.groupName || '未分组'}</td>
                  <td className="py-2.5 px-2 text-[#64748b] max-w-[200px] truncate" title={item.remark}>
                    {item.remark || '-'}
                  </td>
                  <td className="py-2.5 px-2 text-[#475569]">{item.ownerName || '-'}</td>
                  <td className="py-2.5 px-2 text-[#475569]">{item.deletedByName || '-'}</td>
                  <td className="py-2.5 px-2 text-[#64748b] font-mono text-[12px]">{item.deletedTime}</td>
                  <td className="py-2.5 px-2 pr-5 text-right">
                    <div className="inline-flex items-center gap-2">
                      {hasPerm('recycle:recover:selection') && (
                        <button
                          onClick={() => openRecoverModal('selection', [item.id])}
                          className="text-[#2563eb] hover:underline"
                        >
                          恢复
                        </button>
                      )}
                      {hasPerm('recycle:delete:selection') && (
                        <button
                          onClick={() => setDeleteDialog({ mode: 'selection', ids: [item.id] })}
                          className="text-red-500 hover:underline"
                        >
                          彻底删除
                        </button>
                      )}
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      {/* Footer Pagination */}
      <div className="px-5 py-2.5 border-t border-[#edf2fa] bg-[#fafcff] flex items-center justify-between text-[12px] text-[#64748b]">
        <div>
          共 <span className="font-medium text-[#1e293b]">{total}</span> 条已删除窗口
          {selectedIds.length > 0 && (
            <span className="ml-2 text-[#2563eb]">已选 {selectedIds.length} 项</span>
          )}
        </div>
        <div className="flex items-center gap-2">
          <select
            value={pageSize}
            onChange={(e) => {
              setPageSize(Number(e.target.value));
              setPage(0);
            }}
            className="h-7 px-2 rounded border border-[#dce4f2] bg-white"
          >
            {[20, 50, 100].map((n) => (
              <option key={n} value={n}>
                {n} 条/页
              </option>
            ))}
          </select>
          <button
            disabled={page <= 0}
            onClick={() => setPage((p) => Math.max(0, p - 1))}
            className="px-2.5 h-7 rounded border border-[#dce4f2] bg-white disabled:opacity-40"
          >
            上一页
          </button>
          <span>
            {page + 1} / {totalPages}
          </span>
          <button
            disabled={page + 1 >= totalPages}
            onClick={() => setPage((p) => p + 1)}
            className="px-2.5 h-7 rounded border border-[#dce4f2] bg-white disabled:opacity-40"
          >
            下一页
          </button>
        </div>
      </div>

      {/* Recover Window Modal (1:1 BitBrowser recoverDialog) */}
      {recoverMode !== 'none' && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[440px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
              <span className="text-[14.5px] font-semibold text-[#1e293b]">恢复窗口</span>
              <button onClick={() => setRecoverMode('none')} className="text-[#94a3b8] hover:text-[#475569]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3.5 text-[13px]">
              <p className="text-[#64748b] leading-relaxed">
                注意：此操作将恢复{recoverMode === 'all' ? '全部' : `选中的 ${recoverTargets.length} 个`}窗口至以下分组，若无分组，请前往{' '}
                <button
                  type="button"
                  onClick={() => {
                    setRecoverMode('none');
                    onJumpToGroups();
                  }}
                  className="text-[#2563eb] underline"
                >
                  分组管理
                </button>{' '}
                进行创建！
              </p>
              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">选择目标分组</label>
                <select
                  value={recoverGroupId}
                  onChange={(e) => setRecoverGroupId(e.target.value)}
                  className="w-full h-[36px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[#1e293b] outline-none focus:border-[#2563eb]"
                >
                  <option value="">请选择分组</option>
                  {groups.map((g) => (
                    <option key={g.id} value={g.id}>
                      {g.groupName}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setRecoverMode('none')}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                disabled={submitting || !recoverGroupId}
                onClick={handleConfirmRecover}
                className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8] disabled:opacity-50"
              >
                {submitting ? '恢复中...' : '确定恢复'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Permanent Delete Confirm Modal */}
      {deleteDialog.mode !== 'none' && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[420px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 text-red-500" />
              <span className="text-[14.5px] font-semibold text-[#1e293b]">彻底删除确认</span>
            </div>
            <div className="p-5 text-[13px] text-red-600 leading-relaxed">
              {deleteDialog.mode === 'all'
                ? '窗口删除后不可恢复，确认要删除回收站中的全部窗口吗？'
                : `窗口删除后不可恢复，确认要彻底删除已选择的 ${deleteDialog.ids.length} 个窗口吗？`}
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setDeleteDialog({ mode: 'none', ids: [] })}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                disabled={submitting}
                onClick={handleConfirmDelete}
                className="h-[34px] px-4 rounded-[8px] bg-red-600 text-white text-[13px] font-medium hover:bg-red-700 disabled:opacity-50"
              >
                {submitting ? '删除中...' : '确认彻底删除'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
