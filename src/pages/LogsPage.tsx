import React, { useCallback, useEffect, useState } from 'react';
import { Search, RefreshCw, Trash2, ShieldOff, AlertTriangle } from 'lucide-react';
import { api } from '../api';
import type { OperationLogItem, UserAccount } from '../types';

interface LogsPageProps {
  currentUser: UserAccount;
  teamUsers: UserAccount[];
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const CATEGORY_MAP: Record<string, string> = {
  browsers: '窗口管理',
  groups: '分组管理',
  proxies: '代理管理',
  extensions: '扩展管理',
  users: '员工管理',
  roles: '角色管理',
  setting: '系统设置',
  app: '软件操作',
};

export const LogsPage: React.FC<LogsPageProps> = ({ currentUser, teamUsers, onNotify }) => {
  const [subTab, setSubTab] = useState<'action' | 'login'>('action');
  const [list, setList] = useState<OperationLogItem[]>([]);
  const [total, setTotal] = useState(0);
  const [masked, setMasked] = useState(false);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(20);
  const [loading, setLoading] = useState(false);

  // Filters (1:1 BitBrowser logs SearchFilter)
  const [category, setCategory] = useState('');
  const [userId, setUserId] = useState('');
  const [content, setContent] = useState('');
  const [dateStart, setDateStart] = useState('');
  const [dateEnd, setDateEnd] = useState('');

  const [selectedIds, setSelectedIds] = useState<number[]>([]);
  const [maskConfirmOpen, setMaskConfirmOpen] = useState(false);

  const loadList = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.listLogs({
        page,
        pageSize,
        logKind: subTab,
        category: subTab === 'action' ? category || undefined : undefined,
        userId: userId || undefined,
        content: content.trim() || undefined,
        dateStart: dateStart || undefined,
        dateEnd: dateEnd || undefined,
      });
      setList(res.list || []);
      setTotal(res.totalNum || 0);
      setMasked(Boolean(res.masked));
      setSelectedIds([]);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  }, [page, pageSize, subTab, category, userId, content, dateStart, dateEnd, onNotify]);

  useEffect(() => {
    loadList();
  }, [loadList]);

  const handleDeleteSelected = async () => {
    if (!selectedIds.length) return onNotify('请选择要删除的日志', 'info');
    if (!window.confirm('数据删除后不可恢复，确定删除选中的日志吗？')) return;
    try {
      await api.deleteLogs(selectedIds);
      onNotify('删除日志成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleMaskLogs = async () => {
    try {
      await api.maskLogs();
      setMaskConfirmOpen(false);
      onNotify('屏蔽操作日志成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleReset = () => {
    setCategory('');
    setUserId('');
    setContent('');
    setDateStart('');
    setDateEnd('');
    setPage(0);
  };

  const allChecked = list.length > 0 && selectedIds.length === list.length;
  const totalPages = Math.max(1, Math.ceil(total / pageSize));

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Top Bar: Tabs + Actions */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-4">
          <div className="inline-flex rounded-[9px] bg-[#f1f5fb] p-1 text-[13px]">
            <button
              onClick={() => {
                setSubTab('action');
                setPage(0);
              }}
              className={`px-3.5 py-1.5 rounded-[7px] transition ${
                subTab === 'action'
                  ? 'bg-white text-[#2563eb] font-semibold shadow-xs'
                  : 'text-[#64748b] hover:text-[#334155]'
              }`}
            >
              操作日志
            </button>
            <button
              onClick={() => {
                setSubTab('login');
                setPage(0);
              }}
              className={`px-3.5 py-1.5 rounded-[7px] transition ${
                subTab === 'login'
                  ? 'bg-white text-[#2563eb] font-semibold shadow-xs'
                  : 'text-[#64748b] hover:text-[#334155]'
              }`}
            >
              登录日志
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {currentUser.userType <= 2 && selectedIds.length > 0 && (
            <button
              onClick={handleDeleteSelected}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] border border-red-200 bg-red-50 text-red-600 text-[12.5px] hover:bg-red-100 transition"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>删除日志 ({selectedIds.length})</span>
            </button>
          )}
          {subTab === 'action' && currentUser.userType === 1 && !masked && (
            <button
              onClick={() => setMaskConfirmOpen(true)}
              className="inline-flex items-center gap-1.5 h-[32px] px-3 rounded-[8px] border border-[#dce4f2] bg-white text-[#64748b] text-[12.5px] hover:border-red-300 hover:text-red-500 transition"
            >
              <ShieldOff className="w-3.5 h-3.5" />
              <span>屏蔽操作日志</span>
            </button>
          )}
          <button
            onClick={loadList}
            title="刷新"
            className="w-8 h-8 flex items-center justify-center rounded-[8px] border border-[#e2e8f0] text-[#64748b] hover:text-[#2563eb] hover:border-[#2563eb] transition"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Filter Bar */}
      <div className="px-5 py-2.5 bg-[#fafcff] border-b border-[#f0f4fa] flex flex-wrap items-center gap-2 text-[12px]">
        {subTab === 'action' && (
          <select
            value={category}
            onChange={(e) => {
              setCategory(e.target.value);
              setPage(0);
            }}
            className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
          >
            <option value="">全部分类</option>
            {Object.entries(CATEGORY_MAP).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        )}

        {currentUser.userType <= 3 && (
          <select
            value={userId}
            onChange={(e) => {
              setUserId(e.target.value);
              setPage(0);
            }}
            className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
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

        <input
          value={content}
          onChange={(e) => setContent(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && (setPage(0), loadList())}
          placeholder={subTab === 'action' ? '输入操作内容搜索' : '输入用户名或操作搜索'}
          className="h-[30px] w-48 px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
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
          onClick={handleReset}
          className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] bg-white text-[#64748b] hover:text-[#334155] transition"
        >
          重置
        </button>
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        {masked && subTab === 'action' ? (
          <div className="h-full flex flex-col items-center justify-center text-[#94a3b8] gap-2">
            <ShieldOff className="w-10 h-10 opacity-40" />
            <div className="text-[14px] font-medium text-[#64748b]">已屏蔽操作日志</div>
            <div className="text-[12px]">主账号已开启屏蔽，当前不再展示团队操作日志。</div>
          </div>
        ) : (
          <table className="w-full border-collapse text-left">
            <thead className="sticky top-0 z-10 bg-[#f7f9fc] text-[#64748b] text-[12px] border-b border-[#eff3f9]">
              <tr>
                {currentUser.userType <= 2 && (
                  <th className="w-10 py-3 pl-5 pr-2">
                    <input
                      type="checkbox"
                      checked={allChecked}
                      onChange={() => setSelectedIds(allChecked ? [] : list.map((x) => x.id))}
                      className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                    />
                  </th>
                )}
                {subTab === 'action' ? (
                  <>
                    <th className="w-28 py-3 px-3 font-medium">分类</th>
                    <th className="w-28 py-3 px-3 font-medium">操作</th>
                    <th className="min-w-[260px] py-3 px-3 font-medium">操作内容</th>
                    <th className="w-32 py-3 px-3 font-medium">操作用户</th>
                    <th className="w-44 py-3 px-3 font-medium">操作时间</th>
                  </>
                ) : (
                  <>
                    <th className="w-36 py-3 px-3 font-medium">操作用户</th>
                    <th className="w-28 py-3 px-3 font-medium">操作</th>
                    <th className="min-w-[200px] py-3 px-3 font-medium">详情</th>
                    <th className="w-36 py-3 px-3 font-medium">IP 地址</th>
                    <th className="w-44 py-3 px-3 font-medium">时间</th>
                  </>
                )}
              </tr>
            </thead>
            <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
              {list.length === 0 ? (
                <tr>
                  <td colSpan={6} className="py-24 text-center text-[#94a3b8]">
                    {loading ? '加载中...' : '暂无日志记录'}
                  </td>
                </tr>
              ) : (
                list.map((item) => (
                  <tr key={item.id} className="hover:bg-[#f8fbff] transition">
                    {currentUser.userType <= 2 && (
                      <td className="py-2.5 pl-5 pr-2">
                        <input
                          type="checkbox"
                          checked={selectedIds.includes(item.id)}
                          onChange={() =>
                            setSelectedIds((prev) =>
                              prev.includes(item.id)
                                ? prev.filter((x) => x !== item.id)
                                : [...prev, item.id]
                            )
                          }
                          className="rounded border-[#cbd5e1] accent-[#2563eb] cursor-pointer"
                        />
                      </td>
                    )}
                    {subTab === 'action' ? (
                      <>
                        <td className="py-2.5 px-3">
                          <span className="inline-flex px-2 py-0.5 rounded bg-[#eff5ff] text-[#2563eb] text-[11.5px] font-medium">
                            {CATEGORY_MAP[item.category] || item.category}
                          </span>
                        </td>
                        <td className="py-2.5 px-3 font-medium text-[#1e293b]">{item.action}</td>
                        <td className="py-2.5 px-3 text-[#475569]">{item.content}</td>
                        <td className="py-2.5 px-3 text-[#475569]">{item.username}</td>
                        <td className="py-2.5 px-3 text-[#64748b] font-mono text-[12px]">
                          {item.createdTime}
                        </td>
                      </>
                    ) : (
                      <>
                        <td className="py-2.5 px-3 font-medium text-[#1e293b]">{item.username}</td>
                        <td className="py-2.5 px-3">
                          <span
                            className={`inline-flex px-2 py-0.5 rounded text-[11.5px] font-medium ${
                              item.action === '退出'
                                ? 'bg-slate-100 text-slate-600'
                                : 'bg-emerald-50 text-emerald-700'
                            }`}
                          >
                            {item.action}
                          </span>
                        </td>
                        <td className="py-2.5 px-3 text-[#475569]">{item.content}</td>
                        <td className="py-2.5 px-3 font-mono text-[#64748b] text-[12px]">{item.ipAddr}</td>
                        <td className="py-2.5 px-3 text-[#64748b] font-mono text-[12px]">
                          {item.createdTime}
                        </td>
                      </>
                    )}
                  </tr>
                ))
              )}
            </tbody>
          </table>
        )}
      </div>

      {/* Footer Pagination */}
      <div className="px-5 py-2.5 border-t border-[#edf2fa] bg-[#fafcff] flex items-center justify-between text-[12px] text-[#64748b]">
        <div>共 {total} 条日志</div>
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

      {/* Mask Logs Confirm Modal (1:1 BitBrowser) */}
      {maskConfirmOpen && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[440px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 text-red-500" />
              <span className="text-[14.5px] font-semibold text-[#1e293b]">屏蔽操作日志</span>
            </div>
            <div className="p-5 text-[13px] text-[#475569] space-y-2 leading-relaxed">
              <p>您确认要屏蔽操作日志吗？屏蔽操作日志后，主账号和所有员工账号，均不会再显示任何操作日志。</p>
              <p className="text-red-600 font-medium">
                注意：屏蔽操作日志为不可逆操作，一旦确认屏蔽，将永远不再显示操作日志！
              </p>
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setMaskConfirmOpen(false)}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                onClick={handleMaskLogs}
                className="h-[34px] px-4 rounded-[8px] bg-red-600 text-white text-[13px] font-medium hover:bg-red-700"
              >
                确认屏蔽
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
