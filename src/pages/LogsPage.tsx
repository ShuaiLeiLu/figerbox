import React, { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, ScrollText, ShieldOff, Trash2 } from 'lucide-react';
import {
  confirmDialog,
  DateRange,
  EmptyState,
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
    const ok = await confirmDialog({
      title: `删除 ${selectedIds.length} 条日志`,
      message: '数据删除后不可恢复，确定删除选中的日志吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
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

  return (
    <div className="page">
      <PageHeader
        title="日志"
        tabs={
          <Segment
            value={subTab}
            onChange={(v) => {
              setSubTab(v);
              setPage(0);
            }}
            options={[
              ['action', '操作日志'],
              ['login', '登录日志'],
            ]}
          />
        }
      >
        {subTab === 'action' && currentUser.userType === 1 && !masked && (
          <button
            onClick={() => setMaskConfirmOpen(true)}
            className="btn btn-pearl"
          >
            <ShieldOff className="w-3.5 h-3.5" />
            <span>屏蔽操作日志</span>
          </button>
        )}
      </PageHeader>

      {/* Filter Bar */}
      <div className="toolbar">
        <div className="flex items-center gap-2 flex-wrap">
          <SearchBox
            value={content}
            onChange={setContent}
            onSearch={() => {
              setPage(0);
              loadList();
            }}
            placeholder={subTab === 'action' ? '搜索操作内容' : '搜索用户名或操作'}
            className="w-56"
          />
          {subTab === 'action' && (
            <select
              value={category}
              onChange={(e) => {
                setCategory(e.target.value);
                setPage(0);
              }}
              className="field"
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
              className="field"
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
          {(category || userId || content || dateStart || dateEnd) && (
            <button onClick={handleReset} className="link">
              清除筛选
            </button>
          )}
        </div>
        <RefreshButton loading={loading} onClick={loadList} />
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        {masked && subTab === 'action' ? (
          <EmptyState icon={ShieldOff} title="已屏蔽操作日志" description="主账号已开启屏蔽，当前不再展示团队操作日志。" />
        ) : (
          <table className="data-table">
            <thead>
              <tr>
                {currentUser.userType <= 2 && (
                  <th className="w-10">
                    <input
                      type="checkbox"
                      checked={allChecked}
                      onChange={() => setSelectedIds(allChecked ? [] : list.map((x) => x.id))}
                      className="cursor-pointer"
                    />
                  </th>
                )}
                {subTab === 'action' ? (
                  <>
                    <th className="w-28">分类</th>
                    <th className="w-28">操作</th>
                    <th className="min-w-[260px]">操作内容</th>
                    <th className="w-32">操作用户</th>
                    <th className="w-44">操作时间</th>
                  </>
                ) : (
                  <>
                    <th className="w-36">操作用户</th>
                    <th className="w-28">操作</th>
                    <th className="min-w-[200px]">详情</th>
                    <th className="w-36">IP 地址</th>
                    <th className="w-44">时间</th>
                  </>
                )}
              </tr>
            </thead>
            <tbody>
              {list.length === 0 ? (
                <TableEmpty colSpan={6} loading={loading} icon={ScrollText} title="没有符合条件的日志" />
              ) : (
                list.map((item) => (
                  <tr key={item.id} className={selectedIds.includes(item.id) ? 'is-selected' : undefined}>
                    {currentUser.userType <= 2 && (
                      <td>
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
                          className="cursor-pointer"
                        />
                      </td>
                    )}
                    {subTab === 'action' ? (
                      <>
                        <td>
                          <span className="tag">
                            {CATEGORY_MAP[item.category] || item.category}
                          </span>
                        </td>
                        <td className="font-semibold text-ink">{item.action}</td>
                        <td className="text-ink-80">{item.content}</td>
                        <td className="text-ink-80">{item.username}</td>
                        <td className="text-ink-60 tnum text-fine">
                          {item.createdTime}
                        </td>
                      </>
                    ) : (
                      <>
                        <td className="font-semibold text-ink">{item.username}</td>
                        <td>
                          <span
                            className={`inline-flex px-2 py-0.5 rounded-xs text-fine font-semibold ${item.action === '退出'
                                ? 'bg-parchment text-ink-60'
                                : 'bg-success-soft text-success'
                              }`}
                          >
                            {item.action}
                          </span>
                        </td>
                        <td className="text-ink-80">{item.content}</td>
                        <td className="tnum text-ink-60 text-fine">{item.ipAddr}</td>
                        <td className="text-ink-60 tnum text-fine">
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

      {currentUser.userType <= 2 && (
        <SelectionBar count={selectedIds.length} unit="条日志" onClear={() => setSelectedIds([])}>
          <button onClick={handleDeleteSelected} className="btn btn-danger">
            <Trash2 className="w-4 h-4" />
            <span>删除</span>
          </button>
        </SelectionBar>
      )}

      <Pagination
        page={page}
        pageSize={pageSize}
        total={total}
        unit="条日志"
        onPage={setPage}
        onPageSize={(n) => {
          setPageSize(n);
          setPage(0);
        }}
      />

      {/* Mask Logs Confirm Modal (1:1 BitBrowser) */}
      {maskConfirmOpen && (
        <Modal
          title="屏蔽操作日志"
          icon={<AlertTriangle className="w-5 h-5 text-danger" />}
          width={440}
          onClose={() => setMaskConfirmOpen(false)}
          bodyClassName="text-ink-80 space-y-2 leading-relaxed"
          footer={<>
            <button
              onClick={() => setMaskConfirmOpen(false)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              onClick={handleMaskLogs}
              className="btn btn-danger-solid"
            >
              确认屏蔽
            </button>
          </>}
        >
          <p>您确认要屏蔽操作日志吗？屏蔽操作日志后，主账号和所有员工账号，均不会再显示任何操作日志。</p>
          <p className="text-danger font-semibold">
            注意：屏蔽操作日志为不可逆操作，一旦确认屏蔽，将永远不再显示操作日志！
          </p>
        </Modal>
      )}
    </div>
  );
};
