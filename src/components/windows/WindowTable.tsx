import React from 'react';
import {
  Apple,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ExternalLink,
  Loader2,
  Monitor,
  MoreVertical,
  Pencil,
  Play,
  Plus,
  Square,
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
  onEdit: (item: BrowserProfile) => void;
  onOpen: (item: BrowserProfile) => void;
  onClose: (item: BrowserProfile) => void;
  onStopOpening: (item: BrowserProfile) => void;
  onBringToFront: (item: BrowserProfile) => void;
  onToggleFavorite: (item: BrowserProfile) => void;
  onCopyTotp: (item: BrowserProfile) => void;
  rowMenu: (item: BrowserProfile) => MenuEntry[];
}

function splitDateTime(raw?: string): { date: string; time: string } {
  if (!raw) return { date: '—', time: '' };
  const parts = raw.trim().split(/\s+/);
  if (parts.length >= 2) {
    return { date: parts[0], time: parts[1].slice(0, 8) };
  }
  return { date: raw, time: '' };
}

function formatLastOpen(raw?: string): string {
  if (!raw) return '';
  return raw.length >= 16 ? raw.slice(0, 16) : raw;
}

const OsIcon: React.FC<{ osName?: string; title?: string }> = ({ osName, title }) => {
  const s = (osName || '').toLowerCase();
  const Icon = s.includes('mac') ? Apple : s.includes('linux') ? Terminal : Monitor;
  return (
    <span
      title={title}
      className="w-6 h-6 rounded-xs bg-parchment text-ink-60 inline-flex items-center justify-center shrink-0"
    >
      <Icon className="w-3.5 h-3.5" />
    </span>
  );
};

const ProxyCell: React.FC<{ item: BrowserProfile }> = ({ item }) => {
  const direct = item.proxyType === 'noproxy' || (!item.host && !item.lastIp);
  const location = item.lastCountry
    ? `${item.lastCountry}${item.lastCountryCode ? ` · ${item.lastCountryCode}` : ''}`
    : '';
  const primaryText = item.lastIp || (direct ? '本机网络' : `${item.host}:${item.port}`);

  return (
    <div className="space-y-1 min-w-0">
      <div className="tnum text-caption text-ink truncate" title={primaryText}>
        {primaryText}
      </div>
      <div className="flex items-center gap-1.5 min-w-0">
        <span className="tag uppercase">{direct ? '直连' : item.proxyType}</span>
        {location && (
          <span className="text-micro text-ink-60 truncate max-w-[150px]" title={location}>
            {location}
          </span>
        )}
      </div>
    </div>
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
        <button
          type="button"
          onClick={() => props.onSort(col)}
          className="inline-flex items-center gap-1 hover:text-ink"
        >
          <span>{label}</span>
          <Icon className={`w-3 h-3 ${active ? 'text-primary' : 'opacity-45'}`} />
        </button>
      </th>
    );
  };

  return (
    <div className="flex-1 overflow-auto bg-canvas">
      <table className="data-table has-actions table-fixed min-w-[980px]">
        <thead>
          <tr>
            <th className="w-12 !py-3">
              <input type="checkbox" aria-label="全选本页" checked={allChecked} onChange={props.onToggleAll} />
            </th>
            {sortHeader('seq', '序号', 'w-16 !py-3')}
            <th className="w-28 !py-3">分组</th>
            <th className="w-[240px] !py-3">名称</th>
            <th className="w-24 !py-3">状态</th>
            <th className="w-20 text-center !py-3">2FA</th>
            <th className="w-[190px] !py-3">代理信息</th>
            {sortHeader('createdTime', '创建时间', 'w-28 !py-3')}
            <th className="w-16 text-center !py-3">常用</th>
            {sortHeader('lastOpenTime', '操作', 'w-40 !py-3')}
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
                  <button onClick={props.onCreate} className="btn btn-primary">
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
              const created = splitDateTime(item.createdTime);
              const lastOpen = formatLastOpen(item.lastOpenTime);

              return (
                <tr key={item.id} className={`group ${selected ? 'is-selected' : ''}`}>
                  <td className="!py-3.5">
                    <input
                      type="checkbox"
                      aria-label={`选择窗口 ${item.name}`}
                      checked={selected}
                      onChange={() => props.onToggleOne(item.id)}
                    />
                  </td>

                  <td className="!py-3.5 tnum text-ink-60 font-mono text-fine overflow-hidden">
                    {item.seq}
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    <span
                      className={`block truncate text-caption ${
                        item.groupName ? 'text-ink-80' : 'text-ink-48'
                      }`}
                      title={item.groupName || '默认分组'}
                    >
                      {item.groupName || '默认分组'}
                    </span>
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    <div className="flex items-center gap-2 min-w-0">
                      <OsIcon
                        osName={fp.osName}
                        title={`${fp.osName} · ${fp.brand || 'Chrome'} ${fp.coreVersion} · Seed ${fp.seed}`}
                      />
                      <span
                        className="font-semibold text-ink truncate flex-1 min-w-0"
                        title={item.remark ? `${item.name}\n备注：${item.remark}` : item.name}
                      >
                        {item.name}
                      </span>
                      <button
                        type="button"
                        onClick={() => props.onEdit(item)}
                        title="编辑窗口"
                        aria-label={`编辑窗口 ${item.name}`}
                        className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1 rounded-xs text-ink-48 hover:text-primary hover:bg-primary-soft transition-opacity shrink-0"
                      >
                        <Pencil className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    {item.status === 1 ? (
                      <span className="tag tag-success">
                        <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />
                        运行中
                      </span>
                    ) : item.status === 2 ? (
                      <span className="tag tag-warning" title={openMsg || '正在启动'}>
                        <Loader2 className="w-3 h-3 animate-spin" />
                        启动中
                      </span>
                    ) : (
                      <span className="text-fine text-ink-48">未启动</span>
                    )}
                  </td>

                  <td className="!py-3.5 text-center overflow-hidden">
                    {item.faSecretKey ? (
                      <button
                        type="button"
                        onClick={() => props.onCopyTotp(item)}
                        title="点击复制当前 2FA 验证码"
                        className="px-2 py-0.5 rounded-xs bg-primary-soft text-primary text-micro font-semibold hover:bg-primary hover:text-white transition-colors"
                      >
                        2FA
                      </button>
                    ) : (
                      <span className="text-fine text-ink-48">—</span>
                    )}
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    <ProxyCell item={item} />
                  </td>

                  <td className="!py-3.5 tnum overflow-hidden">
                    <div className="text-fine text-ink-80 truncate">{created.date}</div>
                    {created.time && <div className="text-micro text-ink-48 mt-0.5 truncate">{created.time}</div>}
                  </td>

                  <td className="!py-3.5 text-center">
                    <button
                      type="button"
                      onClick={() => props.onToggleFavorite(item)}
                      title={item.isFavorite ? '取消常用' : '设为常用'}
                      aria-label={item.isFavorite ? '取消常用' : '设为常用'}
                      className={`inline-flex items-center justify-center w-8 h-8 rounded-full hover:bg-black/[0.04] ${
                        item.isFavorite ? 'text-warning-dark' : 'text-chip hover:text-warning-dark'
                      }`}
                    >
                      <Star className={`w-4 h-4 ${item.isFavorite ? 'fill-warning-dark' : ''}`} />
                    </button>
                  </td>

                  <td className="!py-3.5">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex flex-col items-start min-w-0">
                        <div className="flex items-center gap-1">
                          {item.status === 1 ? (
                            <>
                              <button
                                onClick={() => props.onClose(item)}
                                className="inline-flex items-center justify-center gap-1.5 h-7 px-3.5 rounded-full bg-danger-soft text-danger text-fine font-semibold hover:bg-danger hover:text-white whitespace-nowrap"
                              >
                                <Square className="w-2.5 h-2.5 fill-current" />
                                <span>关闭</span>
                              </button>
                              <button
                                onClick={() => props.onBringToFront(item)}
                                title="把窗口放到最前面"
                                aria-label="把窗口放到最前面"
                                className="w-7 h-7 inline-flex items-center justify-center rounded-full text-ink-60 hover:bg-black/[0.06] hover:text-ink"
                              >
                                <ExternalLink className="w-3.5 h-3.5" />
                              </button>
                            </>
                          ) : item.status === 2 ? (
                            <button
                              onClick={() => props.onStopOpening(item)}
                              title="点击停止启动"
                              className="inline-flex items-center justify-center gap-1.5 h-7 px-3.5 rounded-full bg-warning-soft text-warning text-fine font-semibold hover:opacity-85 whitespace-nowrap"
                            >
                              <Loader2 className="w-3 h-3 animate-spin" />
                              <span>启动中</span>
                            </button>
                          ) : (
                            <button
                              onClick={() => props.onOpen(item)}
                              className="inline-flex items-center justify-center gap-1.5 h-7 px-3.5 rounded-full bg-primary text-white text-fine font-semibold hover:bg-primary-focus whitespace-nowrap"
                            >
                              <Play className="w-2.5 h-2.5 fill-current" />
                              <span>启动</span>
                            </button>
                          )}
                        </div>
                        {lastOpen && (
                          <span className="mt-1 text-micro text-ink-48 tnum whitespace-nowrap" title={`最近打开：${item.lastOpenTime}`}>
                            {lastOpen}
                          </span>
                        )}
                      </div>

                      <Menu
                        title={`窗口「${item.name}」的更多操作`}
                        className="btn-icon shrink-0"
                        width={148}
                        items={props.rowMenu(item)}
                      >
                        <MoreVertical className="w-4 h-4" />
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
