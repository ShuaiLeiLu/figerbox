import React, { useEffect, useState } from 'react';
import { FolderKanban, MoreHorizontal, Plus, Trash2 } from 'lucide-react';
import {
  confirmDialog,
  Menu,
  PageHeader,
  promptDialog,
  RefreshButton,
  SearchBox,
  SelectionBar,
  TableEmpty,
} from '../components/ui';
import { api } from '../api';
import type { Group } from '../types';
import { GroupModal } from '../components/GroupModal';

interface GroupsPageProps {
  refreshToken: number;
  onJumpToGroup: (groupId: string) => void;
  onChanged: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const GroupsPage: React.FC<GroupsPageProps> = ({
  refreshToken,
  onJumpToGroup,
  onChanged,
  onNotify,
}) => {
  const [list, setList] = useState<Group[]>([]);
  const [total, setTotal] = useState(0);
  const [keyword, setKeyword] = useState('');
  const [loading, setLoading] = useState(false);

  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<Group | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);

  const handleBatchDelete = async () => {
    if (!selectedIds.length) return onNotify('请先勾选分组', 'info');
    const ok = await confirmDialog({
      title: `删除 ${selectedIds.length} 个分组`,
      message: '分组删除后不可恢复，确定删除吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.batchDeleteGroups(selectedIds);
      setSelectedIds([]);
      onNotify('分组删除成功', 'success');
      onChanged();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleTransferGroup = async (g: Group) => {
    const uname = await promptDialog({
      title: `转移分组「${g.groupName}」`,
      message: '该分组及分组下的窗口会一并转移给对方。',
      label: '目标成员用户名',
      placeholder: '请输入用户名',
      confirmText: '转移',
    });
    if (!uname || !uname.trim()) return;
    try {
      await api.transferGroup(g.id, uname.trim());
      onNotify('分组归属转移成功', 'success');
      onChanged();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const loadList = async () => {
    setLoading(true);
    try {
      const res = await api.listGroups({ page: 0, pageSize: 200, keyword: keyword.trim() || undefined });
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
  }, [refreshToken]);

  const handleDelete = async (g: Group) => {
    const ok = await confirmDialog({
      title: `删除分组「${g.groupName}」`,
      message: '组内窗口会移出分组，不会被删除。',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteGroup(g.id);
      onNotify('分组已删除', 'success');
      onChanged();
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  return (
    <div className="page">
      <PageHeader title="分组管理">
        <button
          onClick={() => {
            setEditing(null);
            setModalOpen(true);
          }}
          className="btn btn-primary"
        >
          <Plus className="w-4 h-4" />
          <span>创建分组</span>
        </button>
      </PageHeader>

      <div className="toolbar">
        <SearchBox value={keyword} onChange={setKeyword} onSearch={loadList} placeholder="搜索分组名称或备注" />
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
                  checked={list.length > 0 && selectedIds.length === list.length}
                  onChange={() =>
                    setSelectedIds(selectedIds.length === list.length ? [] : list.map((x) => x.id))
                  }
                  className="cursor-pointer"
                />
              </th>
              <th className="w-20">排序号</th>
              <th className="min-w-[180px]">分组名称</th>
              <th className="w-28">窗口数量</th>
              <th className="min-w-[180px]">备注</th>
              <th className="w-44">创建时间</th>
              <th className="w-36">操作</th>
            </tr>
          </thead>
          <tbody>
            {list.length === 0 ? (
              <TableEmpty
                colSpan={7}
                loading={loading}
                icon={FolderKanban}
                title="还没有分组"
                description="点右上角「创建分组」，把窗口按业务或团队分开管理。"
              />
            ) : (
              list.map((g) => (
                <tr key={g.id} className={selectedIds.includes(g.id) ? 'is-selected' : undefined}>
                  <td>
                    <input
                      type="checkbox"
                      checked={selectedIds.includes(g.id)}
                      onChange={() =>
                        setSelectedIds((prev) =>
                          prev.includes(g.id) ? prev.filter((x) => x !== g.id) : [...prev, g.id]
                        )
                      }
                      className="cursor-pointer"
                    />
                  </td>
                  <td className="tnum text-ink-60">{g.sortNum}</td>
                  <td className="font-semibold text-ink">{g.groupName}</td>
                  <td>
                    <span className="tag tnum">
                      {g.profileCount}
                    </span>
                  </td>
                  <td className="text-ink-60">{g.remark || '-'}</td>
                  <td className="text-ink-60 text-fine whitespace-nowrap tnum">{g.createdTime}</td>
                  <td className="whitespace-nowrap">
                    <div className="flex items-center gap-1.5 whitespace-nowrap">
                      <button
                        onClick={() => onJumpToGroup(g.id)}
                        className="inline-flex items-center justify-center h-7 px-3 rounded-full bg-primary-soft text-primary text-fine font-semibold hover:bg-primary hover:text-white whitespace-nowrap"
                      >
                        查看窗口
                      </button>
                      <Menu
                        title={`分组「${g.groupName}」的更多操作`}
                        className="btn-icon"
                        width={136}
                        items={[
                          {
                            label: '编辑',
                            onSelect: () => {
                              setEditing(g);
                              setModalOpen(true);
                            },
                          },
                          { label: '转移归属', onSelect: () => handleTransferGroup(g) },
                          'divider',
                          { label: '删除', danger: true, onSelect: () => handleDelete(g) },
                        ]}
                      >
                        <MoreHorizontal className="w-4 h-4" />
                      </Menu>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      <SelectionBar count={selectedIds.length} unit="个分组" onClear={() => setSelectedIds([])}>
        <button onClick={handleBatchDelete} className="btn btn-danger">
          <Trash2 className="w-4 h-4" />
          <span>删除</span>
        </button>
      </SelectionBar>

      <div className="page-footer">
        <span className="tnum">共 {total} 个分组</span>
      </div>

      <GroupModal
        open={modalOpen}
        editing={editing}
        onClose={() => setModalOpen(false)}
        onSaved={() => {
          onChanged();
          loadList();
        }}
        onNotify={onNotify}
      />
    </div>
  );
};
