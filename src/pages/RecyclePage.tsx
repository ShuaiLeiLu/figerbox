import React, { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, RotateCcw, Trash2 } from 'lucide-react';
import {
  DateRange,
  Field,
  Modal,
  PageHeader,
  Pagination,
  RefreshButton,
  SearchBox,
  Segment,
  SelectionBar,
  TableEmpty,
} from '../components/ui';
import { api } from '../api';
import type { Group, RecycledProfile, UserAccount } from '../types';

interface RecyclePageProps {
  currentUser: UserAccount;
  groups: Group[];
  refreshToken?: number;
  onJumpToGroups: () => void;
  onStatsChange: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const RecyclePage: React.FC<RecyclePageProps> = ({
  currentUser,
  groups,
  refreshToken = 0,
  onJumpToGroups,
  onStatsChange,
  onNotify,
}) => {
  const [list, setList] = useState<RecycledProfile[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(50);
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
  const [requireDeletePwd, setRequireDeletePwd] = useState(false);
  const [deletePwd, setDeletePwd] = useState('');

  useEffect(() => {
    api.getSecurity()
      .then((info) => setRequireDeletePwd(Boolean(info.requireDeletePwd)))
      .catch(() => {});
  }, []);

  const isPrimaryOwner = currentUser.userType === 1;
  const hasPerm = (code: string) =>
    isPrimaryOwner || currentUser.permissions.includes(code);
  const canManageRecycled = (item: RecycledProfile) =>
    isPrimaryOwner || item.ownerId === currentUser.id;
  const allSelectedManageable =
    selectedIds.length > 0 &&
    selectedIds.every((id) => {
      const target = list.find((x) => x.id === id);
      return target ? canManageRecycled(target) : false;
    });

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
  }, [loadList, refreshToken]);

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
    setRecoverGroupId('__original__');
  };

  const handleConfirmRecover = async () => {
    setSubmitting(true);
    try {
      const res = recoverMode === 'all'
        ? await api.recoverAllRecycle(recoverGroupId)
        : await api.recoverRecycle(recoverTargets, recoverGroupId);
      setRecoverMode('none');
      setSelectedIds([]);
      onStatsChange();
      await loadList();
      onNotify(`已恢复 ${res.count} 个窗口`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const openDeleteDialog = (mode: 'selection' | 'all', ids: string[] = []) => {
    setDeletePwd('');
    setDeleteDialog({ mode, ids });
  };

  const handleConfirmDelete = async () => {
    if (requireDeletePwd) {
      if (!deletePwd.trim()) {
        return onNotify('请输入登录密码确认彻底删除', 'error');
      }
      setSubmitting(true);
      try {
        const check = await api.verifyPassword(deletePwd);
        if (!check.valid) {
          setSubmitting(false);
          return onNotify('登录密码不正确，已取消删除', 'error');
        }
      } catch (e: unknown) {
        setSubmitting(false);
        return onNotify(String((e as Error).message || e), 'error');
      }
    } else {
      setSubmitting(true);
    }
    try {
      const result = deleteDialog.mode === 'all'
        ? await api.deleteAllRecycleForever()
        : await api.deleteRecycleForever(deleteDialog.ids);
      setDeleteDialog({ mode: 'none', ids: [] });
      setDeletePwd('');
      setSelectedIds([]);
      onStatsChange();
      await loadList();
      if (result.cacheWarning) onNotify('服务端已处理删除请求。' + result.cacheWarning, 'error');
      else onNotify(`已从回收站删除 ${result.count} 个窗口`, 'success');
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

  return (
    <div className="page">
      <PageHeader
        title="窗口回收站"
        tabs={
          <Segment
            value={onlySelf ? 'self' : 'all'}
            onChange={(v) => {
              setOnlySelf(v === 'self');
              setPage(0);
            }}
            options={[
              ['all', '全部窗口'],
              ['self', '自建窗口'],
            ]}
          />
        }
      >
        {hasPerm('recycle:delete:all') && (
          <button
            onClick={() => openDeleteDialog('all')}
            disabled={total === 0}
            className="btn btn-danger"
          >
            <span>清空回收站</span>
          </button>
        )}
        {hasPerm('recycle:recover:all') && (
          <button onClick={() => openRecoverModal('all')} disabled={total === 0} className="btn btn-primary">
            <RotateCcw className="w-4 h-4" />
            <span>恢复全部</span>
          </button>
        )}
      </PageHeader>

      {/* Filter Bar (1:1 BitBrowser SearchFilter) */}
      <div className="toolbar">
        <div className="flex items-center gap-2 flex-wrap">
          <SearchBox
            value={name}
            onChange={setName}
            onSearch={() => {
              setPage(0);
              loadList();
            }}
            placeholder="搜索窗口名称"
            className="w-44"
          />
          <select
            value={groupId}
            onChange={(e) => {
              setGroupId(e.target.value);
              setPage(0);
            }}
            className="field"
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
            value={seq}
            onChange={(e) => setSeq(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
            placeholder="序号，如 1,3,5-20"
            title="多个序号使用逗号分隔，序号区间使用 - 分隔（例如：1-100）"
            className="field w-36"
          />

          <input
            value={remark}
            onChange={(e) => setRemark(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
            placeholder="备注"
            className="field w-36"
          />

          <DateRange
            start={dateStart}
            end={dateEnd}
            onStart={(v) => {
              setDateStart(v);
              setPage(0);
            }}
            onEnd={(v) => {
              setDateEnd(v);
              setPage(0);
            }}
          />
          {(groupId || name || seq || remark || dateStart || dateEnd) && (
            <button onClick={handleResetFilters} className="link">
              清除筛选
            </button>
          )}
        </div>
        <RefreshButton loading={loading} onClick={loadList} />
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        <table className="data-table has-actions">
          <thead>
            <tr>
              <th className="w-10">
                <input
                  type="checkbox"
                  checked={allChecked}
                  onChange={toggleAll}
                  className="cursor-pointer"
                />
              </th>
              <th className="w-20">序号</th>
              <th className="min-w-[160px]">名称</th>
              <th className="w-28">原分组</th>
              <th className="min-w-[140px]">备注</th>
              <th className="w-28">归属</th>
              <th className="w-28">操作用户</th>
              <th className="w-40">删除时间</th>
              <th className="w-36">操作</th>
            </tr>
          </thead>
          <tbody>
            {list.length === 0 ? (
              <TableEmpty
                colSpan={9}
                loading={loading}
                icon={Trash2}
                title="回收站是空的"
                description="删除的窗口会先放到这里，可以随时恢复。"
              />
            ) : (
              list.map((item) => (
                <tr key={item.id} className={selectedIds.includes(item.id) ? 'is-selected' : undefined}>
                  <td>
                    <input
                      type="checkbox"
                      checked={selectedIds.includes(item.id)}
                      onChange={() => toggleOne(item.id)}
                      className="cursor-pointer"
                    />
                  </td>
                  <td className="tnum text-ink-80">{item.seq}</td>
                  <td className="font-semibold text-ink">{item.name || `窗口 ${item.seq}`}</td>
                  <td className="text-ink-60">{item.groupName || '未分组'}</td>
                  <td className="text-ink-60 max-w-[200px] truncate" title={item.remark}>
                    {item.remark || '-'}
                  </td>
                  <td className="text-ink-80">{item.ownerName || '-'}</td>
                  <td className="text-ink-80">{item.deletedByName || '-'}</td>
                  <td className="text-ink-60 tnum text-fine">{item.deletedTime}</td>
                  <td>
                    <div className="inline-flex items-center gap-2.5">
                      {hasPerm('recycle:recover:selection') && canManageRecycled(item) && (
                        <button
                          onClick={() => openRecoverModal('selection', [item.id])}
                          className="inline-flex items-center justify-center h-7 px-3 rounded-full bg-primary-soft text-primary text-fine font-semibold hover:bg-primary hover:text-white whitespace-nowrap"
                        >
                          恢复
                        </button>
                      )}
                      {hasPerm('recycle:delete:selection') && canManageRecycled(item) && (
                        <button
                          onClick={() => openDeleteDialog('selection', [item.id])}
                          className="link-danger text-fine"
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

      <SelectionBar count={selectedIds.length} unit="个窗口" onClear={() => setSelectedIds([])}>
        {hasPerm('recycle:recover:selection') && allSelectedManageable && (
          <button onClick={() => openRecoverModal('selection', selectedIds)} className="btn btn-pearl">
            <RotateCcw className="w-4 h-4" />
            <span>恢复</span>
          </button>
        )}
        {hasPerm('recycle:delete:selection') && allSelectedManageable && (
          <button onClick={() => openDeleteDialog('selection', selectedIds)} className="btn btn-danger">
            <Trash2 className="w-4 h-4" />
            <span>彻底删除</span>
          </button>
        )}
      </SelectionBar>

      <Pagination
        page={page}
        pageSize={pageSize}
        total={total}
        unit="个已删除窗口"
        onPage={setPage}
        onPageSize={(n) => {
          setPageSize(n);
          setPage(0);
        }}
      />

      {/* Recover Window Modal (1:1 BitBrowser recoverDialog) */}
      {recoverMode !== 'none' && (
        <Modal
          title="恢复窗口"
          width={440}
          onClose={() => setRecoverMode('none')}
          bodyClassName="space-y-3.5"
          footer={<>
            <button
              onClick={() => setRecoverMode('none')}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              disabled={submitting}
              onClick={handleConfirmRecover}
              className="btn btn-primary"
            >
              {submitting ? '恢复中...' : '确定恢复'}
            </button>
          </>}
        >
          <p className="panel !py-2.5 text-fine text-ink-60 leading-relaxed">
            注意：此操作将恢复{recoverMode === 'all' ? '全部' : `选中的 ${recoverTargets.length} 个`}窗口至指定分组（支持保持原分组或默认分组），如需新建分组可前往{' '}
            <button
              type="button"
              onClick={() => {
                setRecoverMode('none');
                onJumpToGroups();
              }}
              className="link"
            >
              分组管理
            </button>{' '}
            进行创建。
          </p>
          <Field label="选择目标分组">
            <select
              value={recoverGroupId}
              onChange={(e) => setRecoverGroupId(e.target.value)}
              className="field w-full"
            >
              <option value="__original__">保持原分组（原分组已删除时回默认分组）</option>
              <option value="">默认分组（未分组）</option>
              {groups.map((g) => (
                <option key={g.id} value={g.id}>
                  {g.groupName}
                </option>
              ))}
            </select>
          </Field>
        </Modal>
      )}

      {/* Permanent Delete Confirm Modal */}
      {deleteDialog.mode !== 'none' && (
        <Modal
          title="彻底删除确认"
          icon={<AlertTriangle className="w-5 h-5 text-danger" />}
          width={420}
          onClose={() => { setDeleteDialog({ mode: 'none', ids: [] }); setDeletePwd(''); }}
          bodyClassName="space-y-3"
          footer={<>
            <button
              onClick={() => { setDeleteDialog({ mode: 'none', ids: [] }); setDeletePwd(''); }}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              disabled={submitting || (requireDeletePwd && !deletePwd.trim())}
              onClick={handleConfirmDelete}
              className="btn btn-danger-solid"
            >
              {submitting ? '删除中...' : '确认彻底删除'}
            </button>
          </>}
        >
          <div className="p-3 rounded-md bg-danger-soft border border-danger/15 text-danger text-caption leading-relaxed">
            {deleteDialog.mode === 'all'
              ? '窗口删除后不可恢复，确认要删除回收站中的全部窗口吗？'
              : `窗口删除后不可恢复，确认要彻底删除已选择的 ${deleteDialog.ids.length} 个窗口吗？`}
          </div>
          {requireDeletePwd && (
            <Field label="登录密码校验（已开启删除保护）">
              <input
                type="password"
                value={deletePwd}
                onChange={(e) => setDeletePwd(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && deletePwd.trim() && handleConfirmDelete()}
                placeholder="请输入当前账号登录密码"
                autoFocus
                className="field w-full"
              />
            </Field>
          )}
        </Modal>
      )}
    </div>
  );
};
