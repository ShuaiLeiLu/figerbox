import React, { useCallback, useEffect, useState } from 'react';
import {
  Bot,
  Cookie,
  Plus,
  Play,
  Square,
  Trash2,
  Edit3,
  FileText,
  RefreshCw,
  X,
  ArrowUp,
  ArrowDown,
} from 'lucide-react';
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

  const handleDelete = async (id: string) => {
    if (!confirm('确认删除该 RPA 自动化任务？')) return;
    try {
      await api.deleteRpaTasks([id]);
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
    <div className="h-full flex flex-col bg-white rounded-[16px] shadow-[0_6px_24px_rgba(37,99,235,0.06)] border border-white/90 overflow-hidden">
      {/* Header */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <div className="text-[16px] font-bold text-[#1e293b] flex items-center gap-2">
            <Bot className="w-5 h-5 text-[#2563eb]" />
            RPA 自动化与 Cookie 机器人
          </div>
          <div className="inline-flex p-0.5 rounded-lg bg-[#f1f5fb] text-[12px]">
            {(
              [
                ['all', '全部任务'],
                ['rpa', 'RPA 流程'],
                ['cookie_robot', 'Cookie Robot'],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                onClick={() => setFilterType(k)}
                className={`px-3 py-1 rounded-md font-medium transition ${
                  filterType === k ? 'bg-white text-[#2563eb] shadow-sm' : 'text-[#64748b]'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={() => openCreate('rpa')}
            className="h-8 px-3.5 rounded-lg bg-[#2563eb] text-white text-[12.5px] font-medium hover:bg-[#1d4ed8] flex items-center gap-1.5"
          >
            <Plus className="w-3.5 h-3.5" /> 创建 RPA 任务
          </button>
          <button
            onClick={() => openCreate('cookie_robot')}
            className="h-8 px-3.5 rounded-lg bg-[#eff6ff] text-[#2563eb] border border-[#cde0ff] text-[12.5px] font-medium hover:bg-[#dbeafe] flex items-center gap-1.5"
          >
            <Cookie className="w-3.5 h-3.5" /> 新建 Cookie 机器人
          </button>
          <button
            onClick={loadData}
            className="h-8 w-8 rounded-lg border border-[#dce4f2] flex items-center justify-center text-[#475569] hover:text-[#2563eb]"
            title="刷新"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Table */}
      <div className="flex-1 overflow-auto px-5 py-3">
        <table className="w-full text-[12.5px] border-collapse">
          <thead>
            <tr className="bg-[#f8fafd] text-[#64748b] text-left border-b border-[#edf2f9]">
              <th className="py-2.5 px-3 font-medium">任务名称</th>
              <th className="py-2.5 px-3 font-medium">类型</th>
              <th className="py-2.5 px-3 font-medium">绑定窗口</th>
              <th className="py-2.5 px-3 font-medium">步骤数</th>
              <th className="py-2.5 px-3 font-medium">执行频率 / 并发</th>
              <th className="py-2.5 px-3 font-medium">状态</th>
              <th className="py-2.5 px-3 font-medium">最近运行</th>
              <th className="py-2.5 px-3 font-medium text-right">操作</th>
            </tr>
          </thead>
          <tbody>
            {filtered.length === 0 ? (
              <tr>
                <td colSpan={8} className="py-14 text-center text-[#94a3b8]">
                  暂无 RPA / Cookie 机器人任务，点击右上角创建您的第一个自动化流程
                </td>
              </tr>
            ) : (
              filtered.map((t) => (
                <tr key={t.id} className="border-b border-[#f1f5fb] hover:bg-[#f8fbff]">
                  <td className="py-3 px-3 font-medium text-[#1e293b]">{t.name}</td>
                  <td className="py-3 px-3">
                    {t.taskType === 'cookie_robot' ? (
                      <span className="px-2 py-0.5 rounded-full text-[11px] bg-amber-50 text-amber-700 border border-amber-200">
                        Cookie Robot
                      </span>
                    ) : (
                      <span className="px-2 py-0.5 rounded-full text-[11px] bg-blue-50 text-blue-700 border border-blue-200">
                        RPA 流程
                      </span>
                    )}
                  </td>
                  <td className="py-3 px-3 text-[#475569]">{(t.browserIds || []).length} 个窗口</td>
                  <td className="py-3 px-3 text-[#475569]">{(t.steps || []).length} 步</td>
                  <td className="py-3 px-3 text-[#475569]">
                    {FREQ_LABELS[t.frequency] || t.frequency} · 并发 {t.concurrency} · 超时 {t.timeoutSec}s
                  </td>
                  <td className="py-3 px-3">
                    <span
                      className={`px-2 py-0.5 rounded-full text-[11px] ${
                        t.status === 'running'
                          ? 'bg-emerald-50 text-emerald-700 border border-emerald-200'
                          : 'bg-slate-100 text-slate-600'
                      }`}
                    >
                      {t.status === 'running' ? '运行中' : '空闲'}
                    </span>
                  </td>
                  <td className="py-3 px-3 text-[#64748b]">{t.lastRunTime || '—'}</td>
                  <td className="py-3 px-3">
                    <div className="flex items-center justify-end gap-1.5">
                      {t.status === 'running' ? (
                        <button
                          onClick={() => handleStop(t)}
                          className="h-7 px-2.5 rounded-md bg-red-50 text-red-600 border border-red-200 hover:bg-red-100 flex items-center gap-1 text-[12px]"
                        >
                          <Square className="w-3 h-3" /> 停止
                        </button>
                      ) : (
                        <button
                          onClick={() => handleRun(t)}
                          className="h-7 px-2.5 rounded-md bg-[#eff6ff] text-[#2563eb] border border-[#cde0ff] hover:bg-[#dbeafe] flex items-center gap-1 text-[12px]"
                        >
                          <Play className="w-3 h-3" /> 运行
                        </button>
                      )}
                      <button
                        onClick={() => openLogs(t)}
                        className="h-7 px-2 rounded-md border border-[#dce4f2] text-[#475569] hover:text-[#2563eb]"
                        title="执行日志"
                      >
                        <FileText className="w-3.5 h-3.5" />
                      </button>
                      <button
                        onClick={() => openEdit(t)}
                        className="h-7 px-2 rounded-md border border-[#dce4f2] text-[#475569] hover:text-[#2563eb]"
                        title="编辑"
                      >
                        <Edit3 className="w-3.5 h-3.5" />
                      </button>
                      <button
                        onClick={() => handleDelete(t.id)}
                        className="h-7 px-2 rounded-md border border-[#dce4f2] text-[#64748b] hover:text-red-600 hover:border-red-200"
                        title="删除"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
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
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[680px] max-w-[94vw] max-h-[86vh] flex flex-col rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f0f4fa] flex items-center justify-between">
              <span className="font-semibold text-[14.5px]">
                {editingId ? '编辑任务' : taskType === 'cookie_robot' ? '新建 Cookie 机器人' : '创建 RPA 自动化任务'}
              </span>
              <button onClick={() => setModalOpen(false)} className="text-[#64748b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="flex-1 overflow-y-auto p-5 space-y-4 text-[13px]">
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">任务名称</label>
                  <input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">执行频率</label>
                  <select
                    value={frequency}
                    onChange={(e) => setFrequency(e.target.value)}
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee] bg-white"
                  >
                    <option value="once">单次执行</option>
                    <option value="daily">每天定时</option>
                    <option value="weekly">每周定时</option>
                    <option value="cron">自定义 Cron</option>
                  </select>
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">并发窗口数 (1~10)</label>
                  <input
                    type="number"
                    min={1}
                    max={10}
                    value={concurrency}
                    onChange={(e) => setConcurrency(Number(e.target.value) || 1)}
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">单窗口超时时间（秒）</label>
                  <input
                    type="number"
                    min={10}
                    max={3600}
                    value={timeoutSec}
                    onChange={(e) => setTimeoutSec(Number(e.target.value) || 120)}
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee]"
                  />
                </div>
              </div>

              {frequency === 'cron' && (
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">Cron 表达式</label>
                  <input
                    value={cronExpr}
                    onChange={(e) => setCronExpr(e.target.value)}
                    placeholder="例如：0 9 * * *"
                    className="w-full h-9 px-3 rounded-lg border border-[#d6dfee] font-mono"
                  />
                </div>
              )}

              {/* Bind Browsers */}
              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <label className="text-[12px] text-[#475569]">
                    绑定执行窗口（已选 {selectedBrowserIds.length} / {browsers.length}）
                  </label>
                  <button
                    type="button"
                    onClick={() =>
                      setSelectedBrowserIds(
                        selectedBrowserIds.length === browsers.length ? [] : browsers.map((b) => b.id)
                      )
                    }
                    className="text-[11.5px] text-[#2563eb] hover:underline"
                  >
                    {selectedBrowserIds.length === browsers.length ? '取消全选' : '全选所有窗口'}
                  </button>
                </div>
                <div className="max-h-[120px] overflow-y-auto p-2 rounded-lg border border-[#e2e8f5] bg-[#f8fafd] grid grid-cols-2 gap-1.5">
                  {browsers.map((b) => (
                    <label key={b.id} className="flex items-center gap-2 text-[12px] px-2 py-1 rounded hover:bg-white cursor-pointer">
                      <input
                        type="checkbox"
                        checked={selectedBrowserIds.includes(b.id)}
                        onChange={() => toggleBrowser(b.id)}
                        className="accent-[#2563eb]"
                      />
                      <span className="truncate">
                        #{b.seq} {b.name || '未命名'}
                      </span>
                    </label>
                  ))}
                </div>
              </div>

              {/* Steps Editor OR Cookie Robot URL List */}
              {taskType === 'cookie_robot' ? (
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">
                    Cookie 预热目标网站列表（每行一个 URL，系统将自动依次访问、拟真滚动并停留蓄积 Cookie）
                  </label>
                  <textarea
                    rows={5}
                    value={cookieUrlsText}
                    onChange={(e) => setCookieUrlsText(e.target.value)}
                    className="w-full p-3 rounded-lg border border-[#d6dfee] font-mono text-[12px]"
                  />
                </div>
              ) : (
                <div className="space-y-2">
                  <div className="flex items-center justify-between">
                    <label className="text-[12px] font-medium text-[#334155]">自动化操作步骤（顺序执行）</label>
                    <button
                      type="button"
                      onClick={() => setSteps((prev) => [...prev, { type: 'open_url', url: '', waitMs: 2500 }])}
                      className="text-[12px] text-[#2563eb] hover:underline"
                    >
                      + 添加步骤
                    </button>
                  </div>
                  {steps.map((st, idx) => (
                    <div key={idx} className="flex items-center gap-2 p-2 rounded-lg bg-[#f8fafd] border border-[#e6eef9]">
                      <span className="w-5 text-center text-[11px] text-[#94a3b8] font-mono">{idx + 1}</span>
                      <select
                        value={st.type}
                        onChange={(e) => {
                          const next = [...steps];
                          next[idx] = { type: e.target.value };
                          setSteps(next);
                        }}
                        className="h-8 px-2 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                          className="flex-1 h-8 px-2.5 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                          className="flex-1 h-8 px-2.5 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                          className="flex-1 h-8 px-2.5 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                          className="flex-1 h-8 px-2.5 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                            className="w-36 h-8 px-2 rounded border border-[#d6dfee] bg-white text-[12px]"
                          />
                          <input
                            value={st.text || ''}
                            onChange={(e) => {
                              const next = [...steps];
                              next[idx] = { ...st, text: e.target.value };
                              setSteps(next);
                            }}
                            placeholder="输入内容"
                            className="flex-1 h-8 px-2 rounded border border-[#d6dfee] bg-white text-[12px]"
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
                          className="flex-1 h-8 px-2.5 rounded border border-[#d6dfee] bg-white text-[12px] font-mono"
                        />
                      )}
                      <button type="button" onClick={() => moveStep(idx, -1)} className="p-1 text-[#64748b] hover:text-[#2563eb]">
                        <ArrowUp className="w-3.5 h-3.5" />
                      </button>
                      <button type="button" onClick={() => moveStep(idx, 1)} className="p-1 text-[#64748b] hover:text-[#2563eb]">
                        <ArrowDown className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => setSteps((prev) => prev.filter((_, i) => i !== idx))}
                        className="p-1 text-[#94a3b8] hover:text-red-500"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
            <div className="px-5 py-3 border-t border-[#f0f4fa] flex justify-end gap-2">
              <button onClick={() => setModalOpen(false)} className="h-8 px-4 rounded-lg border border-[#d6dfee] text-[12.5px]">
                取消
              </button>
              <button onClick={handleSave} className="h-8 px-4 rounded-lg bg-[#2563eb] text-white text-[12.5px] font-medium">
                保存任务
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Logs Modal */}
      {logTask && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
          <div className="w-[640px] max-w-[94vw] max-h-[80vh] flex flex-col rounded-[14px] bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f0f4fa] flex items-center justify-between">
              <span className="font-semibold text-[14px]">执行日志 — {logTask.name}</span>
              <button onClick={() => setLogTask(null)} className="text-[#64748b]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="flex-1 overflow-y-auto p-4 space-y-2 text-[12px]">
              {logs.length === 0 ? (
                <div className="py-10 text-center text-[#94a3b8]">暂无执行日志</div>
              ) : (
                logs.map((l) => (
                  <div key={l.id} className="p-2.5 rounded-lg bg-[#f8fafd] border border-[#edf2f9] flex items-start justify-between gap-3">
                    <div>
                      <span
                        className={`inline-block mr-2 px-1.5 py-0.5 rounded text-[10.5px] font-medium ${
                          l.status === 'error'
                            ? 'bg-red-50 text-red-600'
                            : l.status === 'success'
                            ? 'bg-emerald-50 text-emerald-700'
                            : 'bg-blue-50 text-blue-700'
                        }`}
                      >
                        {l.status}
                      </span>
                      <span className="text-[#1e293b]">{l.content}</span>
                    </div>
                    <span className="text-[11px] text-[#94a3b8] shrink-0">{l.createdTime}</span>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
