import { desktopHost, requireLocalFeatures } from '../desktopHost';
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDown, ArrowUp, Bot, Cookie, MoreHorizontal, Play, Plus, Square, X } from 'lucide-react';
import { confirmDialog, Field, Menu, Modal, PageHeader, RefreshButton, Segment, TableEmpty } from '../components/ui';
import { api } from '../api';
import type { BrowserProfile, RpaLogItem, RpaStep, RpaTask } from '../types';

interface RpaPageProps {
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const FREQ_LABELS: Record<string, string> = {
  immediately: '单次执行',
  once: '单次执行',
  daily: '每天',
  weekly: '每周',
  cron: '定时 Cron',
};

function taskTimeout(task: RpaTask & { timeoutSeconds?: number }) {
  return task.timeoutSec ?? task.timeoutSeconds ?? 120;
}

const WEEKDAY_OPTIONS: [string, string][] = [
  ['1', '周一'],
  ['2', '周二'],
  ['3', '周三'],
  ['4', '周四'],
  ['5', '周五'],
  ['6', '周六'],
  ['0', '周日'],
];

const WEEKDAY_LABELS: Record<string, string> = Object.fromEntries(WEEKDAY_OPTIONS);

const CRON_FIELD_RANGES: [number, number][] = [
  [0, 59],
  [0, 23],
  [1, 31],
  [1, 12],
  [0, 7],
];

function pad2(value: number) {
  return String(value).padStart(2, '0');
}

function isValidCronField(field: string, min: number, max: number) {
  if (!field) return false;
  return field.split(',').every((part) => {
    if (!part) return false;
    const pieces = part.split('/');
    if (pieces.length > 2) return false;
    const [base, stepText] = pieces;
    if (stepText !== undefined) {
      if (!/^\d+$/.test(stepText) || Number(stepText) < 1) return false;
    }
    if (base === '*') return true;
    const range = base.split('-');
    if (range.length === 1) {
      if (!/^\d+$/.test(base)) return false;
      const value = Number(base);
      return value >= min && value <= max;
    }
    if (range.length === 2) {
      if (!/^\d+$/.test(range[0]) || !/^\d+$/.test(range[1])) return false;
      const start = Number(range[0]);
      const end = Number(range[1]);
      return start >= min && end <= max && start <= end;
    }
    return false;
  });
}

function isValidCron(expr: string) {
  const fields = expr.trim().split(/\s+/);
  return fields.length === 5 && fields.every((field, index) =>
    isValidCronField(field, CRON_FIELD_RANGES[index][0], CRON_FIELD_RANGES[index][1])
  );
}

/** 解析界面生成的每天/每周 Cron，用于回填编辑表单和列表展示。 */
function parseScheduleCron(expr: string): { hour: number; minute: number; weekday: number | null } | null {
  const fields = expr.trim().split(/\s+/);
  if (fields.length !== 5) return null;
  const [minuteField, hourField, dom, month, dow] = fields;
  if (dom !== '*' || month !== '*') return null;
  if (!/^\d{1,2}$/.test(minuteField) || !/^\d{1,2}$/.test(hourField)) return null;
  const minute = Number(minuteField);
  const hour = Number(hourField);
  if (minute > 59 || hour > 23) return null;
  if (dow === '*') return { hour, minute, weekday: null };
  if (!/^[0-7]$/.test(dow)) return null;
  return { hour, minute, weekday: Number(dow) % 7 };
}

function cronFromTime(timeValue: string, weekday?: string) {
  const match = /^(\d{1,2}):(\d{2})$/.exec(timeValue);
  if (!match) return null;
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  if (hour > 23 || minute > 59) return null;
  return weekday === undefined
    ? `${minute} ${hour} * * *`
    : `${minute} ${hour} * * ${weekday}`;
}

function scheduleSummary(task: RpaTask) {
  const base = FREQ_LABELS[task.frequency] || task.frequency;
  const cron = (task.cronExpr || '').trim();
  if (task.frequency === 'daily' || task.frequency === 'weekly') {
    const parsed = parseScheduleCron(cron);
    if (parsed) {
      const clock = `${pad2(parsed.hour)}:${pad2(parsed.minute)}`;
      if (task.frequency === 'daily') return `${base} ${clock}`;
      const weekday = WEEKDAY_LABELS[String(parsed.weekday ?? 0)] || '';
      return `${base} ${weekday} ${clock}`.replace(/\s+/g, ' ').trim();
    }
    return cron ? `${base} ${cron}` : base;
  }
  if (task.frequency === 'cron' && cron) return `${base} ${cron}`;
  return base;
}

const STATUS_LABELS: Record<string, string> = {
  running: '运行中',
  paused: '已暂停',
};

const BROWSER_PAGE_SIZE = 200;
type SavedStep = RpaStep & { value?: unknown };

export const RpaPage: React.FC<RpaPageProps> = ({ onNotify }) => {
  const [tasks, setTasks] = useState<RpaTask[]>([]);
  const [browsers, setBrowsers] = useState<BrowserProfile[]>([]);
  const [browserPage, setBrowserPage] = useState(1);
  const [browserTotal, setBrowserTotal] = useState(0);
  const [loadingBrowsers, setLoadingBrowsers] = useState(false);
  const browserListGeneration = useRef(0);
  const [loading, setLoading] = useState(false);
  const [filterType, setFilterType] = useState<'all' | 'rpa' | 'cookie_robot'>('all');

  // Create / Edit Modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState('');
  const [name, setName] = useState('');
  const [taskType, setTaskType] = useState<RpaTask['taskType']>('rpa');
  const [selectedBrowserIds, setSelectedBrowserIds] = useState<string[]>([]);
  const [frequency, setFrequency] = useState('once');
  const [cronExpr, setCronExpr] = useState('');
  const [scheduleTime, setScheduleTime] = useState('09:00');
  const [weeklyDay, setWeeklyDay] = useState('1');
  const [concurrency, setConcurrency] = useState(2);
  const [timeoutSec, setTimeoutSec] = useState(120);
  const [steps, setSteps] = useState<SavedStep[]>([{ type: 'open_url', url: 'https://www.google.com', waitMs: 3000 }]);
  const [cookieUrlsText, setCookieUrlsText] = useState('https://www.google.com\nhttps://www.youtube.com');

  // Logs Modal
  const [logTask, setLogTask] = useState<RpaTask | null>(null);
  const [logs, setLogs] = useState<RpaLogItem[]>([]);

  const loadData = useCallback(async () => {
    const generation = ++browserListGeneration.current;
    setLoading(true);
    try {
      const [tList, bRes] = await Promise.all([
        api.listRpaTasks(),
        api.listBrowsers({ page: 0, pageSize: BROWSER_PAGE_SIZE }),
      ]);
      if (generation !== browserListGeneration.current) return;
      setTasks(tList || []);
      setBrowsers(bRes.list || []);
      setBrowserTotal(bRes.totalNum);
      setBrowserPage(1);
    } catch (err: unknown) {
      if (generation === browserListGeneration.current) onNotify(String((err as Error).message || err), 'error');
    } finally {
      if (generation === browserListGeneration.current) setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    loadData();
  }, [loadData]);

  const loadMoreBrowsers = async () => {
    const generation = browserListGeneration.current;
    setLoadingBrowsers(true);
    try {
      const result = await api.listBrowsers({ page: browserPage, pageSize: BROWSER_PAGE_SIZE });
      if (generation !== browserListGeneration.current) return;
      setBrowsers(current => [...new Map([...current, ...result.list].map(browser => [browser.id, browser])).values()]);
      setBrowserPage(browserPage + 1);
      setBrowserTotal(result.totalNum);
    } catch (error) {
      if (generation === browserListGeneration.current) onNotify(error instanceof Error ? error.message : String(error), 'error');
    } finally {
      setLoadingBrowsers(false);
    }
  };

  const openCreate = (kind: 'rpa' | 'cookie_robot') => {
    setEditingId('');
    setTaskType(kind);
    setName(kind === 'cookie_robot' ? 'Cookie 自动养号任务' : '新建 RPA 自动化任务');
    setSelectedBrowserIds(browsers.slice(0, 2).map((b) => b.id));
    setFrequency('once');
    setCronExpr('');
    setScheduleTime('09:00');
    setWeeklyDay('1');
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
    setFrequency(t.frequency === 'immediately' ? 'once' : t.frequency || 'once');
    setCronExpr(t.cronExpr || '');
    const parsedSchedule = parseScheduleCron(t.cronExpr || '');
    setScheduleTime(parsedSchedule ? `${pad2(parsedSchedule.hour)}:${pad2(parsedSchedule.minute)}` : '09:00');
    setWeeklyDay(parsedSchedule && parsedSchedule.weekday !== null ? String(parsedSchedule.weekday) : '1');
    setConcurrency(t.concurrency || 2);
    setTimeoutSec(taskTimeout(t));
    const savedSteps = t.steps && t.steps.length ? t.steps : [{ type: 'open_url', url: '', waitMs: 2500 }];
    setSteps(savedSteps);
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
    let finalCronExpr = cronExpr.trim();
    if (frequency === 'daily' || frequency === 'weekly') {
      const generated = cronFromTime(scheduleTime, frequency === 'weekly' ? weeklyDay : undefined);
      if (!generated) {
        onNotify('请选择有效的执行时间', 'error');
        return;
      }
      finalCronExpr = generated;
    } else if (frequency === 'cron') {
      if (!isValidCron(cronExpr)) {
        onNotify('请输入有效的 5 段 Cron 表达式（分 时 日 月 周），例如：0 9 * * *', 'error');
        return;
      }
      finalCronExpr = cronExpr.trim();
    } else {
      finalCronExpr = '';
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
        cronExpr: finalCronExpr,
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
      requireLocalFeatures('运行 RPA 任务', 'runRpaTask');
      if (desktopHost?.runRpaTask) {
        onNotify(`已启动任务「${t.name}」，并发数 ${t.concurrency}`, 'info');
        await desktopHost.runRpaTask(t);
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
      requireLocalFeatures('停止 RPA 任务', 'stopRpaTask');
      await desktopHost?.stopRpaTask(t.id);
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
      prev.includes(id) ? prev.filter((value) => value !== id) : [...prev, id],
    );
  };

  const moveStep = (idx: number, dir: -1 | 1) => {
    const target = idx + dir;
    if (target < 0 || target >= steps.length) return;
    const next = [...steps];
    [next[idx], next[target]] = [next[target], next[idx]];
    setSteps(next);
  };

  const updateStep = (index: number, fields: Partial<SavedStep>) => {
    setSteps(current => current.map((step, i) => i === index ? { ...step, ...fields } : step));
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
        <button onClick={() => openCreate('cookie_robot')} className="btn btn-pearl">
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
              filtered.map((t) => {
                const running = t.status === 'running';
                const status = STATUS_LABELS[t.status] || '空闲';
                const statusColor = running ? 'tag-success' : '';
                return (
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
                    {scheduleSummary(t)} · 并发 {t.concurrency} · 超时 {taskTimeout(t)}s
                  </td>
                  <td>
                    <span className={`tag ${statusColor}`}>
                      {running && <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />}
                      {status}
                    </span>
                  </td>
                  <td className="text-ink-60 text-fine tnum">{t.lastRunTime || '—'}</td>
                  <td>
                    <div className="flex items-center gap-1">
                      {running ? (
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
                );
              })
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
                onChange={(e) => {
                  const next = e.target.value;
                  setFrequency(next);
                  if (next === 'daily' || next === 'weekly') {
                    const parsed = parseScheduleCron(cronExpr);
                    if (parsed) {
                      setScheduleTime(`${pad2(parsed.hour)}:${pad2(parsed.minute)}`);
                      if (next === 'weekly' && parsed.weekday !== null) {
                        setWeeklyDay(String(parsed.weekday));
                      }
                    }
                  }
                }}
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

          {(frequency === 'daily' || frequency === 'weekly') && (
            <div className="grid grid-cols-2 gap-3">
              {frequency === 'weekly' && (
                <Field label="星期">
                  <select
                    value={weeklyDay}
                    onChange={(e) => setWeeklyDay(e.target.value)}
                    className="field w-full"
                  >
                    {WEEKDAY_OPTIONS.map(([value, label]) => (
                      <option key={value} value={value}>{label}</option>
                    ))}
                  </select>
                </Field>
              )}
              <Field label="执行时间（本机本地时间）" hint="需保持桌面客户端运行">
                <input
                  type="time"
                  value={scheduleTime}
                  onChange={(e) => setScheduleTime(e.target.value)}
                  className="field w-full"
                />
              </Field>
            </div>
          )}

          {frequency === 'cron' && (
            <Field label="Cron 表达式" hint="5 段格式：分 时 日 月 周（按本机本地时间执行），支持 *、逗号、范围和 / 步长，例如 0 9 * * 1-5">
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
                onClick={() => setSelectedBrowserIds(selectedBrowserIds.length === browsers.length ? [] : browsers.map(b => b.id))}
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
            {browserPage * BROWSER_PAGE_SIZE < browserTotal && (
              <button type="button" onClick={loadMoreBrowsers} disabled={loading || loadingBrowsers} className="link mt-1.5">
                {loadingBrowsers ? '正在加载…' : `加载更多窗口（已加载 ${browsers.length} / ${browserTotal}）`}
              </button>
            )}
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
                      const type = e.target.value;
                      next[idx] = type === 'scroll' ? { type, pixels: 600 }
                        : type === 'delay' ? { type, ms: 2000 } : { type };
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
                    {st.type === 'url' && <option value="url">url</option>}
                    {st.type === 'wait' && <option value="wait">wait</option>}
                  </select>
                  {(st.type === 'open_url' || st.type === 'url') && (
                    <input
                      value={st.url || ''}
                      onChange={(e) => updateStep(idx, { url: e.target.value })}
                      placeholder="https://..."
                      className="field flex-1"
                    />
                  )}
                  {(st.type === 'delay' || st.type === 'wait') && (
                    <input
                      type="number"
                      value={st.ms ?? 2000}
                      onChange={(e) => updateStep(idx, { ms: Number(e.target.value) || 1000 })}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'scroll' && (
                    <input
                      type="number"
                      value={st.pixels ?? 600}
                      onChange={(e) => updateStep(idx, { pixels: Number(e.target.value) || 400 })}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'click' && (
                    <input
                      value={st.selector || ''}
                      onChange={(e) => updateStep(idx, { selector: e.target.value })}
                      placeholder="CSS 选择器，如 #submit-btn"
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'input' && (
                    <>
                      <input
                        value={st.selector || ''}
                        onChange={(e) => updateStep(idx, { selector: e.target.value })}
                        placeholder="CSS 选择器"
                        className="field w-36"
                      />
                      <input
                        value={st.text || ''}
                        onChange={(e) => updateStep(idx, { text: e.target.value })}
                        placeholder="输入内容"
                        className="field flex-1"
                      />
                    </>
                  )}
                  {st.type === 'eval' && (
                    <input
                      value={st.script || ''}
                      onChange={(e) => updateStep(idx, { script: e.target.value })}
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
