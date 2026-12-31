import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  Bot,
  Brain,
  Check,
  ExternalLink,
  Hand,
  History,
  Loader2,
  Play,
  Plus,
  RefreshCw,
  Save,
  Send,
  Settings2,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Square,
  Trash2,
  Wrench,
  X,
} from 'lucide-react';
import { desktopHost } from '../desktopHost';
import type {
  AgentDisplayMessage,
  AgentHostConfig,
  AgentRunEvent,
  AgentThreadSummary,
  AgentUsageSummary,
  WindowMemoryRecord,
} from '../types';

interface AiAgentDrawerProps {
  open: boolean;
  onClose: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

type DrawerPanel = 'chat' | 'settings' | 'threads' | 'memory';

interface PendingApprovalGate {
  kind: 'approval';
  gateId: string;
  toolName: string;
  args: Record<string, unknown>;
  reason: string;
  isPublish: boolean;
}

interface PendingTakeoverGate {
  kind: 'takeover';
  gateId: string;
  windowId: string;
  reason: string;
  instructions: string;
}

type PendingGate = PendingApprovalGate | PendingTakeoverGate;

export const AiAgentDrawer: React.FC<AiAgentDrawerProps> = ({ open, onClose, onNotify }) => {
  const [panel, setPanel] = useState<DrawerPanel>('chat');
  const [cfg, setCfg] = useState<AgentHostConfig | null>(null);
  const [usage, setUsage] = useState<AgentUsageSummary | null>(null);
  const [toolCount, setToolCount] = useState(39);

  // Settings form drafts for active provider
  const [editBaseUrl, setEditBaseUrl] = useState('');
  const [editModel, setEditModel] = useState('');
  const [editProtocol, setEditProtocol] = useState<'openai' | 'anthropic'>('openai');
  const [editApiKey, setEditApiKey] = useState('');
  const [savingCfg, setSavingCfg] = useState(false);

  // Opened windows & multi-window selection
  const [openedWindows, setOpenedWindows] = useState<{ id: string; seq: number }[]>([]);
  const [selectedWindowIds, setSelectedWindowIds] = useState<string[]>([]);

  // Persisted threads
  const [threads, setThreads] = useState<AgentThreadSummary[]>([]);
  const [activeThreadId, setActiveThreadId] = useState<string>('');
  const [messages, setMessages] = useState<AgentDisplayMessage[]>([]);

  // Per-window memory & SOP editor
  const [memoryWindowId, setMemoryWindowId] = useState<string>('');
  const [memoryDoc, setMemoryDoc] = useState<WindowMemoryRecord | null>(null);
  const [memPersona, setMemPersona] = useState('');
  const [memSop, setMemSop] = useState('');
  const [newFactKey, setNewFactKey] = useState('');
  const [newFactVal, setNewFactVal] = useState('');
  const [savingMem, setSavingMem] = useState(false);

  // Active streaming run state
  const [input, setInput] = useState('');
  const [running, setRunning] = useState(false);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [pendingGate, setPendingGate] = useState<PendingGate | null>(null);
  const [streamingStatus, setStreamingStatus] = useState('');

  const pollTimerRef = useRef<number | null>(null);
  const cursorRef = useRef(0);
  const scrollRef = useRef<HTMLDivElement>(null);

  const syncProviderDrafts = useCallback((nextCfg: AgentHostConfig) => {
    const active =
      nextCfg.providers.find((p) => p.id === nextCfg.activeProvider) || nextCfg.providers[0];
    if (active) {
      setEditBaseUrl(active.baseUrl || '');
      setEditModel(active.model || '');
      setEditProtocol(active.protocol === 'anthropic' ? 'anthropic' : 'openai');
      setEditApiKey('');
    }
  }, []);

  const refreshContext = useCallback(async () => {
    if (!desktopHost) return;
    try {
      const [cfgRes, toolsRes, winRes, threadsRes] = await Promise.all([
        desktopHost.agentGetConfig?.(),
        desktopHost.mcpListTools?.('full'),
        desktopHost.syncOpenedWindows?.(),
        desktopHost.agentListThreads?.(),
      ]);
      if (cfgRes) {
        setCfg(cfgRes.config);
        setUsage(cfgRes.usage);
        syncProviderDrafts(cfgRes.config);
      }
      if (toolsRes?.tools) {
        setToolCount(toolsRes.tools.length);
      }
      if (winRes) {
        const mapped = winRes.map((w) => ({ id: w.id, seq: w.seq }));
        setOpenedWindows(mapped);
        setSelectedWindowIds((prev) => {
          const valid = prev.filter((id) => mapped.some((w) => w.id === id));
          if (valid.length > 0) return valid;
          return mapped.length > 0 ? [mapped[0].id] : [];
        });
        if (!memoryWindowId && mapped.length > 0) {
          setMemoryWindowId(mapped[0].id);
        }
      }
      if (threadsRes?.threads) {
        setThreads(threadsRes.threads);
      }
    } catch {
      // Desktop host may be unavailable in pure browser preview mode
    }
  }, [memoryWindowId, syncProviderDrafts]);

  const loadWindowMemory = useCallback(async (wid: string) => {
    if (!wid || !desktopHost?.agentGetMemory) {
      setMemoryDoc(null);
      setMemPersona('');
      setMemSop('');
      return;
    }
    try {
      const mem = await desktopHost.agentGetMemory(wid);
      setMemoryDoc(mem);
      setMemPersona(mem.persona || '');
      setMemSop(mem.sopPlaybook || '');
    } catch {
      setMemoryDoc(null);
    }
  }, []);

  useEffect(() => {
    if (open) {
      void refreshContext();
    }
  }, [open, refreshContext]);

  useEffect(() => {
    if (panel === 'memory' && memoryWindowId) {
      void loadWindowMemory(memoryWindowId);
    }
  }, [panel, memoryWindowId, loadWindowMemory]);

  useEffect(() => {
    if (scrollRef.current && panel === 'chat') {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [messages, pendingGate, panel]);

  useEffect(() => {
    return () => {
      if (pollTimerRef.current !== null) {
        window.clearTimeout(pollTimerRef.current);
      }
    };
  }, []);

  if (!open) return null;

  const stopPolling = () => {
    if (pollTimerRef.current !== null) {
      window.clearTimeout(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  };

  const applyEvents = (events: AgentRunEvent[]) => {
    for (const ev of events) {
      switch (ev.type) {
        case 'thread':
          setActiveThreadId(ev.threadId);
          break;
        case 'assistant_start':
          setStreamingStatus('正在思考并生成回复...');
          setMessages((prev) => [
            ...prev,
            { id: ev.messageId, role: 'assistant', content: '' },
          ]);
          break;
        case 'text_delta':
          setMessages((prev) => {
            const idx = prev.findIndex((m) => m.id === ev.messageId);
            if (idx === -1) {
              return [...prev, { id: ev.messageId, role: 'assistant', content: ev.delta }];
            }
            const next = [...prev];
            next[idx] = { ...next[idx], content: next[idx].content + ev.delta };
            return next;
          });
          break;
        case 'assistant_end':
          setMessages((prev) => {
            if (!ev.content.trim()) {
              return prev.filter((m) => m.id !== ev.messageId);
            }
            return prev.map((m) => (m.id === ev.messageId ? { ...m, content: ev.content } : m));
          });
          break;
        case 'tool_start':
          setStreamingStatus(`正在执行工具 ${ev.toolName}...`);
          break;
        case 'tool_result':
          setMessages((prev) => [
            ...prev,
            {
              id: `t-${ev.callId}-${Date.now()}`,
              role: 'tool',
              toolName: ev.toolName,
              toolArgs: ev.args,
              content: ev.content,
              isError: ev.isError,
              imageDataUrl: ev.imageDataUrl || undefined,
            },
          ]);
          break;
        case 'approval_required':
          setStreamingStatus('等待人工审批...');
          setPendingGate({
            kind: 'approval',
            gateId: ev.gateId,
            toolName: ev.toolName,
            args: ev.args,
            reason: ev.reason,
            isPublish: ev.isPublish,
          });
          break;
        case 'takeover_required':
          setStreamingStatus('已暂停，等待人工接管...');
          setPendingGate({
            kind: 'takeover',
            gateId: ev.gateId,
            windowId: ev.windowId,
            reason: ev.reason,
            instructions: ev.instructions,
          });
          break;
        case 'gate_resolved':
          setPendingGate(null);
          setStreamingStatus('继续执行...');
          break;
        case 'error':
          setMessages((prev) => [
            ...prev,
            { id: `err-${Date.now()}`, role: 'assistant', content: ev.message, isError: true },
          ]);
          break;
        case 'done':
          setActiveThreadId(ev.threadId);
          break;
      }
    }
  };

  const schedulePoll = (runId: string) => {
    stopPolling();
    pollTimerRef.current = window.setTimeout(async () => {
      try {
        if (!desktopHost?.agentPollRun) return;
        const res = await desktopHost.agentPollRun(runId, cursorRef.current);
        cursorRef.current = res.cursor;
        if (res.events && res.events.length > 0) {
          applyEvents(res.events);
        }
        if (res.done) {
          setRunning(false);
          setActiveRunId(null);
          setPendingGate(null);
          setStreamingStatus('');
          void refreshContext();
        } else {
          schedulePoll(runId);
        }
      } catch (err) {
        setRunning(false);
        setActiveRunId(null);
        setPendingGate(null);
        setStreamingStatus('');
        onNotify(`轮询 AI 执行状态失败: ${String((err as Error).message || err)}`, 'error');
      }
    }, 90);
  };

  const handleSend = async (promptOverride?: string) => {
    const prompt = (promptOverride ?? input).trim();
    if (!prompt || running) return;
    if (!desktopHost?.agentStartTurn) {
      onNotify('内置 AI 助手需在智纹浏览器桌面客户端中运行', 'error');
      return;
    }

    setPanel('chat');
    setInput('');
    setRunning(true);
    setPendingGate(null);
    setStreamingStatus('正在连接模型...');
    cursorRef.current = 0;

    setMessages((prev) => [
      ...prev,
      { id: `u-${Date.now()}`, role: 'user', content: prompt },
    ]);

    try {
      const started = await desktopHost.agentStartTurn({
        prompt,
        threadId: activeThreadId || undefined,
        windowIds: selectedWindowIds,
      });
      setActiveRunId(started.runId);
      setActiveThreadId(started.threadId);
      schedulePoll(started.runId);
    } catch (err) {
      setRunning(false);
      setStreamingStatus('');
      const msg = String((err as Error).message || err);
      onNotify(msg, 'error');
      if (msg.includes('API Key') || msg.includes('接口地址') || msg.includes('模型名称')) {
        setPanel('settings');
      }
    }
  };

  const handleStop = async () => {
    stopPolling();
    if (activeRunId && desktopHost?.agentStopRun) {
      try {
        await desktopHost.agentStopRun(activeRunId);
      } catch {
        // ignore stop errors
      }
    }
    setRunning(false);
    setActiveRunId(null);
    setPendingGate(null);
    setStreamingStatus('');
  };

  const handleRespondGate = async (approved: boolean, note = '') => {
    if (!activeRunId || !pendingGate || !desktopHost?.agentRespondGate) return;
    const gateId = pendingGate.gateId;
    setPendingGate(null);
    try {
      await desktopHost.agentRespondGate({ runId: activeRunId, gateId, approved, note });
    } catch (err) {
      onNotify(`提交审批结果失败: ${String((err as Error).message || err)}`, 'error');
    }
  };

  const handleNewThread = async () => {
    await handleStop();
    setActiveThreadId('');
    setMessages([]);
    setPanel('chat');
  };

  const handleLoadThread = async (tid: string) => {
    await handleStop();
    if (!desktopHost?.agentGetThread) return;
    try {
      const detail = await desktopHost.agentGetThread(tid);
      setActiveThreadId(detail.id);
      setMessages(detail.displayMessages || []);
      if (detail.windowIds?.length) {
        const alive = detail.windowIds.filter((id) => openedWindows.some((w) => w.id === id));
        if (alive.length > 0) setSelectedWindowIds(alive);
      }
      setPanel('chat');
    } catch (err) {
      onNotify(`加载对话失败: ${String((err as Error).message || err)}`, 'error');
    }
  };

  const handleDeleteThread = async (tid: string) => {
    if (!desktopHost?.agentDeleteThread) return;
    try {
      await desktopHost.agentDeleteThread(tid);
      if (tid === activeThreadId) {
        setActiveThreadId('');
        setMessages([]);
      }
      void refreshContext();
    } catch (err) {
      onNotify(`删除对话失败: ${String((err as Error).message || err)}`, 'error');
    }
  };

  const handleSaveConfig = async (patch: Record<string, unknown>, quiet = false) => {
    if (!desktopHost?.agentSaveConfig) return;
    setSavingCfg(true);
    try {
      const res = await desktopHost.agentSaveConfig(patch);
      setCfg(res.config);
      setUsage(res.usage);
      syncProviderDrafts(res.config);
      if (!quiet) onNotify('AI 助手配置已保存到本机加密目录', 'success');
    } catch (err) {
      onNotify(`保存配置失败: ${String((err as Error).message || err)}`, 'error');
    } finally {
      setSavingCfg(false);
    }
  };

  const handleSaveMemory = async () => {
    if (!memoryWindowId || !desktopHost?.agentSaveMemory) return;
    setSavingMem(true);
    try {
      const updated = await desktopHost.agentSaveMemory({
        windowId: memoryWindowId,
        persona: memPersona,
        sopPlaybook: memSop,
        key: newFactKey.trim() || undefined,
        value: newFactKey.trim() ? newFactVal.trim() : undefined,
      });
      setMemoryDoc(updated);
      setNewFactKey('');
      setNewFactVal('');
      onNotify('窗口独立记忆与 SOP 已保存', 'success');
    } catch (err) {
      onNotify(`保存记忆失败: ${String((err as Error).message || err)}`, 'error');
    } finally {
      setSavingMem(false);
    }
  };

  const handleDeleteFact = async (key: string) => {
    if (!memoryWindowId || !desktopHost?.agentSaveMemory) return;
    try {
      const updated = await desktopHost.agentSaveMemory({
        windowId: memoryWindowId,
        deleteKey: key,
      });
      setMemoryDoc(updated);
    } catch (err) {
      onNotify(`删除要点失败: ${String((err as Error).message || err)}`, 'error');
    }
  };

  const handleClearMemory = async () => {
    if (!memoryWindowId || !desktopHost?.agentClearMemory) return;
    try {
      await desktopHost.agentClearMemory(memoryWindowId);
      setMemoryDoc(null);
      setMemPersona('');
      setMemSop('');
      onNotify('已清空该窗口记忆', 'info');
    } catch (err) {
      onNotify(`清空失败: ${String((err as Error).message || err)}`, 'error');
    }
  };

  const toggleWindowSelection = (wid: string) => {
    setSelectedWindowIds((prev) =>
      prev.includes(wid) ? prev.filter((x) => x !== wid) : [...prev, wid],
    );
  };

  const activeProviderObj = cfg?.providers.find((p) => p.id === cfg.activeProvider);

  return (
    <aside className="fixed top-[46px] right-0 bottom-0 w-[456px] z-40 flex flex-col bg-canvas border-l border-black/[0.08] shadow-popover">
      {/* Header */}
      <div className="px-4 py-3 flex items-center justify-between border-b border-black/[0.06] bg-parchment/90">
        <div className="flex items-center gap-2 min-w-0">
          <div className="w-7 h-7 rounded-md bg-primary-soft text-primary flex items-center justify-center shrink-0">
            <Sparkles className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <div className="text-caption font-semibold text-ink truncate">
              AI 控窗助手（Rust Side Agent）
            </div>
            <div className="text-micro text-ink-60 truncate">
              {toolCount} 个 MCP 工具 · {activeProviderObj?.label || '未配置'}
              {activeProviderObj?.protocol === 'anthropic' ? ' (Claude)' : ''}
              {cfg?.draftOnly ? ' · 草稿锁' : ''}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => void handleNewThread()}
            title="新建对话"
            className="w-7 h-7 flex items-center justify-center rounded-sm text-ink-60 hover:text-ink hover:bg-black/[0.05]"
          >
            <Plus className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setPanel(panel === 'threads' ? 'chat' : 'threads')}
            title="历史对话"
            className={`w-7 h-7 flex items-center justify-center rounded-sm ${
              panel === 'threads' ? 'bg-primary-soft text-primary' : 'text-ink-60 hover:text-ink hover:bg-black/[0.05]'
            }`}
          >
            <History className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => {
              const targetWid = selectedWindowIds[0] || openedWindows[0]?.id || '';
              if (targetWid) setMemoryWindowId(targetWid);
              setPanel(panel === 'memory' ? 'chat' : 'memory');
            }}
            title="窗口独立记忆与 SOP"
            className={`w-7 h-7 flex items-center justify-center rounded-sm ${
              panel === 'memory' ? 'bg-primary-soft text-primary' : 'text-ink-60 hover:text-ink hover:bg-black/[0.05]'
            }`}
          >
            <Brain className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setPanel(panel === 'settings' ? 'chat' : 'settings')}
            title="模型与安全设置"
            className={`w-7 h-7 flex items-center justify-center rounded-sm ${
              panel === 'settings' ? 'bg-primary-soft text-primary' : 'text-ink-60 hover:text-ink hover:bg-black/[0.05]'
            }`}
          >
            <Settings2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => void refreshContext()}
            title="刷新运行窗口"
            className="w-7 h-7 flex items-center justify-center rounded-sm text-ink-60 hover:text-ink hover:bg-black/[0.05]"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={onClose}
            title="关闭侧边栏"
            className="w-7 h-7 flex items-center justify-center rounded-sm text-ink-60 hover:text-ink hover:bg-black/[0.05]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Multi-Window Context & Draft-Only Safety Bar */}
      <div className="px-4 py-2 flex items-center justify-between gap-2 border-b border-black/[0.05] bg-parchment/50 text-micro">
        <div className="flex items-center gap-1.5 flex-wrap min-w-0 flex-1">
          <span className="text-ink-60 shrink-0">目标窗口：</span>
          {openedWindows.length === 0 ? (
            <span className="text-ink-40">无运行中窗口（AI 可自动查询启动）</span>
          ) : (
            openedWindows.slice(0, 6).map((w) => {
              const active = selectedWindowIds.includes(w.id);
              return (
                <button
                  key={w.id}
                  type="button"
                  onClick={() => toggleWindowSelection(w.id)}
                  className={`px-2 py-0.5 rounded-xs border transition-colors ${
                    active
                      ? 'bg-primary-soft border-primary/35 text-primary font-medium'
                      : 'bg-canvas border-black/[0.08] text-ink-60 hover:text-ink'
                  }`}
                >
                  #{w.seq}
                </button>
              );
            })
          )}
        </div>
        {cfg && (
          <button
            type="button"
            onClick={() => void handleSaveConfig({ draftOnly: !cfg.draftOnly }, true)}
            title="开启后物理拦截发布、提交、支付、删除类不可逆点击"
            className={`px-2 py-0.5 rounded-xs border inline-flex items-center gap-1 shrink-0 ${
              cfg.draftOnly
                ? 'bg-success-soft/80 border-success/35 text-success-dark font-medium'
                : 'bg-canvas border-black/[0.08] text-ink-60 hover:text-ink'
            }`}
          >
            <ShieldCheck className="w-3 h-3" />
            <span>{cfg.draftOnly ? '草稿锁开' : '草稿锁关'}</span>
          </button>
        )}
      </div>

      {/* Panel: Settings */}
      {panel === 'settings' && cfg && (
        <div className="flex-1 overflow-y-auto px-4 py-3 space-y-3 text-fine">
          <div className="flex items-center justify-between">
            <div className="font-semibold text-ink">模型服务商与双协议配置</div>
            {usage && (
              <span className="text-micro text-ink-60 font-mono">
                今日 {usage.today.totalTokens.toLocaleString()} tok · 30天 {usage.total30d.toLocaleString()}
              </span>
            )}
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div>
              <label className="block text-micro text-ink-60 mb-1">服务商预设</label>
              <select
                value={cfg.activeProvider}
                onChange={(e) => {
                  const nextId = e.target.value;
                  void handleSaveConfig({ activeProvider: nextId }, true);
                }}
                className="field !h-8 w-full"
              >
                {cfg.providers.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label} {p.hasApiKey ? '✓' : ''}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-micro text-ink-60 mb-1">接口协议</label>
              <select
                value={editProtocol}
                onChange={(e) => setEditProtocol(e.target.value as 'openai' | 'anthropic')}
                className="field !h-8 w-full"
              >
                <option value="openai">OpenAI 兼容 (SSE)</option>
                <option value="anthropic">Anthropic 原生 (Claude SSE)</option>
              </select>
            </div>
          </div>

          <div>
            <label className="block text-micro text-ink-60 mb-1">模型名称</label>
            <input
              value={editModel}
              onChange={(e) => setEditModel(e.target.value)}
              placeholder="deepseek-chat / gpt-4o-mini / claude-sonnet-4-20250514"
              className="field !h-8 w-full font-mono"
            />
          </div>

          <div>
            <label className="block text-micro text-ink-60 mb-1">Base URL</label>
            <input
              value={editBaseUrl}
              onChange={(e) => setEditBaseUrl(e.target.value)}
              placeholder="https://api.deepseek.com/v1 或 https://api.anthropic.com"
              className="field !h-8 w-full font-mono"
            />
          </div>

          <div>
            <label className="block text-micro text-ink-60 mb-1">
              API Key（本机 0600 加密目录保存，留空保持现有密钥）
            </label>
            <input
              type="password"
              value={editApiKey}
              onChange={(e) => setEditApiKey(e.target.value)}
              placeholder={
                activeProviderObj?.hasApiKey
                  ? `已保存 (${activeProviderObj.apiKeyHint})，重新输入可覆盖`
                  : cfg.activeProvider === 'ollama'
                    ? '本地 Ollama 可留空'
                    : 'sk-... / sk-ant-...'
              }
              className="field !h-8 w-full font-mono"
            />
          </div>

          <div className="pt-2 border-t border-black/[0.06] space-y-2">
            <div className="font-semibold text-ink">控窗安全与自动化策略</div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label className="block text-micro text-ink-60 mb-1">输入拟人策略</label>
                <select
                  value={cfg.inputMode}
                  onChange={(e) => void handleSaveConfig({ inputMode: e.target.value }, true)}
                  className="field !h-8 w-full"
                >
                  <option value="auto">智能自适应（社媒/支付自动拟人）</option>
                  <option value="human">全局拟人生物轨迹</option>
                  <option value="fast">全局极速直达</option>
                </select>
              </div>
              <div>
                <label className="block text-micro text-ink-60 mb-1">单轮最大工具步数</label>
                <input
                  type="number"
                  min={4}
                  max={32}
                  value={cfg.maxToolRounds}
                  onChange={(e) =>
                    void handleSaveConfig({ maxToolRounds: Number(e.target.value) || 16 }, true)
                  }
                  className="field !h-8 w-full font-mono"
                />
              </div>
            </div>
            <label className="flex items-center gap-2 text-ink-80 cursor-pointer">
              <input
                type="checkbox"
                checked={cfg.requireApproval}
                onChange={(e) => void handleSaveConfig({ requireApproval: e.target.checked }, true)}
              />
              <span>高敏操作与发布/支付/提交按钮需人工审批</span>
            </label>
            <label className="flex items-center gap-2 text-ink-80 cursor-pointer">
              <input
                type="checkbox"
                checked={cfg.draftOnly}
                onChange={(e) => void handleSaveConfig({ draftOnly: e.target.checked }, true)}
              />
              <span>草稿保护锁（物理拦截发布/提交/下单点击，允许保存草稿）</span>
            </label>
            <label className="flex items-center gap-2 text-ink-80 cursor-pointer">
              <input
                type="checkbox"
                checked={cfg.autoDistillSop}
                onChange={(e) => void handleSaveConfig({ autoDistillSop: e.target.checked }, true)}
              />
              <span>任务成功后后台自动提炼该窗口可复用 SOP</span>
            </label>
          </div>

          <div className="flex items-center justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={() => setPanel('chat')}
              className="btn btn-pearl !h-8 !px-3"
            >
              返回对话
            </button>
            <button
              type="button"
              disabled={savingCfg}
              onClick={() =>
                void handleSaveConfig({
                  activeProvider: cfg.activeProvider,
                  protocol: editProtocol,
                  baseUrl: editBaseUrl,
                  model: editModel,
                  apiKey: editApiKey || undefined,
                })
              }
              className="btn btn-primary !h-8 !px-3"
            >
              <Save className="w-3.5 h-3.5" />
              {savingCfg ? '保存中...' : '保存服务商配置'}
            </button>
          </div>
        </div>
      )}

      {/* Panel: Persisted Threads */}
      {panel === 'threads' && (
        <div className="flex-1 overflow-y-auto px-4 py-3 space-y-2 text-fine">
          <div className="flex items-center justify-between mb-1">
            <span className="font-semibold text-ink">本机持久化对话历史（{threads.length}）</span>
            <button
              type="button"
              onClick={() => void handleNewThread()}
              className="btn btn-primary !h-7 !px-2.5 !text-micro"
            >
              <Plus className="w-3 h-3" /> 新建对话
            </button>
          </div>
          {threads.length === 0 ? (
            <div className="py-10 text-center text-ink-50">暂无保存的对话记录</div>
          ) : (
            threads.map((t) => (
              <div
                key={t.id}
                className={`p-2.5 rounded-sm border flex items-center justify-between gap-2 ${
                  t.id === activeThreadId
                    ? 'border-primary/40 bg-primary-soft/50'
                    : 'border-black/[0.06] bg-parchment/60 hover:bg-parchment'
                }`}
              >
                <button
                  type="button"
                  onClick={() => void handleLoadThread(t.id)}
                  className="text-left min-w-0 flex-1"
                >
                  <div className="font-medium text-ink truncate">{t.title}</div>
                  <div className="text-micro text-ink-60">
                    {t.messageCount} 条消息 · {t.totalTokens.toLocaleString()} tokens
                  </div>
                </button>
                <button
                  type="button"
                  onClick={() => void handleDeleteThread(t.id)}
                  title="删除对话"
                  className="w-7 h-7 flex items-center justify-center rounded-sm text-ink-50 hover:text-danger hover:bg-danger-soft/50 shrink-0"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>
            ))
          )}
        </div>
      )}

      {/* Panel: Per-Window Memory & SOP */}
      {panel === 'memory' && (
        <div className="flex-1 overflow-y-auto px-4 py-3 space-y-3 text-fine">
          <div className="flex items-center justify-between gap-2">
            <div className="font-semibold text-ink">单窗口独立记忆与 SOP</div>
            {memoryWindowId && (
              <button
                type="button"
                onClick={() => void handleClearMemory()}
                className="text-micro text-danger hover:underline"
              >
                清空当前窗口记忆
              </button>
            )}
          </div>
          <div>
            <label className="block text-micro text-ink-60 mb-1">选择运行中窗口</label>
            <select
              value={memoryWindowId}
              onChange={(e) => setMemoryWindowId(e.target.value)}
              className="field !h-8 w-full"
            >
              <option value="">请选择窗口</option>
              {openedWindows.map((w) => (
                <option key={w.id} value={w.id}>
                  窗口 #{w.seq} ({w.id.slice(0, 10)})
                </option>
              ))}
            </select>
          </div>
          {memoryWindowId ? (
            <>
              <div>
                <label className="block text-micro text-ink-60 mb-1">
                  账号人设与定位（Persona，每次对话自动注入）
                </label>
                <textarea
                  rows={3}
                  value={memPersona}
                  onChange={(e) => setMemPersona(e.target.value)}
                  placeholder="例如：美区科技产品测评号，英文口语化风格，禁止带外链与敏感词"
                  className="field w-full !py-2"
                />
              </div>
              <div>
                <label className="block text-micro text-ink-60 mb-1">
                  标准操作流程（SOP Playbook，任务成功后也会自动提炼更新）
                </label>
                <textarea
                  rows={5}
                  value={memSop}
                  onChange={(e) => setMemSop(e.target.value)}
                  placeholder="常用入口：...\n标准步骤：1. ... -> 2. ...\n元素与注意：..."
                  className="field w-full !py-2 font-mono !text-micro"
                />
              </div>
              <div className="space-y-1.5">
                <div className="text-micro text-ink-60">结构化记忆要点（Facts）</div>
                {memoryDoc && Object.entries(memoryDoc.facts || {}).length > 0 && (
                  <div className="space-y-1">
                    {Object.entries(memoryDoc.facts).map(([k, v]) => (
                      <div
                        key={k}
                        className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xs bg-parchment border border-black/[0.05] text-micro"
                      >
                        <span className="truncate">
                          <strong className="text-ink">{k}：</strong>
                          <span className="text-ink-80">{v}</span>
                        </span>
                        <button
                          type="button"
                          onClick={() => void handleDeleteFact(k)}
                          className="text-ink-40 hover:text-danger shrink-0"
                        >
                          <X className="w-3 h-3" />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
                <div className="grid grid-cols-5 gap-1.5">
                  <input
                    value={newFactKey}
                    onChange={(e) => setNewFactKey(e.target.value)}
                    placeholder="键（如 常用标签）"
                    className="field !h-8 col-span-2"
                  />
                  <input
                    value={newFactVal}
                    onChange={(e) => setNewFactVal(e.target.value)}
                    placeholder="值（如 #ai #saas）"
                    className="field !h-8 col-span-3"
                  />
                </div>
              </div>
              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  onClick={() => setPanel('chat')}
                  className="btn btn-pearl !h-8 !px-3"
                >
                  返回
                </button>
                <button
                  type="button"
                  disabled={savingMem}
                  onClick={() => void handleSaveMemory()}
                  className="btn btn-primary !h-8 !px-3"
                >
                  <Save className="w-3.5 h-3.5" />
                  {savingMem ? '保存中...' : '保存窗口记忆'}
                </button>
              </div>
            </>
          ) : (
            <div className="py-8 text-center text-ink-50">请先打开至少一个指纹浏览器窗口</div>
          )}
        </div>
      )}

      {/* Panel: Main Streaming Chat */}
      {panel === 'chat' && (
        <>
          <div ref={scrollRef} className="flex-1 overflow-y-auto px-4 py-3 space-y-3 text-caption">
            {messages.length === 0 && (
              <div className="py-6 space-y-3 text-center">
                <div className="w-10 h-10 mx-auto rounded-full bg-primary-soft text-primary flex items-center justify-center">
                  <Bot className="w-5 h-5" />
                </div>
                <div className="text-caption font-semibold text-ink">
                  自然语言操控隔离指纹窗口（流式 + 双协议）
                </div>
                <p className="text-fine text-ink-60 px-3">
                  支持 Shadow DOM/iframe 穿透、@1 持久引用、隐藏上传框直传、语义发布审批、人工接管暂停续跑与单窗口 SOP 自动沉淀。
                </p>
                <div className="space-y-1.5 pt-2 text-left">
                  {[
                    '列出当前运行窗口，对绑定窗口抓取快照并汇报可交互元素与当前状态',
                    '新建一个 Stealth 高隐匿 Windows 窗口并打开 https://bot.sannysoft.com',
                    '在当前窗口自动填充托管登录凭据；若出现验证码或扫码请暂停让我接管',
                  ].map((sample) => (
                    <button
                      key={sample}
                      type="button"
                      onClick={() => void handleSend(sample)}
                      className="w-full flex items-center gap-2 px-3 py-2 rounded-sm border border-black/[0.07] bg-parchment/70 hover:bg-parchment text-fine text-ink-80 text-left"
                    >
                      <Play className="w-3 h-3 text-primary shrink-0" />
                      <span className="truncate">{sample}</span>
                    </button>
                  ))}
                </div>
              </div>
            )}

            {messages.map((m) => {
              if (m.role === 'user') {
                return (
                  <div key={m.id} className="flex justify-end">
                    <div className="max-w-[85%] px-3 py-2 rounded-md bg-primary text-white text-fine whitespace-pre-wrap">
                      {m.content}
                    </div>
                  </div>
                );
              }
              if (m.role === 'tool') {
                return (
                  <div
                    key={m.id}
                    className={`rounded-md border px-3 py-2 text-micro space-y-1.5 ${
                      m.isError
                        ? 'border-danger/25 bg-danger-soft/50 text-danger'
                        : 'border-black/[0.07] bg-parchment/80 text-ink-80'
                    }`}
                  >
                    <div className="flex items-center gap-1.5 font-mono font-semibold text-ink">
                      <Wrench className="w-3 h-3 text-primary" />
                      <span>{m.toolName}</span>
                    </div>
                    {m.toolArgs && Object.keys(m.toolArgs).length > 0 && (
                      <div className="font-mono text-ink-60 truncate">
                        参数：{JSON.stringify(m.toolArgs)}
                      </div>
                    )}
                    <pre className="max-h-36 overflow-auto whitespace-pre-wrap break-all font-mono text-[11px] bg-canvas/70 p-1.5 rounded-xs border border-black/[0.04]">
                      {m.content}
                    </pre>
                    {m.imageDataUrl && (
                      <img
                        src={m.imageDataUrl}
                        alt="页面截图"
                        className="w-full rounded-xs border border-black/[0.08]"
                      />
                    )}
                  </div>
                );
              }
              return (
                <div key={m.id} className="flex justify-start">
                  <div
                    className={`max-w-[92%] px-3 py-2 rounded-md text-fine whitespace-pre-wrap ${
                      m.isError
                        ? 'bg-danger-soft/70 text-danger border border-danger/25'
                        : 'bg-parchment text-ink border border-black/[0.05]'
                    }`}
                  >
                    {m.content || '...'}
                  </div>
                </div>
              );
            })}

            {/* Semantic Approval Gate Card */}
            {pendingGate?.kind === 'approval' && (
              <div
                className={`rounded-md border p-3 space-y-2 text-fine ${
                  pendingGate.isPublish
                    ? 'border-danger/40 bg-danger-soft/60'
                    : 'border-warning/40 bg-warning-soft/80'
                }`}
              >
                <div className="flex items-center gap-1.5 font-semibold text-ink">
                  <ShieldAlert
                    className={`w-4 h-4 shrink-0 ${
                      pendingGate.isPublish ? 'text-danger' : 'text-warning-dark'
                    }`}
                  />
                  <span>
                    {pendingGate.isPublish ? '高危发布/提交操作审批' : '敏感操作审批'}：
                    {pendingGate.toolName}
                  </span>
                </div>
                {pendingGate.reason && (
                  <div className="text-micro text-ink-80">{pendingGate.reason}</div>
                )}
                <pre className="max-h-28 overflow-auto font-mono text-[11px] bg-canvas/85 p-2 rounded-xs border border-black/[0.06] text-ink-80">
                  {JSON.stringify(pendingGate.args, null, 2)}
                </pre>
                <div className="flex items-center justify-end gap-2">
                  <button
                    type="button"
                    onClick={() => void handleRespondGate(false, '用户拒绝了本次操作')}
                    className="btn btn-pearl !h-7 !px-3 !text-micro"
                  >
                    拒绝
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleRespondGate(true)}
                    className="btn btn-primary !h-7 !px-3 !text-micro"
                  >
                    <Check className="w-3.5 h-3.5" />
                    批准执行
                  </button>
                </div>
              </div>
            )}

            {/* Human Takeover Gate Card */}
            {pendingGate?.kind === 'takeover' && (
              <div className="rounded-md border border-primary/40 bg-primary-soft/60 p-3 space-y-2 text-fine">
                <div className="flex items-center gap-1.5 font-semibold text-primary">
                  <Hand className="w-4 h-4 shrink-0" />
                  <span>需要人工接管：{pendingGate.reason}</span>
                </div>
                <p className="text-micro text-ink-80 whitespace-pre-wrap">
                  {pendingGate.instructions}
                </p>
                <div className="flex items-center justify-between gap-2 pt-1">
                  {pendingGate.windowId ? (
                    <button
                      type="button"
                      onClick={() => void desktopHost?.bringToFront?.(pendingGate.windowId)}
                      className="btn btn-pearl !h-7 !px-2.5 !text-micro"
                    >
                      <ExternalLink className="w-3 h-3" /> 置顶该窗口
                    </button>
                  ) : (
                    <span />
                  )}
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void handleRespondGate(false, '用户取消了人工接管')}
                      className="btn btn-pearl !h-7 !px-2.5 !text-micro"
                    >
                      取消任务
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleRespondGate(true, '人工验证/登录已完成')}
                      className="btn btn-primary !h-7 !px-3 !text-micro"
                    >
                      <Check className="w-3.5 h-3.5" /> 我已完成，交还 AI 继续
                    </button>
                  </div>
                </div>
              </div>
            )}

            {running && !pendingGate && (
              <div className="flex items-center gap-2 text-fine text-ink-60 px-1">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-primary" />
                <span>{streamingStatus || 'AI 正在思考并调用浏览器工具...'}</span>
              </div>
            )}
          </div>

          {/* Composer */}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleSend();
            }}
            className="p-3 border-t border-black/[0.06] bg-parchment/80 flex items-end gap-2"
          >
            <textarea
              rows={2}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
              placeholder="输入指令（Enter 发送，Shift+Enter 换行）"
              className="field flex-1 resize-none !py-2"
            />
            {running ? (
              <button
                type="button"
                onClick={() => void handleStop()}
                className="btn btn-pearl !h-9 !px-3 text-danger shrink-0"
                title="停止执行"
              >
                <Square className="w-3.5 h-3.5" />
              </button>
            ) : (
              <button
                type="submit"
                disabled={!input.trim()}
                className="btn btn-primary !h-9 !px-3 shrink-0"
                title="发送"
              >
                <Send className="w-3.5 h-3.5" />
              </button>
            )}
          </form>
        </>
      )}
    </aside>
  );
};
