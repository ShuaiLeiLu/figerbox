import React, { useCallback, useEffect, useState } from 'react';
import {
  Play,
  Square,
  Pause,
  RefreshCw,
  Crown,
  LayoutGrid,
  Type,
  Globe,
  Settings,
  Layers,
} from 'lucide-react';
import { api } from '../api';

interface OpenedWin {
  id: string;
  seq: number;
  pid: number;
  name?: string;
}

interface SynchronizerPageProps {
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const SynchronizerPage: React.FC<SynchronizerPageProps> = ({ onNotify }) => {
  const [subTab, setSubTab] = useState<'windows' | 'actions' | 'settings'>('windows');
  const [opened, setOpened] = useState<OpenedWin[]>([]);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [masterId, setMasterId] = useState('');
  const [syncActive, setSyncActive] = useState(false);
  const [syncPaused, setSyncPaused] = useState(false);

  // Sync settings (1:1 BitBrowser)
  const [clickDelayMin, setClickDelayMin] = useState(0);
  const [clickDelayMax, setClickDelayMax] = useState(120);
  const [typingDelayMs, setTypingDelayMs] = useState(60);
  const [autoArrange, setAutoArrange] = useState(true);

  // Text operations
  const [textMode, setTextMode] = useState<'unified' | 'diff'>('unified');
  const [clearBefore, setClearBefore] = useState(false);
  const [unifiedText, setUnifiedText] = useState('');
  const [diffText, setDiffText] = useState('');

  // Tab operations
  const [urlsText, setUrlsText] = useState('');
  const [openFirstCurrent, setOpenFirstCurrent] = useState(false);

  const loadOpened = useCallback(async () => {
    try {
      const wins = window.bitElectron?.syncOpenedWindows
        ? await window.bitElectron.syncOpenedWindows()
        : [];
      const bList = await api.listBrowsers({ page: 0, pageSize: 500, opened: true }).catch(() => ({ list: [] }));
      const nameMap = new Map((bList.list || []).map((b) => [b.id, b.name]));
      const merged: OpenedWin[] = (wins || []).map((w) => ({
        ...w,
        name: nameMap.get(w.id) || `窗口 #${w.seq}`,
      }));
      setOpened(merged);

      if (window.bitElectron?.syncStatus) {
        const st = await window.bitElectron.syncStatus();
        setSyncActive(Boolean(st.active));
        setSyncPaused(Boolean(st.paused));
        if (st.masterId) setMasterId(st.masterId);
        if (st.active) {
          setSelectedIds([st.masterId, ...(st.followerIds || [])].filter(Boolean));
        }
      }
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    loadOpened();
  }, [loadOpened]);

  const handleStartSync = async () => {
    if (!window.bitElectron?.syncStart) return onNotify('请在客户端中使用同步器', 'error');
    if (selectedIds.length < 2) return onNotify('请至少选择 2 个已打开窗口进行同步', 'error');
    const chosenMaster = masterId && selectedIds.includes(masterId) ? masterId : selectedIds[0];
    setMasterId(chosenMaster);
    try {
      await window.bitElectron.syncStart({
        masterId: chosenMaster,
        followerIds: selectedIds.filter((x) => x !== chosenMaster),
        clickDelayMin,
        clickDelayMax,
        typingDelayMs,
        autoArrange,
      });
      setSyncActive(true);
      setSyncPaused(false);
      onNotify('同步已开始', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleStopSync = async () => {
    if (!window.bitElectron?.syncStop) return;
    await window.bitElectron.syncStop();
    setSyncActive(false);
    setSyncPaused(false);
    onNotify('同步已停止', 'info');
  };

  const handleTogglePause = async () => {
    if (!window.bitElectron?.syncPause) return;
    const next = !syncPaused;
    await window.bitElectron.syncPause(next);
    setSyncPaused(next);
    onNotify(next ? '已暂停同步' : '已继续同步', 'info');
  };

  const handleSendText = async () => {
    if (!window.bitElectron?.syncInputText) return onNotify('请在客户端中使用同步器', 'error');
    try {
      const lines = diffText
        .split('\n')
        .map((l) => l.trim())
        .filter(Boolean);
      const res = await window.bitElectron.syncInputText({
        mode: textMode,
        text: unifiedText,
        lines,
        clearBefore,
      });
      onNotify(`已向 ${res.count} 个窗口同步输入文本`, 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleTabsAction = async (
    action: 'sync_from_master' | 'open_urls' | 'close_others' | 'close_blank' | 'activate_all'
  ) => {
    if (!window.bitElectron?.syncTabsAction) return onNotify('请在客户端中使用同步器', 'error');
    try {
      const urls = urlsText
        .split('\n')
        .map((u) => u.trim())
        .filter(Boolean);
      await window.bitElectron.syncTabsAction({
        action,
        urls,
        openFirstInCurrent: openFirstCurrent,
      });
      onNotify('操作成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-4">
          <div className="flex items-center gap-2">
            <Layers className="w-4 h-4 text-[#2563eb]" />
            <h2 className="text-[15px] font-semibold text-[#1e293b]">窗口同步器（1 控多群控）</h2>
          </div>
          <div className="inline-flex rounded-[9px] bg-[#f1f5fb] p-1 text-[12.5px]">
            {[
              { id: 'windows', label: '选择同步窗口' },
              { id: 'actions', label: '同步操作' },
              { id: 'settings', label: '同步设置' },
            ].map((t) => (
              <button
                key={t.id}
                onClick={() => setSubTab(t.id as 'windows' | 'actions' | 'settings')}
                className={`px-3 py-1 rounded-[7px] transition ${
                  subTab === t.id
                    ? 'bg-white text-[#2563eb] font-semibold shadow-xs'
                    : 'text-[#64748b] hover:text-[#334155]'
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          {!syncActive ? (
            <button
              onClick={handleStartSync}
              className="inline-flex items-center gap-1.5 h-[34px] px-4 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[13px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_2px_8px_rgba(37,99,235,0.22)] transition"
            >
              <Play className="w-3.5 h-3.5" />
              <span>开始同步</span>
            </button>
          ) : (
            <>
              <span className="px-2.5 py-1 rounded-full bg-emerald-50 text-emerald-700 border border-emerald-200 text-[12px] font-medium">
                {syncPaused ? '已暂停' : `${selectedIds.length} 个窗口同步中...`}
              </span>
              <button
                onClick={handleTogglePause}
                className="inline-flex items-center gap-1 h-[32px] px-3 rounded-[8px] border border-[#dce4f2] text-[#334155] text-[12.5px] hover:border-[#2563eb]"
              >
                <Pause className="w-3.5 h-3.5" />
                <span>{syncPaused ? '继续' : '暂停'}</span>
              </button>
              <button
                onClick={handleStopSync}
                className="inline-flex items-center gap-1 h-[32px] px-3 rounded-[8px] bg-red-600 text-white text-[12.5px] hover:bg-red-700"
              >
                <Square className="w-3.5 h-3.5" />
                <span>停止同步</span>
              </button>
            </>
          )}
          <button
            onClick={loadOpened}
            title="刷新已打开窗口"
            className="w-8 h-8 flex items-center justify-center rounded-[8px] border border-[#dce4f2] text-[#64748b] hover:text-[#2563eb]"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Tab 1: Select Sync Windows */}
      {subTab === 'windows' && (
        <div className="flex-1 overflow-auto p-5 space-y-3">
          <div className="rounded-lg bg-[#f8faff] border border-[#dce7fb] px-4 py-2.5 text-[12px] text-[#475569]">
            在下方已打开窗口列表中勾选 ≥ 2 个窗口并指定一个「主控」窗口，点击右上角「开始同步」即可将主控窗口的点击、滚轮与输入实时同步到所有被控窗口。
          </div>

          <div className="rounded-[10px] border border-[#e6edf8] overflow-hidden">
            <table className="w-full text-left border-collapse text-[12.5px]">
              <thead className="bg-[#f7f9fc] text-[#64748b] text-[12px] border-b border-[#eff3f9]">
                <tr>
                  <th className="w-10 py-2.5 pl-4">
                    <input
                      type="checkbox"
                      disabled={syncActive}
                      checked={opened.length > 0 && selectedIds.length === opened.length}
                      onChange={() =>
                        setSelectedIds(selectedIds.length === opened.length ? [] : opened.map((x) => x.id))
                      }
                      className="accent-[#2563eb]"
                    />
                  </th>
                  <th className="w-20 py-2.5 px-2 font-medium">序号</th>
                  <th className="py-2.5 px-2 font-medium">窗口名称</th>
                  <th className="w-28 py-2.5 px-2 font-medium">角色</th>
                  <th className="w-32 py-2.5 pr-4 text-right font-medium">操作</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#f1f5f9]">
                {opened.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="py-16 text-center text-[#94a3b8]">
                      当前没有已打开的浏览器窗口，请先在「浏览器窗口」页面打开至少 2 个窗口
                    </td>
                  </tr>
                ) : (
                  opened.map((w) => {
                    const checked = selectedIds.includes(w.id);
                    const isMaster = masterId === w.id;
                    return (
                      <tr key={w.id} className="hover:bg-[#f8fbff]">
                        <td className="py-2.5 pl-4">
                          <input
                            type="checkbox"
                            disabled={syncActive}
                            checked={checked}
                            onChange={() =>
                              setSelectedIds((prev) =>
                                checked ? prev.filter((x) => x !== w.id) : [...prev, w.id]
                              )
                            }
                            className="accent-[#2563eb]"
                          />
                        </td>
                        <td className="py-2.5 px-2 font-mono text-[#475569]">#{w.seq}</td>
                        <td className="py-2.5 px-2 font-medium text-[#1e293b]">{w.name}</td>
                        <td className="py-2.5 px-2">
                          {isMaster ? (
                            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-amber-50 text-amber-700 border border-amber-200 text-[11px] font-medium">
                              <Crown className="w-3 h-3" /> 主控
                            </span>
                          ) : checked ? (
                            <span className="px-2 py-0.5 rounded-full bg-[#eff5ff] text-[#2563eb] text-[11px]">
                              被控
                            </span>
                          ) : (
                            <span className="text-[#94a3b8] text-[11.5px]">未勾选</span>
                          )}
                        </td>
                        <td className="py-2.5 pr-4 text-right">
                          {!isMaster && (
                            <button
                              disabled={syncActive}
                              onClick={() => {
                                setMasterId(w.id);
                                if (!checked) setSelectedIds((prev) => [...prev, w.id]);
                              }}
                              className="text-[#2563eb] hover:underline disabled:opacity-40"
                            >
                              设为主控
                            </button>
                          )}
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* Tab 2: Sync Operations (Window Arrange + Text Management + Tab Sync) */}
      {subTab === 'actions' && (
        <div className="flex-1 overflow-auto p-5 grid grid-cols-1 lg:grid-cols-2 gap-4 text-[13px]">
          {/* Window Layout */}
          <section className="rounded-[12px] border border-[#e6edf8] p-4 space-y-3">
            <h3 className="font-semibold text-[#1e293b] flex items-center gap-1.5">
              <LayoutGrid className="w-4 h-4 text-[#2563eb]" /> 窗口排列与控制
            </h3>
            <div className="flex flex-wrap gap-2">
              <button
                onClick={async () => {
                  const res = await api.arrangeFlexable([], 'asc');
                  onNotify(`已自适应排列 ${res.arranged} 个窗口`, 'success');
                }}
                className="h-[32px] px-3 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12px] font-medium hover:bg-[#e0ecff]"
              >
                一键自适应排列
              </button>
              <button
                onClick={() => handleTabsAction('activate_all')}
                className="h-[32px] px-3 rounded-[8px] border border-[#dce4f2] text-[#334155] text-[12px] hover:border-[#2563eb]"
              >
                全部激活置顶
              </button>
            </div>
          </section>

          {/* Tab Sync & Bulk Open URLs */}
          <section className="rounded-[12px] border border-[#e6edf8] p-4 space-y-3">
            <h3 className="font-semibold text-[#1e293b] flex items-center gap-1.5">
              <Globe className="w-4 h-4 text-[#2563eb]" /> 标签页同步管理
            </h3>
            <div className="flex flex-wrap gap-2">
              <button
                onClick={() => handleTabsAction('sync_from_master')}
                className="h-[30px] px-3 rounded-[7px] bg-[#eff5ff] text-[#2563eb] text-[12px] font-medium hover:bg-[#e0ecff]"
              >
                同步主控标签页
              </button>
              <button
                onClick={() => handleTabsAction('close_others')}
                className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] text-[#475569] text-[12px] hover:border-[#2563eb]"
              >
                关闭其他标签页
              </button>
              <button
                onClick={() => handleTabsAction('close_blank')}
                className="h-[30px] px-2.5 rounded-[7px] border border-[#dce4f2] text-[#475569] text-[12px] hover:border-[#2563eb]"
              >
                关闭空白标签页
              </button>
            </div>
            <textarea
              rows={3}
              value={urlsText}
              onChange={(e) => setUrlsText(e.target.value)}
              placeholder={'批量打开链接（每行一个网址），示例：\nhttps://google.com\nhttps://github.com'}
              className="w-full p-2.5 rounded-[8px] border border-[#dce4f2] text-[12px] font-mono outline-none focus:border-[#2563eb]"
            />
            <div className="flex items-center justify-between">
              <label className="inline-flex items-center gap-1.5 text-[12px] text-[#475569] cursor-pointer">
                <input
                  type="checkbox"
                  checked={openFirstCurrent}
                  onChange={(e) => setOpenFirstCurrent(e.target.checked)}
                  className="accent-[#2563eb]"
                />
                <span>当前标签页打开首行</span>
              </label>
              <button
                onClick={() => handleTabsAction('open_urls')}
                className="h-[32px] px-3.5 rounded-[8px] bg-[#2563eb] text-white text-[12px] font-medium hover:bg-[#1d4ed8]"
              >
                批量打开链接
              </button>
            </div>
          </section>

          {/* Text Management (Unified / Diff) */}
          <section className="lg:col-span-2 rounded-[12px] border border-[#e6edf8] p-4 space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="font-semibold text-[#1e293b] flex items-center gap-1.5">
                <Type className="w-4 h-4 text-[#2563eb]" /> 文本管理（同步输入）
              </h3>
              <div className="flex items-center gap-3 text-[12px]">
                <label className="inline-flex items-center gap-1.5 cursor-pointer text-[#475569]">
                  <input
                    type="checkbox"
                    checked={clearBefore}
                    onChange={(e) => setClearBefore(e.target.checked)}
                    className="accent-[#2563eb]"
                  />
                  <span>输入前清空原内容</span>
                </label>
                <div className="inline-flex rounded-[7px] bg-[#f1f5fb] p-0.5">
                  <button
                    onClick={() => setTextMode('unified')}
                    className={`px-2.5 py-1 rounded-[5px] ${textMode === 'unified' ? 'bg-white text-[#2563eb] font-medium' : 'text-[#64748b]'}`}
                  >
                    相同文本
                  </button>
                  <button
                    onClick={() => setTextMode('diff')}
                    className={`px-2.5 py-1 rounded-[5px] ${textMode === 'diff' ? 'bg-white text-[#2563eb] font-medium' : 'text-[#64748b]'}`}
                  >
                    差异文本（逐行分发）
                  </button>
                </div>
              </div>
            </div>
            {textMode === 'unified' ? (
              <textarea
                rows={3}
                value={unifiedText}
                onChange={(e) => setUnifiedText(e.target.value)}
                placeholder="输入要同步发送到所有窗口焦点输入框的相同文本..."
                className="w-full p-2.5 rounded-[8px] border border-[#dce4f2] text-[12.5px] outline-none focus:border-[#2563eb]"
              />
            ) : (
              <textarea
                rows={4}
                value={diffText}
                onChange={(e) => setDiffText(e.target.value)}
                placeholder="每行一条差异文本，将按窗口顺序依次分发输入到每个窗口..."
                className="w-full p-2.5 rounded-[8px] border border-[#dce4f2] text-[12.5px] outline-none focus:border-[#2563eb]"
              />
            )}
            <div className="flex justify-end">
              <button
                onClick={handleSendText}
                className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[12.5px] font-medium hover:bg-[#1d4ed8]"
              >
                同步输入到窗口
              </button>
            </div>
          </section>
        </div>
      )}

      {/* Tab 3: Sync Settings */}
      {subTab === 'settings' && (
        <div className="flex-1 overflow-auto p-5 max-w-[600px] space-y-4 text-[13px]">
          <div className="rounded-[12px] border border-[#e6edf8] p-4 space-y-4">
            <h3 className="font-semibold text-[#1e293b] flex items-center gap-1.5">
              <Settings className="w-4 h-4 text-[#2563eb]" /> 同步器防风控参数设置
            </h3>
            <div className="flex items-center justify-between">
              <div>
                <div className="font-medium text-[#334155]">鼠标事件随机延迟区间 (ms)</div>
                <div className="text-[11.5px] text-[#94a3b8]">被控窗口将在该区间内随机延迟执行点击，避免同步特征</div>
              </div>
              <div className="flex items-center gap-2">
                <input
                  type="number"
                  min={0}
                  value={clickDelayMin}
                  onChange={(e) => setClickDelayMin(Math.max(0, Number(e.target.value) || 0))}
                  className="w-20 h-[32px] px-2 rounded border border-[#dce4f2] text-right"
                />
                <span>~</span>
                <input
                  type="number"
                  min={0}
                  value={clickDelayMax}
                  onChange={(e) => setClickDelayMax(Math.max(0, Number(e.target.value) || 0))}
                  className="w-20 h-[32px] px-2 rounded border border-[#dce4f2] text-right"
                />
                <span className="text-[#64748b] text-[12px]">ms</span>
              </div>
            </div>
            <div className="flex items-center justify-between">
              <div className="font-medium text-[#334155]">仿真输入速度 (ms/字)</div>
              <input
                type="number"
                min={10}
                value={typingDelayMs}
                onChange={(e) => setTypingDelayMs(Math.max(10, Number(e.target.value) || 60))}
                className="w-24 h-[32px] px-2 rounded border border-[#dce4f2] text-right"
              />
            </div>
            <div className="flex items-center justify-between">
              <div className="font-medium text-[#334155]">开始同步后自动自适应排列窗口</div>
              <input
                type="checkbox"
                checked={autoArrange}
                onChange={(e) => setAutoArrange(e.target.checked)}
                className="w-4 h-4 accent-[#2563eb]"
              />
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
