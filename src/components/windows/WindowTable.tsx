import React, { useRef, useState } from 'react';
import {
  Apple,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ChevronDown,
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
import type { BrowserProfile, Group } from '../../types';

export type SortColumn = 'seq' | 'createdTime' | 'lastOpenTime';

interface WindowTableProps {
  list: BrowserProfile[];
  groups: Group[];
  loading: boolean;
  filtered: boolean;
  showOwner: boolean;
  canCreate?: boolean;
  canCreateGroup?: boolean;
  canEdit?: (item: BrowserProfile) => boolean;
  selectedIds: string[];
  sortBy: SortColumn;
  sortDir: 'asc' | 'desc';
  openingMessages: Record<string, string>;
  nativeProgress?: ReadonlyMap<string, string>;
  onSort: (col: SortColumn) => void;
  onToggleAll: () => void;
  onToggleOne: (id: string) => void;
  onCreate: () => void;
  onEdit: (item: BrowserProfile) => void;
  onChangeGroup: (item: BrowserProfile, groupId: string) => Promise<void>;
  onQuickCreateGroup: (item: BrowserProfile, groupName: string) => Promise<void>;
  onUpdateRemark: (item: BrowserProfile, remark: string) => Promise<void>;
  onOpen: (item: BrowserProfile) => void;
  onClose: (item: BrowserProfile) => void;
  onStopOpening: (item: BrowserProfile) => void;
  onBringToFront: (item: BrowserProfile) => void;
  onToggleFavorite: (item: BrowserProfile) => void;
  onCopyTotp?: (item: BrowserProfile) => void;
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
          <span className="text-micro text-ink-60 truncate min-w-0 flex-1" title={location}>
            {location}
          </span>
        )}
      </div>
    </div>
  );
};

export const WindowTable: React.FC<WindowTableProps> = (props) => {
  const { list, groups, selectedIds, sortBy, sortDir, openingMessages } = props;
  const allChecked = list.length > 0 && list.every((x) => selectedIds.includes(x.id));
  const [editingGroupRowId, setEditingGroupRowId] = useState<string | null>(null);
  const [creatingGroupRowId, setCreatingGroupRowId] = useState<string | null>(null);
  const [newGroupName, setNewGroupName] = useState('');
  const [savingGroupRowId, setSavingGroupRowId] = useState<string | null>(null);
  const [editingRemarkRowId, setEditingRemarkRowId] = useState<string | null>(null);
  const [remarkDraft, setRemarkDraft] = useState('');
  const [savingRemarkRowId, setSavingRemarkRowId] = useState<string | null>(null);
  const remarkHandledRef = useRef(false);

  const commitInlineGroup = async (item: BrowserProfile, val: string) => {
    if (val === '__new__') {
      setEditingGroupRowId(null);
      setCreatingGroupRowId(item.id);
      setNewGroupName('');
      return;
    }
    setEditingGroupRowId(null);
    if ((item.groupId || '') === val) return;
    setSavingGroupRowId(item.id);
    try {
      await props.onChangeGroup(item, val);
    } finally {
      setSavingGroupRowId(null);
    }
  };

  const commitNewGroup = async (item: BrowserProfile) => {
    const trimmed = newGroupName.trim();
    setCreatingGroupRowId(null);
    setNewGroupName('');
    if (!trimmed) return;
    setSavingGroupRowId(item.id);
    try {
      await props.onQuickCreateGroup(item, trimmed);
    } finally {
      setSavingGroupRowId(null);
    }
  };

  const commitInlineRemark = async (item: BrowserProfile) => {
    if (remarkHandledRef.current) return;
    remarkHandledRef.current = true;
    const trimmed = remarkDraft.trim();
    setEditingRemarkRowId(null);
    if ((item.remark || '').trim() === trimmed) return;
    setSavingRemarkRowId(item.id);
    try {
      await props.onUpdateRemark(item, trimmed);
    } finally {
      setSavingRemarkRowId(null);
    }
  };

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
      <table className="data-table has-actions table-fixed min-w-[1120px]">
        <thead>
          <tr>
            <th className="w-11 !py-3">
              <input type="checkbox" aria-label="全选本页" checked={allChecked} onChange={props.onToggleAll} />
            </th>
            {sortHeader('seq', '序号', 'w-12 !py-3')}
            <th className="w-24 !py-3">分组</th>
            <th className="w-[190px] !py-3">名称</th>
            <th className="w-[140px] !py-3">备注</th>
            <th className="w-[84px] !py-3">状态</th>
            <th className="w-14 text-center !py-3">2FA</th>
            <th className="w-[164px] !py-3">代理信息</th>
            {sortHeader('createdTime', '创建时间', 'w-24 !py-3')}
            <th className="w-12 text-center !py-3">常用</th>
            {sortHeader('lastOpenTime', '操作', 'w-[172px] !pl-3 !py-3')}
          </tr>
        </thead>
        <tbody>
          {list.length === 0 ? (
            <TableEmpty
              colSpan={11}
              loading={props.loading}
              icon={Monitor}
              title={props.filtered ? '没有符合条件的窗口' : '还没有浏览器窗口'}
              description={props.filtered ? '换个关键词或筛选条件试试。' : '每个窗口都有独立的指纹、Cookie 和代理。'}
              action={
                !props.filtered && props.canCreate !== false && (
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
              const editable = props.canEdit ? props.canEdit(item) : true;
              const menuItems = props.rowMenu(item);
              const hasMenuItems = menuItems.some((entry) => Boolean(entry) && entry !== 'divider');
              const openMsg = openingMessages[item.id];
              const nativeMsg = props.nativeProgress?.get(item.id);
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
                    {!editable ? (
                      <span
                        title={item.groupName || '默认分组'}
                        className={`inline-block max-w-full truncate text-caption ${
                          item.groupName ? 'text-ink-80' : 'text-ink-48'
                        }`}
                      >
                        {item.groupName || '默认分组'}
                      </span>
                    ) : creatingGroupRowId === item.id ? (
                      <input
                        autoFocus
                        value={newGroupName}
                        onChange={(e) => setNewGroupName(e.target.value)}
                        onBlur={() => commitNewGroup(item)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            commitNewGroup(item);
                          } else if (e.key === 'Escape') {
                            setCreatingGroupRowId(null);
                            setNewGroupName('');
                          }
                        }}
                        placeholder="新分组名，回车确认"
                        className="field !h-7 !px-2 !text-fine w-full"
                      />
                    ) : editingGroupRowId === item.id ? (
                      <select
                        autoFocus
                        value={item.groupId || ''}
                        onChange={(e) => commitInlineGroup(item, e.target.value)}
                        onBlur={() => setEditingGroupRowId(null)}
                        onKeyDown={(e) => {
                          if (e.key === 'Escape') setEditingGroupRowId(null);
                        }}
                        aria-label={`修改窗口 ${item.name} 的分组`}
                        className="field !h-7 !px-1.5 !text-fine w-full"
                      >
                        <option value="">默认分组</option>
                        {groups.map((g) => (
                          <option key={g.id} value={g.id}>
                            {g.groupName}
                          </option>
                        ))}
                        {props.canCreateGroup !== false && <option value="__new__">+ 新建分组...</option>}
                      </select>
                    ) : (
                      <button
                        type="button"
                        disabled={savingGroupRowId === item.id}
                        onClick={() => setEditingGroupRowId(item.id)}
                        title={`点击直接修改分组（当前：${item.groupName || '默认分组'}）`}
                        className={`group/grp inline-flex items-center gap-1 max-w-full px-1.5 py-0.5 -ml-1.5 rounded-xs hover:bg-black/[0.05] transition-colors text-caption ${
                          item.groupName ? 'text-ink-80' : 'text-ink-48'
                        }`}
                      >
                        <span className="truncate">{item.groupName || '默认分组'}</span>
                        {savingGroupRowId === item.id ? (
                          <Loader2 className="w-3 h-3 animate-spin shrink-0 text-primary" />
                        ) : (
                          <ChevronDown className="w-3 h-3 shrink-0 opacity-0 group-hover/grp:opacity-60 group-hover:opacity-45 transition-opacity" />
                        )}
                      </button>
                    )}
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
                      {editable && (
                        <button
                          type="button"
                          onClick={() => props.onEdit(item)}
                          title="编辑窗口"
                          aria-label={`编辑窗口 ${item.name}`}
                          className="opacity-0 group-hover:opacity-100 focus:opacity-100 p-1 rounded-xs text-ink-48 hover:text-primary hover:bg-primary-soft transition-opacity shrink-0"
                        >
                          <Pencil className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    {!editable ? (
                      <span
                        title={item.remark || undefined}
                        className={`inline-block max-w-full truncate text-fine ${
                          item.remark ? 'text-ink-80' : 'text-ink-48'
                        }`}
                      >
                        {item.remark || '—'}
                      </span>
                    ) : editingRemarkRowId === item.id ? (
                      <input
                        autoFocus
                        value={remarkDraft}
                        onChange={(e) => setRemarkDraft(e.target.value)}
                        onBlur={() => commitInlineRemark(item)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            commitInlineRemark(item);
                          } else if (e.key === 'Escape') {
                            remarkHandledRef.current = true;
                            setEditingRemarkRowId(null);
                            setRemarkDraft('');
                          }
                        }}
                        placeholder="输入备注，回车保存"
                        className="field !h-7 !px-2 !text-fine w-full"
                      />
                    ) : (
                      <button
                        type="button"
                        disabled={savingRemarkRowId === item.id}
                        onClick={() => {
                          remarkHandledRef.current = false;
                          setEditingRemarkRowId(item.id);
                          setRemarkDraft(item.remark || '');
                        }}
                        title={item.remark ? `${item.remark}\n点击直接修改备注` : '点击添加备注'}
                        className={`group/rmk inline-flex items-center gap-1 max-w-full px-1.5 py-0.5 -ml-1.5 rounded-xs hover:bg-black/[0.05] transition-colors text-fine text-left ${
                          item.remark ? 'text-ink-80' : 'text-ink-48'
                        }`}
                      >
                        <span className="truncate">{item.remark || '—'}</span>
                        {savingRemarkRowId === item.id ? (
                          <Loader2 className="w-3 h-3 animate-spin shrink-0 text-primary" />
                        ) : (
                          <Pencil className="w-3 h-3 shrink-0 opacity-0 group-hover/rmk:opacity-60 group-hover:opacity-45 transition-opacity" />
                        )}
                      </button>
                    )}
                  </td>

                  <td className="!py-3.5 overflow-hidden">
                    {item.status === 1 ? (
                      <span className="tag tag-success">
                        <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />
                        运行中
                      </span>
                    ) : item.status === 2 ? (
                      <span className="tag tag-warning max-w-full" title={nativeMsg || openMsg || '正在启动'}>
                        <Loader2 className="w-3 h-3 animate-spin" />
                        <span className="truncate">{nativeMsg || '启动中'}</span>
                      </span>
                    ) : (
                      <span className="text-fine text-ink-48">未启动</span>
                    )}
                  </td>

                  <td className="!py-3.5 text-center overflow-hidden">
                    {item.faSecretKey && props.onCopyTotp ? (
                      <button
                        type="button"
                        onClick={() => props.onCopyTotp?.(item)}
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

                  <td className="!py-3 !pl-3">
                    <div className="flex flex-col items-start">
                      <div className="flex items-center gap-1.5 w-full">
                        {item.status === 1 ? (
                          <button
                            onClick={() => props.onClose(item)}
                            className="inline-flex items-center justify-center gap-1.5 w-[76px] h-7 rounded-full bg-danger-soft text-danger text-fine font-semibold hover:bg-danger hover:text-white whitespace-nowrap shrink-0 transition-colors"
                          >
                            <Square className="w-2.5 h-2.5 fill-current" />
                            <span>关闭</span>
                          </button>
                        ) : item.status === 2 ? (
                          <button
                            onClick={() => props.onStopOpening(item)}
                            title="点击停止启动"
                            className="inline-flex items-center justify-center gap-1.5 w-[76px] h-7 rounded-full bg-warning-soft text-warning text-fine font-semibold hover:opacity-85 whitespace-nowrap shrink-0 transition-opacity"
                          >
                            <Loader2 className="w-3 h-3 animate-spin" />
                            <span>启动中</span>
                          </button>
                        ) : (
                          <button
                            onClick={() => props.onOpen(item)}
                            className="inline-flex items-center justify-center gap-1.5 w-[76px] h-7 rounded-full bg-primary text-white text-fine font-semibold hover:bg-primary-focus whitespace-nowrap shrink-0 transition-colors"
                          >
                            <Play className="w-2.5 h-2.5 fill-current" />
                            <span>启动</span>
                          </button>
                        )}

                        {item.status === 1 ? (
                          <button
                            onClick={() => props.onBringToFront(item)}
                            title="把窗口放到最前面"
                            aria-label="把窗口放到最前面"
                            className="w-7 h-7 inline-flex items-center justify-center rounded-full text-ink-60 hover:bg-black/[0.06] hover:text-ink shrink-0 transition-colors"
                          >
                            <ExternalLink className="w-3.5 h-3.5" />
                          </button>
                        ) : (
                          <span className="w-7 h-7 shrink-0" aria-hidden="true" />
                        )}

                        {hasMenuItems ? (
                          <Menu
                            title={`窗口「${item.name}」的更多操作`}
                            className="w-7 h-7 inline-flex items-center justify-center rounded-full text-ink-60 hover:bg-black/[0.06] hover:text-ink shrink-0 transition-colors"
                            width={168}
                            items={menuItems}
                          >
                            <MoreVertical className="w-4 h-4" />
                          </Menu>
                        ) : (
                          <span className="w-7 h-7 shrink-0" aria-hidden="true" />
                        )}
                      </div>
                      {lastOpen && (
                        <span className="mt-1 text-micro text-ink-48 tnum leading-tight whitespace-nowrap" title={`最近打开：${item.lastOpenTime}`}>
                          {lastOpen}
                        </span>
                      )}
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
