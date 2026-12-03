import React, { useCallback, useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, Bot, Cookie, MoreHorizontal, Play, Plus, Square, X } from 'lucide-react';
import { confirmDialog, Field, Menu, Modal, PageHeader, RefreshButton, Segment, TableEmpty } from '../components/ui';
import { api } from '../api';
import type { BrowserProfile, RpaLogItem, RpaStep, RpaTask } from '../types';

interface RpaPageProps {
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const FREQ_LABELS: Record<string, string> = {
  once: '单次执行',
  daily: '每天',
  weekly: '每周',
  cron: '定时 Cron',
};

export const RpaPage: React.FC<RpaPageProps> = ({ onNotify }) => {
  const [tasks, setTasks] = useState<RpaTask[]>([]);
  const [browsers, setBrowsers] = useState<BrowserProfile[]>([]);
  const [loading, setLoading] = useState(false);
  const [filterType, setFilterType] = useState<'all' | 'rpa' | 'cookie_robot'>('all');

  // Create / Edit Modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState('');
  const [name, setName] = useState('');
  const [taskType, setTaskType] = useState<'rpa' | 'cookie_robot'>('rpa');
  const [selectedBrowserIds, setSelectedBrowserIds] = useState<string[]>([]);
  const [frequency, setFrequency] = useState('once');
  const [cronExpr, setCronExpr] = useState('');
  const [concurrency, setConcurrency] = useState(2);
  const [timeoutSec, setTimeoutSec] = useState(120);
  const [steps, setSteps] = useState<RpaStep[]>([{ type: 'open_url', url: 'https://www.google.com', waitMs: 3000 }]);
  const [cookieUrlsText, setCookieUrlsText] = useState('https://www.google.com\nhttps://www.youtube.com');

  // Logs Modal
  const [logTask, setLogTask] = useState<RpaTask | null>(null);
  const [logs, setLogs] = useState<RpaLogItem[]>([]);

  const loadData = useCallback(async () => {
    setLoading(true);
    try {
      const [tList, bRes] = await Promise.all([
        api.listRpaTasks(),
        api.listBrowsers({ page: 0, pageSize: 200 }),
      ]);
      setTasks(tList || []);
      setBrowsers(bRes.list || []);
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    loadData();
  }, [loadData]);

  const openCreate = (kind: 'rpa' | 'cookie_robot') => {
    setEditingId('');
    setTaskType(kind);
    setName(kind === 'cookie_robot' ? 'Cookie 自动养号任务' : '新建 RPA 自动化任务');
    setSelectedBrowserIds(browsers.slice(0, 2).map((b) => b.id));
    setFrequency('once');
    setCronExpr('');
    setConcurrency(2);
    setTimeoutSec(120);
    setSteps([
      { type: 'open_url', url: 'https://www.amazon.com', waitMs: 3000 },
      { type: 'scroll', pixels: 800 },
      { type: 'delay', ms: 2000 },
    ]);
    setCookieUrlsText('https://www.amazon.com\nhttps://www.ebay.com\nhttps://www.wikipedia.org');
    setModalOpen(true);
  };

  const openEdit = (t: RpaTask) => {
    setEditingId(t.id);
    setTaskType(t.taskType === 'cookie_robot' ? 'cookie_robot' : 'rpa');
    setName(t.name);
    setSelectedBrowserIds(t.browserIds || []);
    setFrequency(t.frequency || 'once');
    setCronExpr(t.cronExpr || '');
    setConcurrency(t.concurrency || 2);
    setTimeoutSec(t.timeoutSec || 120);
    setSteps(t.steps && t.steps.length ? t.steps : [{ type: 'open_url', url: '', waitMs: 2500 }]);
    if (t.taskType === 'cookie_robot') {
      const urls = (t.steps || []).filter((s) => s.type === 'open_url' && s.url).map((s) => s.url!);
      setCookieUrlsText(urls.join('\n'));
    }
    setModalOpen(true);
  };

  const handleSave = async () => {
    if (!name.trim()) {
      onNotify('请输入任务名称', 'error');
      return;
    }
    let finalSteps = steps;
    if (taskType === 'cookie_robot') {
      const urls = cookieUrlsText
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean);
      if (!urls.length) {
        onNotify('请至少填写一个 Cookie 预热目标网址', 'error');
        return;
      }
      finalSteps = [];
      for (const u of urls) {
        finalSteps.push({ type: 'open_url', url: u, waitMs: 3000 });
        finalSteps.push({ type: 'scroll', pixels: 650 });
        finalSteps.push({ type: 'delay', ms: 2000 });
      }
    }
    try {
      await api.saveRpaTask({
        id: editingId || undefined,
        name: name.trim(),
        taskType,
        browserIds: selectedBrowserIds,
        steps: finalSteps,
        frequency,
        cronExpr: cronExpr.trim(),
        concurrency,
        timeoutSec,
      });
      onNotify(editingId ? '任务已更新' : '任务已创建', 'success');
      setModalOpen(false);
      loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleRun = async (t: RpaTask) => {
    if (!t.browserIds || !t.browserIds.length) {
      onNotify('请先编辑任务并绑定至少一个浏览器窗口', 'error');
      return;
    }
    try {
      if (window.bitElectron?.runRpaTask) {
        onNotify(`已启动任务「${t.name}」，并发数 ${t.concurrency}`, 'info');
        await window.bitElectron.runRpaTask(t);
        onNotify(`任务「${t.name}」执行结束`, 'success');
      } else {
        await api.updateRpaStatus(t.id, 'running', true);
        await api.addRpaLog({ taskId: t.id, status: 'info', content: '非桌面端模式：已记录触发调度' });
        await api.updateRpaStatus(t.id, 'idle', false);
        onNotify('已触发任务状态更新（请在桌面端执行浏览器自动化）', 'info');
      }
      loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
      loadData();
    }
  };

  const handleStop = async (t: RpaTask) => {
    try {
      await window.bitElectron?.stopRpaTask(t.id);
      await api.updateRpaStatus(t.id, 'idle', false);
      onNotify(`已停止任务「${t.name}」`, 'info');
      loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const handleDelete = async (task: RpaTask) => {
    const ok = await confirmDialog({
      title: `删除任务「${task.name}」`,
      message: '任务和它的步骤会一起删除。',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteRpaTasks([task.id]);
      onNotify('已删除任务', 'success');
      loadData();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const openLogs = async (t: RpaTask) => {
    setLogTask(t);
    try {
      setLogs(await api.listRpaLogs(t.id));
    } catch {
      setLogs([]);
    }
  };

  const toggleBrowser = (id: string) => {
    setSelectedBrowserIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const moveStep = (idx: number, dir: -1 | 1) => {
    const target = idx + dir;
    if (target < 0 || target >= steps.length) return;
    const next = [...steps];
    [next[idx], next[target]] = [next[target], next[idx]];
    setSteps(next);
  };

  const filtered = tasks.filter((t) => filterType === 'all' || t.taskType === filterType);

  return (
    <div className="page">
      <PageHeader
        title="RPA 自动化"
        tabs={
          <Segment
            label="任务类型"
            value={filterType}
            onChange={setFilterType}
            options={[
              ['all', '全部任务'],
              ['rpa', 'RPA 流程'],
              ['cookie_robot', 'Cookie 机器人'],
            ]}
          />
        }
      >
        <RefreshButton loading={loading} onClick={loadData} />
        <button
          onClick={() => openCreate('cookie_robot')}
          className="btn btn-pearl"
        >
          <Cookie className="w-4 h-4" /> Cookie 机器人
        </button>
        <button
          onClick={() => openCreate('rpa')}
          className="btn btn-primary"
        >
          <Plus className="w-4 h-4" /> 创建 RPA 任务
        </button>
      </PageHeader>

      {/* Table */}
      <div className="flex-1 overflow-auto">
        <table className="data-table has-actions">
          <thead>
            <tr>
              <th>任务名称</th>
              <th>类型</th>
              <th>绑定窗口</th>
              <th>步骤数</th>
              <th>执行频率 / 并发</th>
              <th>状态</th>
              <th>最近运行</th>
              <th className="w-36">操作</th>
            </tr>
          </thead>
          <tbody>
            {filtered.length === 0 ? (
              <TableEmpty
                colSpan={8}
                loading={loading}
                icon={Bot}
                title="还没有自动化任务"
                description="点右上角创建 RPA 任务，或新建一个自动访问网站、积累 Cookie 的机器人。"
              />
            ) : (
              filtered.map((t) => (
                <tr key={t.id}>
                  <td className="font-semibold text-ink">{t.name}</td>
                  <td>
                    {t.taskType === 'cookie_robot' ? (
                      <span className="tag">
                        Cookie 机器人
                      </span>
                    ) : (
                      <span className="tag">
                        RPA 流程
                      </span>
                    )}
                  </td>
                  <td className="text-ink-80 whitespace-nowrap">{(t.browserIds || []).length} 个窗口</td>
                  <td className="text-ink-80">{(t.steps || []).length} 步</td>
                  <td className="text-ink-80">
                    {FREQ_LABELS[t.frequency] || t.frequency} · 并发 {t.concurrency} · 超时 {t.timeoutSec}s
                  </td>
                  <td>
                    <span className={`tag ${t.status === 'running' ? 'tag-success' : ''}`}>
                      {t.status === 'running' && <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />}
                      {t.status === 'running' ? '运行中' : '空闲'}
                    </span>
                  </td>
                  <td className="text-ink-60 text-fine tnum">{t.lastRunTime || '—'}</td>
                  <td>
                    <div className="flex items-center gap-1">
                      {t.status === 'running' ? (
                        <button
                          onClick={() => handleStop(t)}
                          className="inline-flex items-center justify-center gap-1 h-7 px-3 rounded-full bg-danger-soft text-danger text-fine font-semibold hover:bg-danger hover:text-white whitespace-nowrap"
                        >
                          <Square className="w-3 h-3 fill-current" /> 停止
                        </button>
                      ) : (
                        <button
                          onClick={() => handleRun(t)}
                          className="inline-flex items-center justify-center gap-1 h-7 px-3 rounded-full bg-primary-soft text-primary text-fine font-semibold hover:bg-primary hover:text-white whitespace-nowrap"
                        >
                          <Play className="w-3 h-3 fill-current" /> 运行
                        </button>
                      )}
                      <Menu
                        title={`任务「${t.name}」的更多操作`}
                        className="btn-icon"
                        width={128}
                        items={[
                          { label: '执行日志', onSelect: () => openLogs(t) },
                          { label: '编辑', onSelect: () => openEdit(t) },
                          'divider',
                          { label: '删除', danger: true, onSelect: () => handleDelete(t) },
                        ]}
                      >
                        <MoreHorizontal className="w-4 h-4" />
                      </Menu>
                    </div>
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      {/* Create / Edit Modal */}
      {modalOpen && (
        <Modal
          title={editingId ? '编辑任务' : taskType === 'cookie_robot' ? '新建 Cookie 机器人' : '创建 RPA 自动化任务'}
          width={680}
          onClose={() => setModalOpen(false)}
          closeOnEsc={false}
          bodyClassName="space-y-4"
          footer={<>
            <button onClick={() => setModalOpen(false)} className="btn btn-pearl">
              取消
            </button>
            <button onClick={handleSave} className="btn btn-primary">
              保存任务
            </button>
          </>}
        >
          <div className="grid grid-cols-2 gap-3">
            <Field label="任务名称">
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="field w-full"
              />
            </Field>
            <Field label="执行频率">
              <select
                value={frequency}
                onChange={(e) => setFrequency(e.target.value)}
                className="field w-full"
              >
                <option value="once">单次执行</option>
                <option value="daily">每天定时</option>
                <option value="weekly">每周定时</option>
                <option value="cron">自定义 Cron</option>
              </select>
            </Field>
            <Field label="并发窗口数 (1~10)">
              <input
                type="number"
                min={1}
                max={10}
                value={concurrency}
                onChange={(e) => setConcurrency(Number(e.target.value) || 1)}
                className="field w-full"
              />
            </Field>
            <Field label="单窗口超时时间（秒）">
              <input
                type="number"
                min={10}
                max={3600}
                value={timeoutSec}
                onChange={(e) => setTimeoutSec(Number(e.target.value) || 120)}
                className="field w-full"
              />
            </Field>
          </div>

          {frequency === 'cron' && (
            <Field label="Cron 表达式">
              <input
                value={cronExpr}
                onChange={(e) => setCronExpr(e.target.value)}
                placeholder="例如：0 9 * * *"
                className="field w-full font-mono"
              />
            </Field>
          )}

          {/* Bind Browsers */}
          <div>
            <div className="flex items-center justify-between mb-1.5">
              <label className="text-fine text-ink-80">
                绑定执行窗口（已选 {selectedBrowserIds.length} / {browsers.length}）
              </label>
              <button
                type="button"
                onClick={() =>
                  setSelectedBrowserIds(
                    selectedBrowserIds.length === browsers.length ? [] : browsers.map((b) => b.id)
                  )
                }
                className="link"
              >
                {selectedBrowserIds.length === browsers.length ? '取消全选' : '全选所有窗口'}
              </button>
            </div>
            <div className="max-h-[128px] overflow-y-auto p-2 rounded-md border border-black/[0.06] bg-parchment/80 grid grid-cols-2 gap-1">
              {browsers.map((b) => (
                <label key={b.id} className="flex items-center gap-2 text-fine px-2 py-1.5 rounded-xs hover:bg-canvas cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedBrowserIds.includes(b.id)}
                    onChange={() => toggleBrowser(b.id)}
                  />
                  <span className="truncate tnum">
                    #{b.seq} {b.name || '未命名'}
                  </span>
                </label>
              ))}
            </div>
          </div>

          {/* Steps Editor OR Cookie Robot URL List */}
          {taskType === 'cookie_robot' ? (
            <Field label="Cookie 预热目标网站列表（每行一个 URL，系统将自动依次访问、拟真滚动并停留蓄积 Cookie）">
              <textarea
                rows={5}
                value={cookieUrlsText}
                onChange={(e) => setCookieUrlsText(e.target.value)}
                className="field w-full font-mono"
              />
            </Field>
          ) : (
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <label className="text-fine font-semibold text-ink">自动化操作步骤（顺序执行）</label>
                <button
                  type="button"
                  onClick={() => setSteps((prev) => [...prev, { type: 'open_url', url: '', waitMs: 2500 }])}
                  className="link"
                >
                  + 添加步骤
                </button>
              </div>
              {steps.map((st, idx) => (
                <div key={idx} className="flex items-center gap-2 p-2.5 rounded-md bg-parchment/80 border border-black/[0.05]">
                  <span className="w-5 text-center text-fine text-ink-60 tnum">{idx + 1}</span>
                  <select
                    value={st.type}
                    onChange={(e) => {
                      const next = [...steps];
                      next[idx] = { type: e.target.value };
                      setSteps(next);
                    }}
                    className="field"
                  >
                    <option value="open_url">打开网址</option>
                    <option value="delay">等待延迟(ms)</option>
                    <option value="scroll">页面滚动(px)</option>
                    <option value="click">点击元素</option>
                    <option value="input">输入文本</option>
                    <option value="eval">执行 JS</option>
                  </select>
                  {st.type === 'open_url' && (
                    <input
                      value={st.url || ''}
                      onChange={(e) => {
                        const next = [...steps];
                        next[idx] = { ...st, url: e.target.value };
                        setSteps(next);
                      }}
                      placeholder="https://..."
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'delay' && (
                    <input
                      type="number"
                      value={st.ms ?? 2000}
                      onChange={(e) => {
                        const next = [...steps];
                        next[idx] = { ...st, ms: Number(e.target.value) || 1000 };
                        setSteps(next);
                      }}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'scroll' && (
                    <input
                      type="number"
                      value={st.pixels ?? 600}
                      onChange={(e) => {
                        const next = [...steps];
                        next[idx] = { ...st, pixels: Number(e.target.value) || 400 };
                        setSteps(next);
                      }}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'click' && (
                    <input
                      value={st.selector || ''}
                      onChange={(e) => {
                        const next = [...steps];
                        next[idx] = { ...st, selector: e.target.value };
                        setSteps(next);
                      }}
                      placeholder="CSS 选择器，如 #submit-btn"
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'input' && (
                    <>
                      <input
                        value={st.selector || ''}
                        onChange={(e) => {
                          const next = [...steps];
                          next[idx] = { ...st, selector: e.target.value };
                          setSteps(next);
                        }}
                        placeholder="CSS 选择器"
                        className="field w-36"
                      />
                      <input
                        value={st.text || ''}
                        onChange={(e) => {
                          const next = [...steps];
                          next[idx] = { ...st, text: e.target.value };
                          setSteps(next);
                        }}
                        placeholder="输入内容"
                        className="field flex-1"
                      />
                    </>
                  )}
                  {st.type === 'eval' && (
                    <input
                      value={st.script || ''}
                      onChange={(e) => {
                        const next = [...steps];
                        next[idx] = { ...st, script: e.target.value };
                        setSteps(next);
                      }}
                      placeholder="document.title"
                      className="field flex-1 font-mono"
                    />
                  )}
                  <button type="button" onClick={() => moveStep(idx, -1)} className="p-1 text-ink-60 hover:text-primary">
                    <ArrowUp className="w-3.5 h-3.5" />
                  </button>
                  <button type="button" onClick={() => moveStep(idx, 1)} className="p-1 text-ink-60 hover:text-primary">
                    <ArrowDown className="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => setSteps((prev) => prev.filter((_, i) => i !== idx))}
                    className="p-1 text-ink-60 hover:text-danger"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </Modal>
      )}

      {/* Logs Modal */}
      {logTask && (
        <Modal
          title={`执行日志：${logTask.name}`}
          width={640}
          onClose={() => setLogTask(null)}
          bodyClassName="space-y-2 text-fine"
        >
          {logs.length === 0 ? (
            <div className="py-10 text-center text-ink-60">暂无执行日志</div>
          ) : (
            logs.map((l) => (
              <div key={l.id} className="px-3 py-2.5 rounded-md bg-parchment/70 border border-black/[0.05] flex items-start justify-between gap-3">
                <div>
                  <span
                    className={`tag mr-2 ${
                      l.status === 'error'
                        ? 'tag-danger'
                        : l.status === 'success'
                          ? 'tag-success'
                          : 'bg-primary-soft text-primary'
                    }`}
                  >
                    {l.status}
                  </span>
                  <span className="text-ink">{l.content}</span>
                </div>
                <span className="text-micro text-ink-48 tnum shrink-0">{l.createdTime}</span>
              </div>
            ))
          )}
        </Modal>
      )}
    </div>
  );
};
