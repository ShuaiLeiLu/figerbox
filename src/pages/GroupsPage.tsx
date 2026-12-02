import React, { useEffect, useState } from 'react';
import { Plus, Search, RefreshCw, Edit3, Trash2, ExternalLink } from 'lucide-react';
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
    if (!window.confirm(`确定批量删除选中的 ${selectedIds.length} 个分组吗？分组删除后不可恢复！`)) return;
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
    const uname = window.prompt(`修改分组「${g.groupName}」归属用户（该分组及分组下窗口将一并转移）\n请输入目标成员用户名：`);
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
    if (!window.confirm(`确定删除分组「${g.groupName}」吗？（组内窗口将移出分组，不会被删除）`)) return;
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
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header action bar */}
      <div className="px-5 py-4 border-b border-[#f0f4fa] flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <button
            onClick={() => {
              setEditing(null);
              setModalOpen(true);
            }}
            className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
          >
            <Plus className="w-4 h-4" />
            <span>创建分组</span>
          </button>
          {selectedIds.length > 0 && (
            <button
              onClick={handleBatchDelete}
              className="inline-flex items-center gap-1.5 h-[34px] px-3 rounded-[8px] border border-red-200 bg-red-50 text-red-600 text-[12.5px] hover:bg-red-100 transition"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>批量删除 ({selectedIds.length})</span>
            </button>
          )}
        </div>

        <div className="flex items-center gap-2.5">
          <div className="relative flex items-center">
            <input
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && loadList()}
              placeholder="搜索分组名称或备注"
              className="w-[236px] h-[34px] pl-3.5 pr-9 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white focus:bg-white text-[12.5px] focus:outline-none focus:border-[#2563eb] transition"
            />
            <button onClick={loadList} className="absolute right-2.5 text-[#64748b] hover:text-[#2563eb]">
              <Search className="w-4 h-4" />
            </button>
          </div>
          <button
            onClick={loadList}
            title="刷新"
            className="w-[34px] h-[34px] flex items-center justify-center rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] text-[#64748b] hover:bg-white hover:text-[#2563eb] hover:border-[#2563eb]/50 transition"
          >
            <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        <table className="w-full border-collapse text-left">
          <thead className="sticky top-0 z-10 bg-[#f5f7fb] text-[#606a7c] text-[12px] border-b border-[#edf2fa]">
            <tr>
              <th className="w-10 py-2.5 pl-5 pr-2">
                <input
                  type="checkbox"
                  checked={list.length > 0 && selectedIds.length === list.length}
                  onChange={() =>
                    setSelectedIds(selectedIds.length === list.length ? [] : list.map((x) => x.id))
                  }
                  className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                />
              </th>
              <th className="w-20 py-2.5 px-2 font-medium">排序号</th>
              <th className="min-w-[180px] py-2.5 px-2 font-medium">分组名称</th>
              <th className="w-28 py-2.5 px-2 font-medium">窗口数量</th>
              <th className="min-w-[180px] py-2.5 px-2 font-medium">备注</th>
              <th className="w-44 py-2.5 px-2 font-medium whitespace-nowrap">创建时间</th>
              <th className="w-56 py-2.5 px-2 font-medium whitespace-nowrap">操作</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
            {list.length === 0 ? (
              <tr>
                <td colSpan={6} className="py-16 text-center text-[#94a3b8]">
                  {loading ? '正在加载分组...' : '暂无分组，点击左上角「创建分组」管理你的浏览器窗口'}
                </td>
              </tr>
            ) : (
              list.map((g) => (
                <tr key={g.id} className="hover:bg-[#f7faff] transition">
                  <td className="py-2.5 pl-5 pr-2">
                    <input
                      type="checkbox"
                      checked={selectedIds.includes(g.id)}
                      onChange={() =>
                        setSelectedIds((prev) =>
                          prev.includes(g.id) ? prev.filter((x) => x !== g.id) : [...prev, g.id]
                        )
                      }
                      className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                    />
                  </td>
                  <td className="py-2.5 px-2 font-mono text-[#64748b]">{g.sortNum}</td>
                  <td className="py-2.5 px-2 font-medium text-[#1f2937]">{g.groupName}</td>
                  <td className="py-2.5 px-2">
                    <span className="px-2 py-0.5 rounded-full bg-[#edf3ff] text-[#2468f2] text-[12px] font-medium">
                      {g.profileCount}
                    </span>
                  </td>
                  <td className="py-2.5 px-2 text-[#64748b]">{g.remark || '-'}</td>
                  <td className="py-2.5 px-2 text-[#64748b] text-[12px] whitespace-nowrap">{g.createdTime}</td>
                  <td className="py-2.5 px-2 whitespace-nowrap">
                    <div className="flex items-center gap-3 whitespace-nowrap">
                      <button
                        onClick={() => onJumpToGroup(g.id)}
                        className="inline-flex items-center gap-1 text-[#2468f2] hover:underline whitespace-nowrap"
                      >
                        <ExternalLink className="w-3.5 h-3.5 shrink-0" />
                        查看窗口
                      </button>
                      <button
                        onClick={() => {
                          setEditing(g);
                          setModalOpen(true);
                        }}
                        className="inline-flex items-center gap-1 text-[#475569] hover:text-[#2468f2] whitespace-nowrap"
                      >
                        <Edit3 className="w-3.5 h-3.5 shrink-0" />
                        编辑
                      </button>
                      <button
                        onClick={() => handleTransferGroup(g)}
                        className="inline-flex items-center gap-1 text-[#475569] hover:text-[#2468f2] whitespace-nowrap"
                      >
                        转移归属
                      </button>
                      <button
                        onClick={() => handleDelete(g)}
                        className="inline-flex items-center gap-1 text-red-500 hover:text-red-600 whitespace-nowrap"
                      >
                        <Trash2 className="w-3.5 h-3.5 shrink-0" />
                        删除
                      </button>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      {/* Footer */}
      <div className="px-4 py-2.5 border-t border-[#edf2fa] bg-[#fafcff] flex items-center justify-between text-[12px] text-[#64748b]">
        <span>共 {total} 个分组</span>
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
