import React, { useEffect, useState } from 'react';
import {
  Plus,
  Upload,
  Search,
  RefreshCw,
  Wifi,
  Trash2,
  Edit3,
  Loader2,
  CheckCircle2,
  XCircle,
  ChevronLeft,
  ChevronRight,
} from 'lucide-react';
import { api } from '../api';
import type { ProxyItem } from '../types';
import { ProxyModal } from '../components/ProxyModal';

interface ProxiesPageProps {
  refreshToken: number;
  onChanged: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const ProxiesPage: React.FC<ProxiesPageProps> = ({
  refreshToken,
  onChanged,
  onNotify,
}) => {
  const [list, setList] = useState<ProxyItem[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(20);
  const [keyword, setKeyword] = useState('');
  const [proxyType, setProxyType] = useState('all');
  const [loading, setLoading] = useState(false);

  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [checkingIds, setCheckingIds] = useState<Record<string, boolean>>({});

  const [modalOpen, setModalOpen] = useState(false);
  const [modalMode, setModalMode] = useState<'single' | 'batch'>('single');
  const [editing, setEditing] = useState<ProxyItem | null>(null);

  const loadList = async () => {
    setLoading(true);
    try {
      const res = await api.listProxies({
        page,
        pageSize,
        keyword: keyword.trim() || undefined,
        proxyType: proxyType === 'all' ? undefined : proxyType,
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
  }, [page, pageSize, proxyType, refreshToken]);

  const allChecked = list.length > 0 && list.every((x) => selectedIds.includes(x.id));
  const toggleAll = () => {
    setSelectedIds(allChecked ? [] : list.map((x) => x.id));
  };
  const toggleOne = (id: string) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const handleCheckOne = async (id: string) => {
    setCheckingIds((prev) => ({ ...prev, [id]: true }));
    try {
      const updated = await api.checkProxyById(id);
      setList((prev) => prev.map((x) => (x.id === id ? updated : x)));
      onNotify(`检测成功: ${updated.lastIp} (${updated.countryName})`, 'success');
    } catch (e: unknown) {
      await loadList();
      onNotify(`检测失败: ${String((e as Error).message || e)}`, 'error');
    } finally {
      setCheckingIds((prev) => ({ ...prev, [id]: false }));
    }
  };

  const handleBatchCheck = async () => {
    const targets = selectedIds.length ? selectedIds : list.map((x) => x.id);
    if (!targets.length) return onNotify('暂无可检测的代理', 'info');
    onNotify(`开始并发检测 ${targets.length} 条代理...`, 'info');
    await Promise.allSettled(targets.map((id) => handleCheckOne(id)));
  };

  const handleDelete = async (ids: string[]) => {
    if (!ids.length) return onNotify('请先勾选要删除的代理', 'info');
    if (!window.confirm(`确定删除选中的 ${ids.length} 条代理吗？（已绑定该代理的窗口将切换为直连）`)) return;
    try {
      await api.deleteProxies(ids);
      setSelectedIds((prev) => prev.filter((x) => !ids.includes(x)));
      onChanged();
      await loadList();
      onNotify('代理已删除', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const totalPages = Math.max(1, Math.ceil(total / pageSize));

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Row 1: Action Bar */}
      <div className="px-5 pt-4 pb-3 flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <button
            onClick={() => {
              setEditing(null);
              setModalMode('single');
              setModalOpen(true);
            }}
            className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_3px_10px_rgba(37,99,235,0.28)] transition"
          >
            <Plus className="w-4 h-4" />
            <span>添加代理</span>
          </button>
          <button
            onClick={() => {
              setEditing(null);
              setModalMode('batch');
              setModalOpen(true);
            }}
            className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] border border-[#dce5f4] bg-[#f8fafd] text-[#334155] text-[13px] font-medium hover:bg-white hover:border-[#2563eb] hover:text-[#2563eb] transition"
          >
            <Upload className="w-3.5 h-3.5" />
            <span>批量导入</span>
          </button>
          <button
            onClick={async () => {
              if (!selectedIds.length) return onNotify('请先勾选代理', 'info');
              await api.publishProxies(selectedIds, true, false);
              onNotify('已公开选中代理给员工账号', 'success');
              await loadList();
            }}
            className="h-[34px] px-3 rounded-[8px] border border-[#dce5f4] bg-white text-[#475569] text-[12px] hover:border-[#2563eb] hover:text-[#2563eb] transition"
          >
            公开给员工
          </button>
          <button
            onClick={async () => {
              if (!selectedIds.length) return onNotify('请先勾选代理', 'info');
              if (!window.confirm('取消公开后，员工账号中绑定该代理的窗口将切换为直连模式，确定继续？')) return;
              await api.publishProxies(selectedIds, false, false);
              onNotify('已取消公开选中代理', 'success');
              await loadList();
            }}
            className="h-[34px] px-3 rounded-[8px] border border-[#dce5f4] bg-white text-[#475569] text-[12px] hover:border-amber-400 hover:text-amber-600 transition"
          >
            取消公开
          </button>
          <button
            onClick={() => {
              const rows = (selectedIds.length ? list.filter((x) => selectedIds.includes(x.id)) : list);
              if (!rows.length) return onNotify('暂无可导出的代理', 'info');
              const csv = [
                'proxyType,host,port,proxyUserName,proxyPassword,remark,lastIp,countryName',
                ...rows.map((p) =>
                  [p.proxyType, p.host, p.port, p.proxyUserName, p.proxyPassword, p.remark, p.lastIp, p.countryName]
                    .map((v) => `"${String(v ?? '').replace(/"/g, '""')}"`)
                    .join(',')
                ),
              ].join('\n');
              const blob = new Blob(['\uFEFF' + csv], { type: 'text/csv;charset=utf-8' });
              const u = URL.createObjectURL(blob);
              const a = document.createElement('a');
              a.href = u;
              a.download = `导出代理IP_${rows.length}条.csv`;
              a.click();
              URL.revokeObjectURL(u);
              onNotify(`已导出 ${rows.length} 条代理`, 'success');
            }}
            className="h-[34px] px-3 rounded-[8px] border border-[#dce5f4] bg-white text-[#475569] text-[12px] hover:border-[#2563eb] hover:text-[#2563eb] transition"
          >
            导出 CSV
          </button>
        </div>

        <div className="flex items-center gap-2.5">
          <select
            value={proxyType}
            onChange={(e) => {
              setProxyType(e.target.value);
              setPage(0);
            }}
            className="h-[34px] px-3 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white text-[12.5px] text-[#334155] focus:bg-white focus:outline-none focus:border-[#2563eb] transition"
          >
            <option value="all">全部协议</option>
            <option value="socks5">SOCKS5</option>
            <option value="http">HTTP</option>
            <option value="https">HTTPS</option>
            <option value="ssh">SSH</option>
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
              placeholder="搜索主机、IP、地区或备注"
              className="w-[236px] h-[34px] pl-3.5 pr-9 rounded-[8px] border border-[#e3eaf5] bg-[#f8fafd] hover:bg-white focus:bg-white text-[12.5px] focus:outline-none focus:border-[#2563eb] transition"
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

      {/* Row 2: Sub-toolbar */}
      <div className="px-5 py-2.5 border-y border-[#f0f4fa] bg-[#fafcff] flex items-center justify-between text-[12px]">
        <div className="flex items-center gap-2">
          <button
            onClick={handleBatchCheck}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-[#dce4f2] bg-white text-[#334155] hover:border-[#2468f2] hover:text-[#2468f2]"
          >
            <Wifi className="w-3.5 h-3.5" />
            <span>{selectedIds.length ? `批量检测 (${selectedIds.length})` : '检测当前页'}</span>
          </button>
          <button
            onClick={() => handleDelete(selectedIds)}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded border border-[#dce4f2] bg-white text-[#334155] hover:border-red-300 hover:text-red-500"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>批量删除</span>
          </button>
        </div>

        <button
          onClick={loadList}
          className="inline-flex items-center gap-1 text-[#56647a] hover:text-[#2468f2]"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          刷新
        </button>
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        <table className="w-full border-collapse text-left">
          <thead className="sticky top-0 z-10 bg-[#f5f7fb] text-[#606a7c] text-[12px] border-b border-[#edf2fa]">
            <tr>
              <th className="w-10 py-2.5 pl-4 pr-2">
                <input
                  type="checkbox"
                  checked={allChecked}
                  onChange={toggleAll}
                  className="rounded border-[#cbd5e1] accent-[#2468f2] cursor-pointer"
                />
              </th>
              <th className="w-24 py-2.5 px-2 font-medium">协议</th>
              <th className="min-w-[170px] py-2.5 px-2 font-medium">代理主机 : 端口</th>
              <th className="min-w-[160px] py-2.5 px-2 font-medium">出口 IP / 地区</th>
              <th className="w-36 py-2.5 px-2 font-medium">时区 / 延迟</th>
              <th className="w-20 py-2.5 px-2 font-medium">绑定窗口</th>
              <th className="w-24 py-2.5 px-2 font-medium">状态</th>
              <th className="min-w-[110px] py-2.5 px-2 font-medium">备注</th>
              <th className="w-36 py-2.5 px-2 font-medium">操作</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[#f1f5f9] text-[12.5px] text-[#334155]">
            {list.length === 0 ? (
              <tr>
                <td colSpan={9} className="py-16 text-center text-[#94a3b8]">
                  {loading ? '正在加载代理池...' : '暂无代理 IP，点击「添加代理」或「批量导入」'}
                </td>
              </tr>
            ) : (
              list.map((p) => {
                const isChecking = !!checkingIds[p.id];
                return (
                  <tr key={p.id} className="hover:bg-[#f7faff] transition">
                    <td className="py-2.5 pl-4 pr-2">
                      <input
                        type="checkbox"
                        checked={selectedIds.includes(p.id)}
                        onChange={() => toggleOne(p.id)}
                        className="rounded border-[#cbd5e1] accent-[#2468f2] cursor-pointer"
                      />
                    </td>
                    <td className="py-2.5 px-2">
                      <span className="inline-block px-2 py-0.5 rounded bg-[#edf3ff] text-[#2468f2] text-[11px] font-semibold uppercase">
                        {p.proxyType}
                      </span>
                    </td>
                    <td className="py-2.5 px-2">
                      <div className="font-mono text-[12px] text-[#1f2937]">
                        {p.host}:{p.port}
                      </div>
                      {p.proxyUserName && (
                        <div className="text-[11px] text-[#94a3b8]">账号: {p.proxyUserName}</div>
                      )}
                    </td>
                    <td className="py-2.5 px-2">
                      {p.lastIp ? (
                        <div>
                          <div className="font-mono text-[12px] text-[#1f2937]">{p.lastIp}</div>
                          <div className="text-[11px] text-[#64748b]">
                            {p.countryName}
                            {p.countryCode ? `(${p.countryCode})` : ''}
                            {p.city ? ` · ${p.city}` : ''}
                          </div>
                        </div>
                      ) : (
                        <span className="text-[#94a3b8]">未检测</span>
                      )}
                    </td>
                    <td className="py-2.5 px-2 text-[12px]">
                      <div className="text-[#475569]">{p.timeZone || '-'}</div>
                      {p.latencyMs != null && (
                        <div className="text-[11px] text-emerald-600">{p.latencyMs} ms</div>
                      )}
                    </td>
                    <td className="py-2.5 px-2">
                      <span className="px-2 py-0.5 rounded-full bg-[#f1f5f9] text-[#475569] text-[12px]">
                        {p.boundCount}
                      </span>
                    </td>
                    <td className="py-2.5 px-2">
                      {isChecking ? (
                        <span className="inline-flex items-center gap-1 text-[#2468f2] text-[12px]">
                          <Loader2 className="w-3.5 h-3.5 animate-spin" /> 检测中
                        </span>
                      ) : p.status === 1 ? (
                        <span className="inline-flex items-center gap-1 text-emerald-600 text-[12px]">
                          <CheckCircle2 className="w-3.5 h-3.5" /> 可用
                        </span>
                      ) : p.status === 2 ? (
                        <span className="inline-flex items-center gap-1 text-red-500 text-[12px]">
                          <XCircle className="w-3.5 h-3.5" /> 不可用
                        </span>
                      ) : (
                        <span className="text-[#94a3b8] text-[12px]">未检测</span>
                      )}
                    </td>
                    <td className="py-2.5 px-2 text-[#64748b] truncate max-w-[140px]">
                      {p.remark || '-'}
                    </td>
                    <td className="py-2.5 px-2">
                      <div className="flex items-center gap-2 text-[12px]">
                        <button
                          onClick={() => handleCheckOne(p.id)}
                          disabled={isChecking}
                          className="text-[#2468f2] hover:underline disabled:opacity-40"
                        >
                          检测
                        </button>
                        <button
                          onClick={() => {
                            setEditing(p);
                            setModalMode('single');
                            setModalOpen(true);
                          }}
                          className="inline-flex items-center gap-0.5 text-[#475569] hover:text-[#2468f2]"
                        >
                          <Edit3 className="w-3 h-3" /> 编辑
                        </button>
                        <button
                          onClick={() => handleDelete([p.id])}
                          className="text-red-500 hover:text-red-600"
                        >
                          删除
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {/* Pagination Footer */}
      <div className="px-4 py-2.5 border-t border-[#edf2fa] bg-[#fafcff] flex items-center justify-between text-[12px] text-[#64748b]">
        <span>共 {total} 条代理</span>
        <div className="flex items-center gap-2">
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
          <button
            disabled={page <= 0}
            onClick={() => setPage((p) => Math.max(0, p - 1))}
            className="w-7 h-7 flex items-center justify-center rounded border border-[#dce4f2] bg-white disabled:opacity-40"
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>
          <span className="px-2 py-0.5 rounded bg-[#2468f2] text-white font-medium">{page + 1}</span>
          <span>/ {totalPages}</span>
          <button
            disabled={page + 1 >= totalPages}
            onClick={() => setPage((p) => Math.min(totalPages - 1, p + 1))}
            className="w-7 h-7 flex items-center justify-center rounded border border-[#dce4f2] bg-white disabled:opacity-40"
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      <ProxyModal
        open={modalOpen}
        mode={modalMode}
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
