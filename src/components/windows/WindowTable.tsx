import React from 'react';
import {
  Apple,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ExternalLink,
  Loader2,
  Monitor,
  MoreHorizontal,
  Plus,
  Star,
  Terminal,
} from 'lucide-react';
import { Menu, TableEmpty, type MenuEntry } from '../ui';
import type { BrowserProfile } from '../../types';

export type SortColumn = 'seq' | 'createdTime' | 'lastOpenTime';

interface WindowTableProps {
  list: BrowserProfile[];
  loading: boolean;
  filtered: boolean;
  showOwner: boolean;
  selectedIds: string[];
  sortBy: SortColumn;
  sortDir: 'asc' | 'desc';
  openingMessages: Record<string, string>;
  onSort: (col: SortColumn) => void;
  onToggleAll: () => void;
  onToggleOne: (id: string) => void;
  onCreate: () => void;
  onOpen: (item: BrowserProfile) => void;
  onClose: (item: BrowserProfile) => void;
  onStopOpening: (item: BrowserProfile) => void;
  onBringToFront: (item: BrowserProfile) => void;
  onToggleFavorite: (item: BrowserProfile) => void;
  onCopyTotp: (item: BrowserProfile) => void;
  rowMenu: (item: BrowserProfile) => MenuEntry[];
}

const shortTime = (t: string) => (!t ? '-' : t.length >= 16 ? t.slice(5, 16) : t);

const OsIcon: React.FC<{ osName?: string }> = ({ osName }) => {
  const s = (osName || '').toLowerCase();
  const Icon = s.includes('mac') ? Apple : s.includes('linux') ? Terminal : Monitor;
  return <Icon className="w-4 h-4 text-ink-60" />;
};

const ProxyCell: React.FC<{ item: BrowserProfile }> = ({ item }) => {
  const direct = item.proxyType === 'noproxy' || !item.host;
  const place = item.lastCountry
    ? `${item.lastCountry}${item.lastCountryCode ? `(${item.lastCountryCode})` : ''}`
    : direct
      ? ''
      : `${item.host}:${item.port}`;
  return (
    <>
      <div className="flex items-center gap-2">
        <span className="tnum text-ink">{item.lastIp || (direct ? '本机网络' : `${item.host}:${item.port}`)}</span>
        <span className="tag uppercase">{direct ? '直连' : item.proxyType}</span>
      </div>
      {place && <div className="text-fine text-ink-60 truncate max-w-[200px] mt-0.5">{place}</div>}
    </>
  );
};

export const WindowTable: React.FC<WindowTableProps> = (props) => {
  const { list, selectedIds, sortBy, sortDir, openingMessages } = props;
  const allChecked = list.length > 0 && list.every((x) => selectedIds.includes(x.id));

  const sortHeader = (col: SortColumn, label: string, className: string) => {
    const active = sortBy === col;
    const Icon = !active ? ArrowUpDown : sortDir === 'asc' ? ArrowUp : ArrowDown;
    return (
      <th className={className} aria-sort={active ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'}>
        <button type="button" onClick={() => props.onSort(col)} className="inline-flex items-center gap-1 hover:text-ink">
          {label}
          <Icon className={`w-3 h-3 ${active ? 'text-ink' : 'opacity-50'}`} />
        </button>
      </th>
    );
  };

  return (
    <div className="flex-1 overflow-auto">
      <table className="data-table has-actions">
        <thead>
          <tr>
            <th className="w-10">
              <input type="checkbox" aria-label="全选本页" checked={allChecked} onChange={props.onToggleAll} />
            </th>
            {sortHeader('seq', '序号', 'w-16')}
            <th className="min-w-[200px]">窗口</th>
            <th className="w-28">分组</th>
            <th className="min-w-[170px]">代理 IP</th>
            <th className="w-20">内核</th>
            <th className="min-w-[110px]">备注</th>
            {sortHeader('createdTime', '创建时间', 'w-28')}
            {sortHeader('lastOpenTime', '最近打开', 'w-28')}
            <th className="w-40">操作</th>
          </tr>
        </thead>
        <tbody>
          {list.length === 0 ? (
            <TableEmpty
              colSpan={10}
              loading={props.loading}
              icon={Monitor}
              title={props.filtered ? '没有符合条件的窗口' : '还没有浏览器窗口'}
              description={props.filtered ? '换个关键词或筛选条件试试。' : '每个窗口都有独立的指纹、Cookie 和代理。'}
              action={
                !props.filtered && (
                  <button onClick={props.onCreate} className="btn btn-ghost">
                    <Plus className="w-4 h-4" />
                    <span>创建窗口</span>
                  </button>
                )
              }
            />
          ) : (
            list.map((item) => {
              const selected = selectedIds.includes(item.id);
              const openMsg = openingMessages[item.id];
              const fp = item.browserFingerPrint;
              return (
                <tr key={item.id} className={selected ? 'is-selected' : undefined}>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={`选择窗口 ${item.name}`}
                      checked={selected}
                      onChange={() => props.onToggleOne(item.id)}
                    />
                  </td>
                  <td className="tnum text-ink-60">{item.seq}</td>
                  <td>
                    <div className="flex items-center gap-2">
                      <button
                        onClick={() => props.onToggleFavorite(item)}
                        title={item.isFavorite ? '取消常用' : '设为常用'}
                        aria-label={item.isFavorite ? '取消常用' : '设为常用'}
                        className={`shrink-0 ${item.isFavorite ? 'text-warning-dark' : 'text-chip hover:text-warning-dark'}`}
                      >
                        <Star className={`w-4 h-4 ${item.isFavorite ? 'fill-warning-dark' : ''}`} />
                      </button>
                      <span className="font-semibold text-ink truncate max-w-[180px]" title={item.name}>
                        {item.name}
                      </span>
                      {item.status === 1 && (
                        <span className="tag tag-success">
                          <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />
                          运行中
                        </span>
                      )}
                      {item.isShared && <span className="tag">分享</span>}
                      {item.faSecretKey && (
                        <button
                          onClick={() => props.onCopyTotp(item)}
                          title="复制当前 2FA 验证码"
                          className="px-1.5 py-0.5 rounded-xs bg-primary-soft text-primary text-micro font-semibold hover:bg-primary hover:text-white"
                        >
                          2FA
                        </button>
                      )}
                    </div>
                    {item.ownerName && props.showOwner && (
                      <div className="text-fine text-ink-60 mt-0.5 pl-6">归属：{item.ownerName}</div>
                    )}
                    {openMsg && item.status === 2 && (
                      <div className="text-fine text-primary truncate max-w-[220px] mt-0.5 pl-6">{openMsg}</div>
                    )}
                  </td>
                  <td>
                    <span className="block max-w-[110px] truncate text-ink-80" title={item.groupName}>
                      {item.groupName || '-'}
                    </span>
                  </td>
                  <td>
                    <ProxyCell item={item} />
                  </td>
                  <td>
                    <span
                      className="inline-flex items-center gap-1.5 text-ink-80 tnum"
                      title={`${fp.osName} · ${fp.brand} ${fp.coreVersion} · Seed ${fp.seed}`}
                    >
                      <OsIcon osName={fp.osName} />
                      {fp.coreVersion}
                    </span>
                  </td>
                  <td>
                    <span className="block max-w-[140px] truncate text-ink-60" title={item.remark}>
                      {item.remark || '-'}
                    </span>
                  </td>
                  <td className="text-ink-60 text-fine tnum">{shortTime(item.createdTime)}</td>
                  <td className="text-ink-60 text-fine tnum">{shortTime(item.lastOpenTime)}</td>
                  <td>
                    <div className="flex items-center gap-1">
                      {item.status === 1 ? (
                        <>
                          <button
                            onClick={() => props.onClose(item)}
                            className="inline-flex items-center justify-center h-7 px-3 rounded-full bg-danger-soft text-danger text-fine font-semibold hover:bg-danger hover:text-white whitespace-nowrap"
                          >
                            关闭
                          </button>
                          <button
                            onClick={() => props.onBringToFront(item)}
                            title="把这个窗口放到最前面"
                            aria-label="把这个窗口放到最前面"
                            className="btn-icon"
                          >
                            <ExternalLink className="w-4 h-4" />
                          </button>
                        </>
                      ) : item.status === 2 ? (
                        <button
                          onClick={() => props.onStopOpening(item)}
                          title="点击停止启动"
                          className="inline-flex items-center justify-center gap-1 h-7 px-3 rounded-full bg-warning-soft text-warning text-fine font-semibold hover:opacity-85 whitespace-nowrap"
                        >
                          <Loader2 className="w-3 h-3 animate-spin" />
                          启动中
                        </button>
                      ) : (
                        <button
                          onClick={() => props.onOpen(item)}
                          className="inline-flex items-center justify-center h-7 px-3 rounded-full bg-primary-soft text-primary text-fine font-semibold hover:bg-primary hover:text-white whitespace-nowrap"
                        >
                          打开
                        </button>
                      )}
                      <Menu
                        title={`窗口「${item.name}」的更多操作`}
                        className="btn-icon"
                        width={144}
                        items={props.rowMenu(item)}
                      >
                        <MoreHorizontal className="w-4 h-4" />
                      </Menu>
                    </div>
                  </td>
                </tr>
              );
            })
          )}
        </tbody>
      </table>
    </div>
  );
};
