import { desktopHost } from '../desktopHost';
import React, { useCallback, useEffect, useState } from 'react';
import { Crown, Layers, Pause, Play, Square } from 'lucide-react';
import { PageHeader, RefreshButton, Segment, SettingRow, Switch, TableEmpty } from '../components/ui';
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
  const [syncBusy, setSyncBusy] = useState(false);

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
      const wins = desktopHost?.syncOpenedWindows
        ? await desktopHost.syncOpenedWindows()
        : [];
      const bList = await api.listBrowsers({ page: 0, pageSize: 500, opened: true }).catch(() => ({ list: [] }));
      const nameMap = new Map((bList.list || []).map((b) => [b.id, b.name]));
      const merged: OpenedWin[] = (wins || []).map((w) => ({
        ...w,
        name: nameMap.get(w.id) || `窗口 #${w.seq}`,
      }));
      setOpened(merged);

      const available = new Set(merged.map((w) => w.id));
      setSelectedIds((ids) => ids.filter((id) => available.has(id)));

      if (desktopHost?.syncStatus) {
        const st = await desktopHost.syncStatus();
        setSyncActive(Boolean(st.active));
        setSyncPaused(Boolean(st.paused));
        if (st.masterId) setMasterId(st.masterId);
        if (st.active) {
          setSelectedIds([st.masterId, ...(st.followerIds || [])].filter(Boolean));
        }
        if (typeof st.clickDelayMin === 'number') setClickDelayMin(st.clickDelayMin);
        if (typeof st.clickDelayMax === 'number') setClickDelayMax(st.clickDelayMax);
        if (typeof st.typingDelayMs === 'number') setTypingDelayMs(st.typingDelayMs);
      }
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    loadOpened();
  }, [loadOpened]);

  const handleStartSync = async () => {
    if (!desktopHost?.syncStart) return onNotify('请在客户端中使用同步器', 'error');
    if (selectedIds.length < 2) return onNotify('请至少选择 2 个已打开窗口进行同步', 'error');
    const chosenMaster = masterId && selectedIds.includes(masterId) ? masterId : selectedIds[0];
    setMasterId(chosenMaster);
    setSyncBusy(true);
    try {
      const followerIds = selectedIds.filter((id) => id !== chosenMaster);
      await desktopHost.syncStart({
        masterId: chosenMaster,
        followerIds,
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
    } finally {
      setSyncBusy(false);
    }
  };

  const handleStopSync = async () => {
    if (!desktopHost?.syncStop) return;
    setSyncBusy(true);
    try {
      await desktopHost.syncStop();
      setSyncActive(false);
      setSyncPaused(false);
      onNotify('同步已停止', 'info');
    } catch (error) {
      onNotify(error instanceof Error ? error.message : String(error), 'error');
    } finally {
      setSyncBusy(false);
    }
  };

  const handleTogglePause = async () => {
    if (!desktopHost?.syncPause) return;
    const next = !syncPaused;
    setSyncBusy(true);
    try {
      await desktopHost.syncPause(next);
      setSyncPaused(next);
      onNotify(next ? '已暂停同步' : '已继续同步', 'info');
    } catch (error) {
      onNotify(error instanceof Error ? error.message : String(error), 'error');
    } finally {
      setSyncBusy(false);
    }
  };

  const handleSendText = async () => {
    if (!desktopHost?.syncInputText) {
      return onNotify('请在客户端中使用同步器', 'error');
    }
    try {
      const lines = diffText
        .split('\n')
        .map((l) => l.trim())
        .filter(Boolean);
      const res = await desktopHost.syncInputText({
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
    action: 'sync_from_master' | 'open_urls' | 'close_others' | 'close_blank' | 'activate_all',
  ) => {
    if (!desktopHost?.syncTabsAction) {
      return onNotify('请在客户端中使用同步器', 'error');
    }
    try {
      const urls = urlsText
        .split('\n')
        .map((u) => u.trim())
        .filter(Boolean);
      await desktopHost.syncTabsAction({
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
    <div className="page">
      <PageHeader
        title="窗口同步器"
        tabs={
          <Segment
            value={subTab}
            onChange={setSubTab}
            options={[
              ['windows', '选择窗口'],
              ['actions', '同步操作'],
              ['settings', '同步设置'],
            ]}
          />
        }
      >
        <RefreshButton onClick={loadOpened} />
        {!syncActive ? (
          <button
            onClick={handleStartSync}
            disabled={syncBusy}
            className="btn btn-primary"
          >
            <Play className="w-3.5 h-3.5" />
            <span>开始同步</span>
          </button>
        ) : (
          <>
            <span className="tag tag-success">
              <span className={`w-1.5 h-1.5 rounded-full ${syncPaused ? 'bg-warning-dark' : 'bg-success-dark animate-pulse'}`} />
              {syncPaused ? '已暂停' : `${selectedIds.length} 个窗口同步中`}
            </span>
            <button
              onClick={handleTogglePause}
              disabled={syncBusy}
              className="btn btn-pearl"
            >
              <Pause className="w-3.5 h-3.5" />
              <span>{syncPaused ? '继续' : '暂停'}</span>
            </button>
            <button
              onClick={handleStopSync}
              disabled={syncBusy}
              className="btn btn-danger-solid"
            >
              <Square className="w-3.5 h-3.5" />
              <span>停止同步</span>
            </button>
          </>
        )}
      </PageHeader>

      {/* Tab 1: Select Sync Windows */}
      {subTab === 'windows' && (
        <div className="flex-1 flex flex-col min-h-0">
          <div className="toolbar">
            <p className="text-caption text-ink-60">
              勾选至少 2 个窗口，指定其中一个为「主控」，再点「开始同步」。主控窗口的点击、滚轮和输入会实时同步到其他窗口。
            </p>
            {selectedIds.length > 0 && (
              <span className="text-caption font-semibold text-ink whitespace-nowrap">已选 {selectedIds.length} 个</span>
            )}
          </div>

          <div className="flex-1 overflow-auto">
            <table className="data-table">
              <thead>
                <tr>
                  <th className="w-10">
                    <input
                      type="checkbox"
                      disabled={syncActive}
                      checked={opened.length > 0 && selectedIds.length === opened.length}
                      onChange={() =>
                        setSelectedIds(selectedIds.length === opened.length ? [] : opened.map((x) => x.id))
                      }
                    />
                  </th>
                  <th className="w-20">序号</th>
                  <th>窗口名称</th>
                  <th className="w-28">角色</th>
                  <th className="w-32">操作</th>
                </tr>
              </thead>
              <tbody>
                {opened.length === 0 ? (
                  <TableEmpty
                    colSpan={5}
                    icon={Layers}
                    title="还没有打开的窗口"
                    description="先到「浏览器窗口」页面打开至少 2 个窗口，再回来同步。"
                  />
                ) : (
                  opened.map((w) => {
                    const checked = selectedIds.includes(w.id);
                    const isMaster = masterId === w.id;
                    return (
                      <tr key={w.id} className={checked ? 'is-selected' : undefined}>
                        <td>
                          <input
                            type="checkbox"
                            disabled={syncActive}
                            checked={checked}
                            onChange={() =>
                              setSelectedIds((prev) =>
                                checked ? prev.filter((x) => x !== w.id) : [...prev, w.id]
                              )
                            }
                          />
                        </td>
                        <td className="tnum text-ink-80">#{w.seq}</td>
                        <td className="font-semibold text-ink">{w.name}</td>
                        <td>
                          {isMaster ? (
                            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-xs bg-primary-soft text-primary text-micro font-semibold">
                              <Crown className="w-3 h-3" /> 主控
                            </span>
                          ) : checked ? (
                            <span className="tag">被控</span>
                          ) : (
                            <span className="text-ink-48 text-fine">未勾选</span>
                          )}
                        </td>
                        <td>
                          {!isMaster && (
                            <button
                              disabled={syncActive}
                              onClick={() => {
                                setMasterId(w.id);
                                if (!checked) setSelectedIds((prev) => [...prev, w.id]);
                              }}
                              className="link"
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
        <div className="flex-1 overflow-auto p-6 bg-parchment">
          <div className="max-w-[1160px] mx-auto grid grid-cols-1 lg:grid-cols-2 gap-4 content-start text-caption">
            <section className="hig-card p-5 space-y-4">
              <div>
                <h3 className="text-body font-semibold text-ink">窗口排列与控制</h3>
                <p className="mt-0.5 text-fine text-ink-60">快速整理屏幕中已打开的同步窗口位置</p>
              </div>
              <div className="flex flex-wrap gap-2">
                <button
                  onClick={async () => {
                    try {
                      const res = await api.arrangeFlexable([], 'asc');
                      onNotify(
                        res.arranged ? `已自适应排列 ${res.arranged} 个窗口` : '当前没有运行中的窗口可排列',
                        res.arranged ? 'success' : 'info',
                      );
                    } catch (error) {
                      onNotify(error instanceof Error ? error.message : String(error), 'error');
                    }
                  }}
                  className="btn btn-pearl"
                >
                  一键自适应排列
                </button>
                <button
                  onClick={() => handleTabsAction('activate_all')}
                  className="btn btn-pearl"
                >
                  全部激活置顶
                </button>
              </div>
            </section>

            <section className="hig-card p-5 space-y-3.5">
              <div>
                <h3 className="text-body font-semibold text-ink">标签页同步管理</h3>
                <p className="mt-0.5 text-fine text-ink-60">统一控制全部同步窗口的标签页与批量打开网址</p>
              </div>
              <div className="flex flex-wrap gap-2">
                <button onClick={() => handleTabsAction('sync_from_master')} className="btn btn-pearl">
                  同步主控标签页
                </button>
                <button onClick={() => handleTabsAction('close_others')} className="btn btn-pearl">
                  关闭其他标签页
                </button>
                <button onClick={() => handleTabsAction('close_blank')} className="btn btn-pearl">
                  关闭空白标签页
                </button>
              </div>
              <textarea
                rows={3}
                value={urlsText}
                onChange={(e) => setUrlsText(e.target.value)}
                placeholder={'批量打开链接（每行一个网址），示例：\nhttps://google.com\nhttps://github.com'}
                className="field w-full font-mono text-fine"
              />
              <div className="flex items-center justify-between gap-2">
                <label className="inline-flex items-center gap-1.5 text-fine text-ink-80 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={openFirstCurrent}
                    onChange={(e) => setOpenFirstCurrent(e.target.checked)}
                  />
                  <span>当前标签页打开首行</span>
                </label>
                <button
                  onClick={() => handleTabsAction('open_urls')}
                  className="inline-flex items-center justify-center h-8 px-4 rounded-full bg-primary-soft text-primary text-caption font-semibold hover:bg-primary hover:text-white"
                >
                  批量打开链接
                </button>
              </div>
            </section>

            <section className="lg:col-span-2 hig-card p-5 space-y-3.5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h3 className="text-body font-semibold text-ink">文本管理（同步输入）</h3>
                  <p className="mt-0.5 text-fine text-ink-60">向各同步窗口的焦点输入框分发相同或逐行差异文本</p>
                </div>
                <div className="flex items-center gap-3 text-fine">
                  <label className="inline-flex items-center gap-1.5 cursor-pointer text-ink-80">
                    <input
                      type="checkbox"
                      checked={clearBefore}
                      onChange={(e) => setClearBefore(e.target.checked)}
                    />
                    <span>输入前清空原内容</span>
                  </label>
                  <Segment
                    label="文本方式"
                    value={textMode}
                    onChange={setTextMode}
                    options={[
                      ['unified', '相同文本'],
                      ['diff', '逐行分发'],
                    ]}
                  />
                </div>
              </div>
              {textMode === 'unified' ? (
                <textarea
                  rows={3}
                  value={unifiedText}
                  onChange={(e) => setUnifiedText(e.target.value)}
                  placeholder="输入要同步发送到所有窗口焦点输入框的相同文本..."
                  className="field w-full"
                />
              ) : (
                <textarea
                  rows={4}
                  value={diffText}
                  onChange={(e) => setDiffText(e.target.value)}
                  placeholder="每行一条差异文本，将按窗口顺序依次分发输入到每个窗口..."
                  className="field w-full"
                />
              )}
              <div className="flex justify-end">
                <button
                  onClick={handleSendText}
                  className="inline-flex items-center justify-center h-8 px-4 rounded-full bg-primary-soft text-primary text-caption font-semibold hover:bg-primary hover:text-white"
                >
                  同步输入到窗口
                </button>
              </div>
            </section>
          </div>
        </div>
      )}

      {/* Tab 3: Sync Settings */}
      {subTab === 'settings' && (
        <div className="flex-1 overflow-auto p-6 bg-parchment">
          <section className="hig-card p-5 max-w-[760px] mx-auto">
            <h3 className="text-body font-semibold text-ink mb-2">防风控参数</h3>
            <SettingRow label="鼠标事件随机延迟" desc="被控窗口会在这个区间内随机延迟执行点击，避免动作完全一致">
              <input
                type="number"
                min={0}
                value={clickDelayMin}
                onChange={(e) => setClickDelayMin(Math.max(0, Number(e.target.value) || 0))}
                className="field w-20 text-right tnum"
              />
              <span className="text-ink-60">~</span>
              <input
                type="number"
                min={0}
                value={clickDelayMax}
                onChange={(e) => setClickDelayMax(Math.max(0, Number(e.target.value) || 0))}
                className="field w-20 text-right tnum"
              />
              <span className="text-ink-60 text-fine">毫秒</span>
            </SettingRow>
            <SettingRow label="仿真输入速度">
              <input
                type="number"
                min={10}
                value={typingDelayMs}
                onChange={(e) => setTypingDelayMs(Math.max(10, Number(e.target.value) || 60))}
                className="field w-24 text-right tnum"
              />
              <span className="text-ink-60 text-fine">毫秒/字</span>
            </SettingRow>
            <SettingRow label="开始同步后自动排列窗口">
              <Switch checked={autoArrange} onChange={setAutoArrange} label="开始同步后自动排列窗口" />
            </SettingRow>
          </section>
        </div>
      )}
    </div>
  );
};
