import { desktopHost, getMyGoRpaProgress, isMyGoDesktop, requireLocalFeatures, startMyGoRpa, stopMyGoRpa } from '../desktopHost';
import type { MyGoRpaProgress } from '../desktopHost';
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDown, ArrowUp, Bot, Cookie, MoreHorizontal, Play, Plus, Square, X } from 'lucide-react';
import { confirmDialog, Field, Menu, Modal, PageHeader, RefreshButton, Segment, TableEmpty } from '../components/ui';
import { api, getAuthToken, getBackendUrl } from '../api';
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

const STATUS_LABELS: Record<string, string> = {
  running: '运行中',
  paused: '已暂停',
};

const MYGO_WINDOW_LIMIT = 100;
const BROWSER_PAGE_SIZE = 200;
const MYGO_STEP_TYPES = new Set(['open_url', 'url', 'delay', 'wait', 'scroll', 'click', 'input']);
const MYGO_PAGE_ACTIONS = new Set(['scroll', 'click', 'input']);
const CONTROL_CHARACTER = /\p{Cc}/u;
const utf8 = new TextEncoder();
type SavedStep = RpaStep & { value?: unknown };

function effectiveStepType(step: SavedStep) {
  if (!step || typeof step !== 'object' || Array.isArray(step)) return '';
  return step.type == null || step.type === '' ? 'open_url' : step.type;
}

function savedString(value: unknown, fallback: unknown) {
  const stored = value ?? fallback;
  return stored == null ? '' : typeof stored === 'string' ? stored : null;
}

function savedUrl(step: SavedStep) {
  const url = typeof step.url === 'string' && !step.url.trim() ? undefined : step.url;
  return savedString(url, step.value);
}

function savedInteger(value: unknown, fallback: unknown, defaultValue: number) {
  const stored = value ?? fallback ?? defaultValue;
  const numeric = typeof stored === 'string' && /^[+-]?\d+$/.test(stored.trim()) ? Number(stored) : stored;
  return typeof numeric === 'number' && Number.isSafeInteger(numeric) ? numeric : null;
}

function scrollPixels(step: SavedStep) {
  if (Object.hasOwn(step, 'pixels') && step.pixels === undefined) return null;
  return savedInteger(step.pixels, step.value, 600);
}

function myGoTaskIssue(taskType: string, ids: string[], steps: SavedStep[], concurrency: number) {
  if (taskType !== 'rpa' || steps.some(step => !MYGO_STEP_TYPES.has(effectiveStepType(step)))) {
    return '轻量版支持打开网址、等待、滚动、点击普通控件和填写普通文本。请调整本任务的步骤。';
  }
  if (ids.length < 1 || ids.length > MYGO_WINDOW_LIMIT || new Set(ids).size !== ids.length || ids.some(id => !id)) {
    return '请选择 1 至 100 个互不重复的窗口。';
  }
  if (!Number.isInteger(concurrency) || concurrency < 1 || concurrency > 10) {
    return '并发窗口数须为 1 至 10 的整数。';
  }
  if (steps.length < 1 || steps.length > 100) return '请添加 1 至 100 个步骤。';
  for (const [index, step] of steps.entries()) {
    const label = `第 ${index + 1} 步`;
    const type = effectiveStepType(step);
    if ((type === 'open_url' || type === 'url') && !savedUrl(step)?.trim()) return `${label}请输入网址。`;
    if (type === 'delay' || type === 'wait') {
      const delay = savedInteger(step.ms, step.value, 2000);
      if (delay === null || delay < 0) return `${label}的等待时间须为非负整数（毫秒）。`;
    }
    if (type === 'scroll') {
      const pixels = scrollPixels(step);
      if (pixels === null || pixels === 0 || Math.abs(pixels) > 5000) {
        return `${label}的滚动像素须为 −5000 至 5000 的非零整数。`;
      }
    }
    if (type === 'click' || type === 'input') {
      const selector = typeof step.selector === 'string' ? step.selector.trim() : '';
      if (!selector || utf8.encode(selector).length > 512 || CONTROL_CHARACTER.test(selector)) {
        return `${label}需要有效的 CSS 选择器，长度不超过 512 字节。`;
      }
    }
    if (type === 'input') {
      const text = savedString(step.text, step.value);
      if (text === null || utf8.encode(text).length > 16 * 1024 || CONTROL_CHARACTER.test(text.replace(/[\t\r\n]/g, ''))) {
        return `${label}请输入不超过 16 KiB 的普通文本。`;
      }
    }
  }
  return null;
}

function myGoRunActive(run: MyGoRpaProgress | 'starting' | undefined) {
  return run === 'starting' || Boolean(run && (!run.done || run.finishPending));
}

export const RpaPage: React.FC<RpaPageProps> = ({ onNotify }) => {
  const [tasks, setTasks] = useState<RpaTask[]>([]);
  const [browsers, setBrowsers] = useState<BrowserProfile[]>([]);
  const [browserPage, setBrowserPage] = useState(1);
  const [browserTotal, setBrowserTotal] = useState(0);
  const [loadingBrowsers, setLoadingBrowsers] = useState(false);
  const browserListGeneration = useRef(0);
  const runAttempts = useRef(new Map<string, symbol>());
  const [loading, setLoading] = useState(false);
  const [localRuns, setLocalRuns] = useState<Record<string, MyGoRpaProgress | 'starting'>>({});
  const [filterType, setFilterType] = useState<'all' | 'rpa' | 'cookie_robot'>('all');

  // Create / Edit Modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState('');
  const [name, setName] = useState('');
  const [taskType, setTaskType] = useState<RpaTask['taskType']>('rpa');
  const [selectedBrowserIds, setSelectedBrowserIds] = useState<string[]>([]);
  const [frequency, setFrequency] = useState('once');
  const [cronExpr, setCronExpr] = useState('');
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
    setSelectedBrowserIds(browsers.slice(0, isMyGoDesktop ? 1 : 2).map((b) => b.id));
    setFrequency('once');
    setCronExpr('');
    setConcurrency(isMyGoDesktop ? 1 : 2);
    setTimeoutSec(120);
    setSteps(isMyGoDesktop ? [{ type: 'open_url', url: '', waitMs: 2000 }] : [
      { type: 'open_url', url: 'https://www.amazon.com', waitMs: 3000 },
      { type: 'scroll', pixels: 800 },
      { type: 'delay', ms: 2000 },
    ]);
    setCookieUrlsText('https://www.amazon.com\nhttps://www.ebay.com\nhttps://www.wikipedia.org');
    setModalOpen(true);
  };

  const setLocalRun = (id: string, progress?: MyGoRpaProgress | 'starting') => {
    setLocalRuns(previous => {
      const current = previous[id];
      if (current && current !== 'starting' && current.done && progress !== 'starting') {
        if (!progress) return previous;
        if (progress.runId === current.runId && (!progress.done || (!current.finishPending && progress.finishPending))) {
          return previous;
        }
      }
      const updated = {...previous};
      if (progress) updated[id] = progress;
      else delete updated[id];
      return updated;
    });
  };

  const runMyGoTask = async (task: RpaTask) => {
    const token = getAuthToken();
    const backend = getBackendUrl();
    const attempt = Symbol();
    runAttempts.current.set(task.id, attempt);
    const stillCurrent = () => token === getAuthToken() && backend === getBackendUrl()
      && runAttempts.current.get(task.id) === attempt;
    setLocalRun(task.id, 'starting');
    let progress: MyGoRpaProgress | undefined;
    try {
      progress = await startMyGoRpa(task.id, task.browserIds);
      while (!progress.done) {
        if (!stillCurrent()) return;
        setLocalRun(task.id, progress);
        await new Promise(resolve => setTimeout(resolve, 400));
        if (!stillCurrent()) return;
        progress = await getMyGoRpaProgress(task.id, progress.runId);
      }
      if (!stillCurrent()) return;
      if (progress.finishPending) {
        onNotify(`${progress.message}。服务端尚未确认结束，可点击“确认结束”重试。`, 'error');
      } else {
        onNotify(progress.message, progress.result === 'success' ? 'success' : progress.result === 'stopped' ? 'info' : 'error');
      }
    } catch (error) {
      if (stillCurrent()) onNotify(error instanceof Error ? error.message : String(error), 'error');
    } finally {
      if (stillCurrent()) {
        setLocalRun(task.id, progress?.done ? progress : undefined);
        void loadData();
      }
    }
  };

  const openEdit = (t: RpaTask) => {
    setEditingId(t.id);
    setTaskType(isMyGoDesktop ? t.taskType : t.taskType === 'cookie_robot' ? 'cookie_robot' : 'rpa');
    setName(t.name);
    setSelectedBrowserIds(t.browserIds || []);
    setFrequency(t.frequency === 'immediately' ? 'once' : t.frequency || 'once');
    setCronExpr(t.cronExpr || '');
    setConcurrency(isMyGoDesktop ? t.concurrency ?? 1 : t.concurrency || 2);
    setTimeoutSec(taskTimeout(t));
    const savedSteps = t.steps && t.steps.length ? t.steps : [{ type: 'open_url', url: '', waitMs: 2500 }];
    setSteps(isMyGoDesktop && t.taskType === 'rpa'
      ? savedSteps.map(step => effectiveStepType(step) === 'open_url' && !step.type ? { ...step, type: 'open_url' } : step)
      : savedSteps);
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
    if (isMyGoDesktop && taskType === 'rpa' && steps.every(step => MYGO_STEP_TYPES.has(effectiveStepType(step)))) {
      const issue = myGoTaskIssue(taskType, selectedBrowserIds, steps, concurrency);
      if (issue) {
        onNotify(issue, 'error');
        return;
      }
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
    if (isMyGoDesktop) {
      if (myGoRunActive(localRuns[t.id])) return;
      const issue = myGoTaskIssue(t.taskType, t.browserIds, t.steps || [], t.concurrency);
      if (issue) {
        onNotify(issue, 'info');
        return;
      }
      await runMyGoTask(t);
      return;
    }
    try {
      requireLocalFeatures('运行 RPA 任务', 'runRpaTask');
      if (desktopHost?.runRpaTask) {
        onNotify(`已启动任务「${t.name}」，并发数 ${t.concurrency}`, 'info');
        await desktopHost.runRpaTask(t);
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
      if (isMyGoDesktop) {
        const token = getAuthToken();
        const backend = getBackendUrl();
        const attempt = runAttempts.current.get(t.id);
        const progress = await stopMyGoRpa(t.id);
        if (token !== getAuthToken() || backend !== getBackendUrl() || runAttempts.current.get(t.id) !== attempt) return;
        setLocalRun(t.id, progress);
        onNotify(progress.done ? progress.message : '已请求停止任务', 'info');
        if (progress.done) void loadData();
        return;
      }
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
    setSelectedBrowserIds(prev => {
      if (prev.includes(id)) return prev.filter(value => value !== id);
      if (isMyGoDesktop && prev.length >= MYGO_WINDOW_LIMIT) return prev;
      return [...prev, id];
    });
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
        {!isMyGoDesktop && (
          <button onClick={() => openCreate('cookie_robot')} className="btn btn-pearl">
            <Cookie className="w-4 h-4" /> Cookie 机器人
          </button>
        )}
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
                description={isMyGoDesktop ? '创建手动任务，绑定运行窗口并添加打开网址、等待或页面操作步骤。' : '点右上角创建 RPA 任务，或新建一个自动访问网站、积累 Cookie 的机器人。'}
              />
            ) : (
              filtered.map((t) => {
                const run = localRuns[t.id];
                const progress = run === 'starting' ? undefined : run;
                const pendingFinish = progress?.finishPending;
                const running = myGoRunActive(run) || t.status === 'running';
                let status = STATUS_LABELS[t.status] || '空闲';
                if (pendingFinish) status = '结束待确认';
                else if (run === 'starting') status = '准备中';
                else if (progress?.done) status = progress.result === 'success' ? '已完成' : progress.result === 'stopped' ? '已停止' : '失败';
                else if (progress) status = progress.total ? `已完成步骤 ${progress.step}/${progress.total}` : '准备中';
                const hasWindowTotals = progress && [progress.completedWindows, progress.failedWindows, progress.stoppedWindows].some(value => value !== undefined);
                const statusColor = progress?.done && progress.result === 'error' ? 'tag-danger'
                  : !pendingFinish && (running || progress?.result === 'success') ? 'tag-success' : '';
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
                    {FREQ_LABELS[t.frequency] || t.frequency} · 并发 {t.concurrency} · 超时 {taskTimeout(t)}s
                  </td>
                  <td>
                    <div className="space-y-1" role={isMyGoDesktop ? 'status' : undefined}>
                      <span className={`tag ${statusColor}`}>
                        {running && !pendingFinish && <span className="w-1.5 h-1.5 rounded-full bg-success-dark" />}
                        {status}
                      </span>
                      {progress && hasWindowTotals && (
                        <div className="text-micro text-ink-60 whitespace-nowrap tnum">
                          完成 {progress.completedWindows ?? 0} · 失败 {progress.failedWindows ?? 0} · 停止 {progress.stoppedWindows ?? 0}
                        </div>
                      )}
                      {progress?.done && progress.message && (
                        <div className="max-w-48 text-micro text-ink-60" title={progress.message}>{progress.message}</div>
                      )}
                    </div>
                  </td>
                  <td className="text-ink-60 text-fine tnum">{t.lastRunTime || '—'}</td>
                  <td>
                    <div className="flex items-center gap-1">
                      {running ? (
                        <button
                          onClick={() => handleStop(t)}
                          disabled={run === 'starting'}
                          className="inline-flex items-center justify-center gap-1 h-7 px-3 rounded-full bg-danger-soft text-danger text-fine font-semibold hover:bg-danger hover:text-white whitespace-nowrap"
                        >
                          <Square className="w-3 h-3 fill-current" /> {pendingFinish ? '确认结束' : '停止'}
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
            <Field label={isMyGoDesktop ? '执行频率（轻量版手动运行）' : '执行频率'}>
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
                {isMyGoDesktop ? `绑定执行窗口（已选 ${selectedBrowserIds.length}，最多 ${MYGO_WINDOW_LIMIT} 个）`
                  : `绑定执行窗口（已选 ${selectedBrowserIds.length} / ${browsers.length}）`}
              </label>
              {isMyGoDesktop ? (
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    disabled={selectedBrowserIds.length >= MYGO_WINDOW_LIMIT || browsers.every(b => selectedBrowserIds.includes(b.id))}
                    onClick={() => setSelectedBrowserIds(current => {
                      const remaining = Math.max(0, MYGO_WINDOW_LIMIT - current.length);
                      return [...current, ...browsers.filter(b => !current.includes(b.id)).slice(0, remaining).map(b => b.id)];
                    })}
                    className="link"
                  >
                    选择列表窗口
                  </button>
                  <button type="button" disabled={!selectedBrowserIds.length} onClick={() => setSelectedBrowserIds([])} className="link">
                    清空选择
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => setSelectedBrowserIds(selectedBrowserIds.length === browsers.length ? [] : browsers.map(b => b.id))}
                  className="link"
                >
                  {selectedBrowserIds.length === browsers.length ? '取消全选' : '全选所有窗口'}
                </button>
              )}
            </div>
            <div className="max-h-[128px] overflow-y-auto p-2 rounded-md border border-black/[0.06] bg-parchment/80 grid grid-cols-2 gap-1">
              {browsers.map((b) => (
                <label key={b.id} className="flex items-center gap-2 text-fine px-2 py-1.5 rounded-xs hover:bg-canvas cursor-pointer">
                  <input
                    type="checkbox"
                    checked={selectedBrowserIds.includes(b.id)}
                    disabled={isMyGoDesktop && selectedBrowserIds.length >= MYGO_WINDOW_LIMIT && !selectedBrowserIds.includes(b.id)}
                    onChange={() => toggleBrowser(b.id)}
                  />
                  <span className="truncate tnum">
                    #{b.seq} {b.name || '未命名'}
                  </span>
                </label>
              ))}
            </div>
            {isMyGoDesktop && browserPage * BROWSER_PAGE_SIZE < browserTotal && (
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
                  disabled={isMyGoDesktop && steps.length >= 100}
                  onClick={() => setSteps((prev) => [...prev, { type: 'open_url', url: '', waitMs: 2500 }])}
                  className="link"
                >
                  + 添加步骤
                </button>
              </div>
              {isMyGoDesktop && taskType === 'rpa' && (
                <p className="text-fine text-ink-60">
                  {steps.some(step => MYGO_PAGE_ACTIONS.has(step.type))
                    ? '滚动、点击或填写任务需先打开所有绑定窗口，在各当前标签页点击工具栏中的「智纹浏览器手动标签管理」。任务在授权标签页内打开同源网址。元素步骤只操作唯一可见的普通控件，登录、付款和表单提交由用户本人完成。请勿在任务中填写凭据。'
                    : '打开网址和等待可使用已打开的窗口，也可由任务临时打开窗口。任务结束时仅关闭本次任务临时打开的窗口。'}
                </p>
              )}
              {steps.map((st, idx) => (
                <div key={idx} className="flex items-center gap-2 p-2.5 rounded-md bg-parchment/80 border border-black/[0.05]">
                  <span className="w-5 text-center text-fine text-ink-60 tnum">{idx + 1}</span>
                  <select
                    value={st.type}
                    onChange={(e) => {
                      const next = [...steps];
                      const type = e.target.value;
                      next[idx] = isMyGoDesktop && type === 'scroll' ? { type, pixels: 600 }
                        : isMyGoDesktop && type === 'delay' ? { type, ms: 2000 } : { type };
                      setSteps(next);
                    }}
                    className="field"
                  >
                    <option value="open_url">打开网址</option>
                    <option value="delay">等待延迟(ms)</option>
                    <option value="scroll">页面滚动(px)</option>
                    <option value="click">{isMyGoDesktop ? '点击普通控件' : '点击元素'}</option>
                    <option value="input">{isMyGoDesktop ? '填写普通文本' : '输入文本'}</option>
                    {(!isMyGoDesktop || st.type === 'eval') && <option value="eval">{isMyGoDesktop ? '历史脚本步骤' : '执行 JS'}</option>}
                    {st.type === 'url' && <option value="url">{isMyGoDesktop ? '打开网址（旧格式）' : 'url'}</option>}
                    {st.type === 'wait' && <option value="wait">{isMyGoDesktop ? '等待延迟（旧格式）' : 'wait'}</option>}
                    {!MYGO_STEP_TYPES.has(st.type) && st.type !== 'eval' && (
                      <option value={st.type}>{st.type}</option>
                    )}
                  </select>
                  {(st.type === 'open_url' || (isMyGoDesktop && st.type === 'url')) && (
                    <input
                      value={isMyGoDesktop ? savedUrl(st) ?? '' : st.url || ''}
                      onChange={(e) => updateStep(idx, isMyGoDesktop ? { url: e.target.value, value: undefined } : { url: e.target.value })}
                      placeholder="https://..."
                      className="field flex-1"
                    />
                  )}
                  {(st.type === 'delay' || (isMyGoDesktop && st.type === 'wait')) && (
                    <input
                      type="number"
                      value={isMyGoDesktop ? savedInteger(st.ms, st.value, 2000) ?? '' : st.ms ?? 2000}
                      onChange={(e) => updateStep(idx, { ms: Number(e.target.value) || 1000 })}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'scroll' && (
                    <input
                      type="number"
                      min={isMyGoDesktop ? -5000 : undefined}
                      max={isMyGoDesktop ? 5000 : undefined}
                      aria-label={isMyGoDesktop ? '滚动像素，负值向上' : undefined}
                      value={isMyGoDesktop ? scrollPixels(st) ?? '' : st.pixels ?? 600}
                      onChange={(e) => {
                        const pixels = isMyGoDesktop ? (e.target.value === '' ? undefined : Number(e.target.value)) : Number(e.target.value) || 400;
                        updateStep(idx, { pixels });
                      }}
                      className="field flex-1"
                    />
                  )}
                  {st.type === 'click' && (
                    <input
                      value={st.selector || ''}
                      onChange={(e) => updateStep(idx, { selector: e.target.value })}
                      placeholder={isMyGoDesktop ? '唯一的 CSS 选择器，如 #show-details' : 'CSS 选择器，如 #submit-btn'}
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
                      {isMyGoDesktop ? (
                        <textarea
                          rows={1}
                          value={savedString(st.text, st.value) ?? ''}
                          onChange={(e) => updateStep(idx, { text: e.target.value })}
                          placeholder="普通文本（留空会清空字段）"
                          className="field flex-1 min-w-0"
                        />
                      ) : (
                        <input
                          value={st.text || ''}
                          onChange={(e) => updateStep(idx, { text: e.target.value })}
                          placeholder="输入内容"
                          className="field flex-1"
                        />
                      )}
                    </>
                  )}
                  {st.type === 'eval' && (
                    <input
                      value={st.script || ''}
                      readOnly={isMyGoDesktop}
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
