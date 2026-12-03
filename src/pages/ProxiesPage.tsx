import React, { useEffect, useState } from 'react';
import { CheckCircle2, Globe, Loader2, Plus, Trash2, Upload, Wifi, XCircle } from 'lucide-react';
import {
  confirmDialog,
  PageHeader,
  Pagination,
  RefreshButton,
  SearchBox,
  SelectionBar,
  TableEmpty,
} from '../components/ui';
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
    const ok = await confirmDialog({
      title: `删除 ${ids.length} 条代理`,
      message: '已绑定这些代理的窗口会切换为直连。',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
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

  const handlePublish = async () => {
    if (!selectedIds.length) return onNotify('请先勾选代理', 'info');
    await api.publishProxies(selectedIds, true, false);
    onNotify('已公开选中代理给员工账号', 'success');
    await loadList();
  };

  const handleUnpublish = async () => {
    if (!selectedIds.length) return onNotify('请先勾选代理', 'info');
    const ok = await confirmDialog({
      title: '取消公开',
      message: '取消公开后，员工账号中绑定该代理的窗口将切换为直连模式，确定继续吗？',
      confirmText: '确定',
      danger: true,
    });
    if (!ok) return;
    await api.publishProxies(selectedIds, false, false);
    onNotify('已取消公开选中代理', 'success');
    await loadList();
  };

  const handleExport = () => {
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
  };

  return (
    <div className="page">
      <PageHeader title="代理 IP">
        <button
          onClick={() => {
            setEditing(null);
            setModalMode('batch');
            setModalOpen(true);
          }}
          className="btn btn-pearl"
        >
          <Upload className="w-4 h-4" />
          <span>批量导入</span>
        </button>
        <button
          onClick={() => {
            setEditing(null);
            setModalMode('single');
            setModalOpen(true);
          }}
          className="btn btn-primary"
        >
          <Plus className="w-4 h-4" />
          <span>添加代理</span>
        </button>
      </PageHeader>

      <div className="toolbar">
        <div className="flex items-center gap-2 flex-wrap">
          <SearchBox
            value={keyword}
            onChange={setKeyword}
            onSearch={() => {
              setPage(0);
              loadList();
            }}
            placeholder="搜索主机、IP、地区或备注"
            className="w-64"
          />
          <select
            value={proxyType}
            onChange={(e) => {
              setProxyType(e.target.value);
              setPage(0);
            }}
            aria-label="协议"
            className="field"
          >
            <option value="all">全部协议</option>
            <option value="socks5">SOCKS5</option>
            <option value="http">HTTP</option>
            <option value="https">HTTPS</option>
            <option value="ssh">SSH</option>
          </select>
        </div>
        <div className="flex items-center gap-1">
          {selectedIds.length === 0 && (
            <>
              <button onClick={handleBatchCheck} className="btn btn-pearl">
                检测当前页
              </button>
              <button onClick={handleExport} className="btn btn-pearl">
                导出 CSV
              </button>
            </>
          )}
          <RefreshButton loading={loading} onClick={loadList} />
        </div>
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
              <th className="w-24">协议</th>
              <th className="min-w-[170px]">代理主机 : 端口</th>
              <th className="min-w-[160px]">出口 IP / 地区</th>
              <th className="w-36">时区 / 延迟</th>
              <th className="w-20">绑定窗口</th>
              <th className="w-24">状态</th>
              <th className="min-w-[110px]">备注</th>
              <th className="w-36">操作</th>
            </tr>
          </thead>
          <tbody>
            {list.length === 0 ? (
              <TableEmpty
                colSpan={9}
                loading={loading}
                icon={Globe}
                title="还没有代理 IP"
                description="点右上角「添加代理」录入一条，或用「批量导入」一次粘贴多条。"
              />
            ) : (
              list.map((p) => {
                const isChecking = !!checkingIds[p.id];
                return (
                  <tr key={p.id} className={selectedIds.includes(p.id) ? 'is-selected' : undefined}>
                    <td>
                      <input
                        type="checkbox"
                        checked={selectedIds.includes(p.id)}
                        onChange={() => toggleOne(p.id)}
                        className="cursor-pointer"
                      />
                    </td>
                    <td>
                      <span className="tag uppercase">
                        {p.proxyType}
                      </span>
                    </td>
                    <td>
                      <div className="tnum text-fine text-ink">
                        {p.host}:{p.port}
                      </div>
                      {p.proxyUserName && (
                        <div className="text-fine text-ink-60">账号: {p.proxyUserName}</div>
                      )}
                    </td>
                    <td>
                      {p.lastIp ? (
                        <div>
                          <div className="tnum text-fine text-ink">{p.lastIp}</div>
                          <div className="text-fine text-ink-60">
                            {p.countryName}
                            {p.countryCode ? `(${p.countryCode})` : ''}
                            {p.city ? ` · ${p.city}` : ''}
                          </div>
                        </div>
                      ) : (
                        <span className="text-ink-60">未检测</span>
                      )}
                    </td>
                    <td className="text-fine">
                      <div className="text-ink-80">{p.timeZone || '-'}</div>
                      {p.latencyMs != null && (
                        <div className="text-fine text-success">{p.latencyMs} ms</div>
                      )}
                    </td>
                    <td>
                      <span className="tag">
                        {p.boundCount}
                      </span>
                    </td>
                    <td>
                      {isChecking ? (
                        <span className="inline-flex items-center gap-1 text-primary text-fine">
                          <Loader2 className="w-3.5 h-3.5 animate-spin" /> 检测中
                        </span>
                      ) : p.status === 1 ? (
                        <span className="inline-flex items-center gap-1 text-success text-fine">
                          <CheckCircle2 className="w-3.5 h-3.5" /> 可用
                        </span>
                      ) : p.status === 2 ? (
                        <span className="inline-flex items-center gap-1 text-danger text-fine">
                          <XCircle className="w-3.5 h-3.5" /> 不可用
                        </span>
                      ) : (
                        <span className="text-ink-60 text-fine">未检测</span>
                      )}
                    </td>
                    <td className="text-ink-60 truncate max-w-[140px]">
                      {p.remark || '-'}
                    </td>
                    <td>
                      <div className="flex items-center gap-3">
                        <button
                          onClick={() => handleCheckOne(p.id)}
                          disabled={isChecking}
                          className="link"
                        >
                          检测
                        </button>
                        <button
                          onClick={() => {
                            setEditing(p);
                            setModalMode('single');
                            setModalOpen(true);
                          }}
                          className="link"
                        >
                          编辑
                        </button>
                        <button
                          onClick={() => handleDelete([p.id])}
                          className="link-danger"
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

      <SelectionBar count={selectedIds.length} unit="条代理" onClear={() => setSelectedIds([])}>
        <button onClick={handleBatchCheck} className="btn btn-pearl">
          <Wifi className="w-4 h-4" />
          <span>检测</span>
        </button>
        <button onClick={handlePublish} className="btn btn-pearl">
          公开给员工
        </button>
        <button onClick={handleUnpublish} className="btn btn-pearl">
          取消公开
        </button>
        <button onClick={handleExport} className="btn btn-pearl">
          导出 CSV
        </button>
        <button onClick={() => handleDelete(selectedIds)} className="btn btn-danger">
          <Trash2 className="w-4 h-4" />
          <span>删除</span>
        </button>
      </SelectionBar>

      <Pagination
        page={page}
        pageSize={pageSize}
        total={total}
        unit="条代理"
        onPage={setPage}
        onPageSize={(n) => {
          setPageSize(n);
          setPage(0);
        }}
      />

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
