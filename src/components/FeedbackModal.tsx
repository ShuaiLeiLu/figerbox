import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  Bug,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Clock,
  ExternalLink,
  ImagePlus,
  Lightbulb,
  Loader2,
  MessageSquarePlus,
  RefreshCw,
  RotateCcw,
  Send,
  X,
} from 'lucide-react';
import { api, getFeedbackAttachmentUrl } from '../api';
import { EmptyState, Field, Modal, Pagination, SearchBox, Segment, Switch } from './ui';
import type {
  AppMeta,
  FeedbackAttachment,
  FeedbackConfig,
  FeedbackEnvInfo,
  FeedbackRecord,
  KernelStatus,
  NavTab,
  UserAccount,
} from '../types';

interface FeedbackModalProps {
  open: boolean;
  user: UserAccount;
  kernel: KernelStatus | null;
  activeTab: NavTab;
  appMeta: AppMeta | null;
  refreshSignal: number;
  onClose: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const MODULE_OPTIONS: { value: string; label: string }[] = [
  { value: 'browser', label: '浏览器窗口' },
  { value: 'fingerprint', label: '指纹配置' },
  { value: 'proxy', label: '代理 IP' },
  { value: 'synchronizer', label: '同步器' },
  { value: 'rpa', label: 'RPA 自动化' },
  { value: 'extensions', label: '扩展中心' },
  { value: 'team', label: '团队与权限' },
  { value: 'settings', label: '系统设置' },
  { value: 'other', label: '其他' },
];

const SEVERITY_OPTIONS: { value: 'normal' | 'major' | 'blocker'; label: string }[] = [
  { value: 'normal', label: '一般' },
  { value: 'major', label: '影响使用' },
  { value: 'blocker', label: '阻塞/崩溃' },
];

const TAB_TO_MODULE: Partial<Record<NavTab, string>> = {
  browsers: 'browser',
  proxies: 'proxy',
  synchronizer: 'synchronizer',
  rpa: 'rpa',
  extensions: 'extensions',
  employees: 'team',
  settings: 'settings',
};

function moduleLabel(val: string): string {
  return MODULE_OPTIONS.find((m) => m.value === val)?.label || '其他';
}

function severityLabel(val: string): string {
  return SEVERITY_OPTIONS.find((s) => s.value === val)?.label || '一般';
}

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

function openExternalSafe(url: string) {
  if (!url) return;
  if (window.bitElectron?.openExternal) {
    window.bitElectron.openExternal(url).catch(() => {});
  } else {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

function fileToDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ''));
    reader.onerror = () => reject(new Error('读取图片文件失败'));
    reader.readAsDataURL(file);
  });
}

export const FeedbackModal: React.FC<FeedbackModalProps> = ({
  open,
  user,
  kernel,
  activeTab,
  appMeta,
  refreshSignal,
  onClose,
  onNotify,
}) => {
  const isAdmin = user.userType <= 2 || user.permissions.includes('setting:manage');

  const [view, setView] = useState<'submit' | 'history'>('submit');
  const [fbConfig, setFbConfig] = useState<FeedbackConfig | null>(null);

  // Submit form state
  const [kind, setKind] = useState<'feature' | 'bug'>('feature');
  const [module, setModule] = useState<string>(TAB_TO_MODULE[activeTab] || 'browser');
  const [severity, setSeverity] = useState<'normal' | 'major' | 'blocker'>('normal');
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [contact, setContact] = useState('');
  const [includeEnv, setIncludeEnv] = useState(true);
  const [envExpanded, setEnvExpanded] = useState(false);
  const [attachments, setAttachments] = useState<FeedbackAttachment[]>([]);
  const [uploading, setUploading] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // History list state
  const [records, setRecords] = useState<FeedbackRecord[]>([]);
  const [totalNum, setTotalNum] = useState(0);
  const [page, setPage] = useState(0);
  const [pageSize, setPageSize] = useState(10);
  const [filterKind, setFilterKind] = useState<'all' | 'feature' | 'bug'>('all');
  const [onlyMine, setOnlyMine] = useState(false);
  const [keyword, setKeyword] = useState('');
  const [loadingList, setLoadingList] = useState(false);
  const [retryingId, setRetryingId] = useState('');
  const [syncingStates, setSyncingStates] = useState(false);
  const [lightboxUrl, setLightboxUrl] = useState('');

  const buildEnvInfo = useCallback((): FeedbackEnvInfo => {
    const kVer = kernel?.ready
      ? kernel.version || kernel.installedVersions?.[0] || '已就绪'
      : '未配置';
    return {
      appVersion: appMeta?.version || '1.0.0',
      platform: appMeta?.platform || navigator.platform || '',
      arch: appMeta?.arch || '',
      osRelease: appMeta?.osRelease || '',
      kernelVersion: kVer,
      activeTab,
    };
  }, [activeTab, appMeta, kernel]);

  const loadConfig = useCallback(async () => {
    try {
      const cfg = await api.getFeedbackConfig();
      setFbConfig(cfg);
    } catch {
      // ignore transient config errors
    }
  }, []);

  const loadHistory = useCallback(async () => {
    setLoadingList(true);
    try {
      const res = await api.listFeedbacks({
        page,
        pageSize,
        onlyMine: isAdmin ? onlyMine : true,
        kind: filterKind === 'all' ? '' : filterKind,
        keyword: keyword.trim(),
      });
      setRecords(res.list || []);
      setTotalNum(res.totalNum || 0);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoadingList(false);
    }
  }, [filterKind, isAdmin, keyword, onNotify, onlyMine, page, pageSize]);

  useEffect(() => {
    if (!open) return;
    setModule(TAB_TO_MODULE[activeTab] || 'browser');
    loadConfig();
    if (!contact) {
      api
        .getSecurity()
        .then((sec) => {
          if (sec.email) setContact((prev) => prev || sec.email);
        })
        .catch(() => {});
    }
  }, [open, activeTab, loadConfig]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!open || view !== 'history') return;
    loadHistory();
  }, [open, view, loadHistory, refreshSignal]);

  const maxAttachments = fbConfig?.maxAttachments ?? 4;
  const maxBytes = fbConfig?.maxImageSizeBytes ?? 5 * 1024 * 1024;

  const handleUploadFiles = async (files: FileList | File[]) => {
    const fileArr = Array.from(files).filter((f) => f.type.startsWith('image/'));
    if (fileArr.length === 0) {
      onNotify('仅支持上传 PNG、JPG、GIF、WebP 图片截图', 'error');
      return;
    }
    const remaining = maxAttachments - attachments.length;
    if (remaining <= 0) {
      onNotify(`单条反馈最多附带 ${maxAttachments} 张截图`, 'error');
      return;
    }
    const batch = fileArr.slice(0, remaining);
    setUploading(true);
    try {
      const uploaded: FeedbackAttachment[] = [];
      for (const file of batch) {
        if (file.size > maxBytes) {
          onNotify(`图片 ${file.name} 超过 ${formatBytes(maxBytes)} 上限，已跳过`, 'error');
          continue;
        }
        const dataUrl = await fileToDataUrl(file);
        const res = await api.uploadFeedbackImage(file.name || 'screenshot.png', dataUrl);
        uploaded.push(res.attachment);
      }
      if (uploaded.length > 0) {
        setAttachments((prev) => [...prev, ...uploaded]);
        onNotify(`已上传 ${uploaded.length} 张截图`, 'success');
      }
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setUploading(false);
    }
  };

  const handlePaste = (e: React.ClipboardEvent) => {
    if (view !== 'submit') return;
    const items = e.clipboardData?.items;
    if (!items) return;
    const imgs: File[] = [];
    for (let i = 0; i < items.length; i += 1) {
      if (items[i].type.startsWith('image/')) {
        const f = items[i].getAsFile();
        if (f) imgs.push(f);
      }
    }
    if (imgs.length > 0) {
      e.preventDefault();
      handleUploadFiles(imgs);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (title.trim().length < 2) {
      onNotify('请填写至少 2 个字的标题', 'error');
      return;
    }
    if (description.trim().length < 4) {
      onNotify('请填写至少 4 个字的详细描述', 'error');
      return;
    }
    setSubmitting(true);
    try {
      const res = await api.submitFeedback({
        kind,
        module,
        severity: kind === 'bug' ? severity : 'normal',
        title: title.trim(),
        description: description.trim(),
        contact: contact.trim(),
        includeEnv,
        env: includeEnv ? buildEnvInfo() : undefined,
        attachmentIds: attachments.map((a) => a.id),
      });
      const fb = res.feedback;
      if (res.duplicated) {
        onNotify('5 分钟内已提交过相同反馈，已为你定位原记录', 'info');
      } else if (fb.syncStatus === 'synced' && fb.githubIssueNumber > 0) {
        onNotify(`反馈已提交并同步至 GitHub Issue #${fb.githubIssueNumber}`, 'success');
      } else if (fb.syncStatus === 'disabled') {
        onNotify('反馈已保存至站内（当前未开启 GitHub 自动同步）', 'info');
      } else {
        onNotify('反馈已保存，同步到 GitHub 暂时失败，系统将自动重试', 'info');
      }
      // Reset form & switch to history so user immediately sees their submission & Issue #
      setTitle('');
      setDescription('');
      setAttachments([]);
      setSeverity('normal');
      setPage(0);
      setView('history');
      loadHistory();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const handleRetry = async (id: string) => {
    setRetryingId(id);
    try {
      const res = await api.retryFeedbackSync(id);
      const fb = res.feedback;
      setRecords((prev) => prev.map((r) => (r.id === fb.id ? fb : r)));
      if (fb.syncStatus === 'synced') {
        onNotify(`已成功同步至 GitHub Issue #${fb.githubIssueNumber}`, 'success');
      } else {
        onNotify(fb.syncError || '重新同步失败，请检查网络或配置', 'error');
      }
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setRetryingId('');
    }
  };

  const handleSyncStates = async () => {
    setSyncingStates(true);
    try {
      const res = await api.syncFeedbackStates();
      onNotify(`已检查 ${res.checked} 条 Issue，更新 ${res.updated} 条状态`, 'success');
      loadHistory();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSyncingStates(false);
    }
  };

  if (!open) return null;

  const envPreview = buildEnvInfo();

  return (
    <>
      <Modal
        title="需求与问题反馈"
        icon={<MessageSquarePlus className="w-5 h-5 text-primary" />}
        description={
          fbConfig?.configured
            ? '提交的需求或 Bug 将自动保存并同步到 GitHub Issues，处理进度实时回传。'
            : '提交的需求或 Bug 将保存在站内记录；管理员在「系统设置 → 需求反馈与 GitHub」配置 Token 后可自动同步 Issue。'
        }
        variant="drawer"
        width={620}
        closeOnEsc={false}
        onClose={onClose}
        onSubmit={view === 'submit' ? handleSubmit : undefined}
        bodyClassName="space-y-4"
        footer={
          view === 'submit' ? (
            <>
              <button type="button" onClick={onClose} className="btn btn-pearl">
                取消
              </button>
              <button
                type="submit"
                disabled={submitting || uploading}
                className="btn btn-primary"
              >
                {submitting ? (
                  <Loader2 className="w-4 h-4 animate-spin" />
                ) : (
                  <Send className="w-3.5 h-3.5" />
                )}
                <span>{submitting ? '正在提交并同步...' : '提交反馈'}</span>
              </button>
            </>
          ) : (
            <button type="button" onClick={onClose} className="btn btn-pearl">
              关闭
            </button>
          )
        }
      >
        <div onPaste={handlePaste} className="space-y-4">
          {/* Top view switcher */}
          <div className="flex items-center justify-between gap-2">
            <Segment
              value={view}
              onChange={(v) => setView(v)}
              label="反馈视图切换"
              options={[
                ['submit', '提交反馈'],
                ['history', '反馈记录'],
              ]}
            />
            {fbConfig && (
              <span className={`tag ${fbConfig.configured ? 'tag-success' : ''}`}>
                {fbConfig.configured ? 'GitHub 自动同步已就绪' : '仅站内留存（未配 Token）'}
              </span>
            )}
          </div>

          {view === 'submit' ? (
            <div className="space-y-4">
              {/* Kind + Module + Severity */}
              <div className="flex flex-wrap items-end gap-3">
                <Field label="反馈类型">
                  <Segment
                    value={kind}
                    onChange={setKind}
                    label="反馈类型"
                    options={[
                      [
                        'feature',
                        <span key="f" className="inline-flex items-center gap-1.5">
                          <Lightbulb className="w-3.5 h-3.5" />
                          功能需求
                        </span>,
                      ],
                      [
                        'bug',
                        <span key="b" className="inline-flex items-center gap-1.5">
                          <Bug className="w-3.5 h-3.5" />
                          缺陷报告 (Bug)
                        </span>,
                      ],
                    ]}
                  />
                </Field>

                <Field label="所属模块" className="flex-1 min-w-[150px]">
                  <select
                    value={module}
                    onChange={(e) => setModule(e.target.value)}
                    className="field w-full"
                  >
                    {MODULE_OPTIONS.map((m) => (
                      <option key={m.value} value={m.value}>
                        {m.label}
                      </option>
                    ))}
                  </select>
                </Field>

                {kind === 'bug' && (
                  <Field label="严重程度" className="w-[130px]">
                    <select
                      value={severity}
                      onChange={(e) => setSeverity(e.target.value as 'normal' | 'major' | 'blocker')}
                      className="field w-full"
                    >
                      {SEVERITY_OPTIONS.map((s) => (
                        <option key={s.value} value={s.value}>
                          {s.label}
                        </option>
                      ))}
                    </select>
                  </Field>
                )}
              </div>

              <Field label="标题" required>
                <input
                  required
                  maxLength={120}
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  placeholder={
                    kind === 'bug'
                      ? '简明概括遇到的问题，例如：打开代理检测时提示超时'
                      : '简明概括期望的功能，例如：支持按标签批量导出窗口配置'
                  }
                  className="field w-full"
                />
              </Field>

              <Field
                label="详细描述"
                required
                hint="支持 Markdown 格式；可直接 Ctrl+V 粘贴截图到下方。"
              >
                <textarea
                  required
                  rows={6}
                  maxLength={8000}
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder={
                    kind === 'bug'
                      ? '建议按以下结构描述，帮助快速定位：\n1. 复现步骤：\n2. 预期结果：\n3. 实际结果与报错信息：'
                      : '建议说明：\n1. 使用场景与当前痛点：\n2. 期望的功能效果或交互方式：'
                  }
                  className="field w-full resize-y"
                />
              </Field>

              {/* Phase 2: Screenshot Attachments */}
              <Field
                label={`截图附件（选填，最多 ${maxAttachments} 张，单张 ≤ ${formatBytes(maxBytes)}）`}
              >
                <div
                  onDragOver={(e) => {
                    e.preventDefault();
                    setDragging(true);
                  }}
                  onDragLeave={() => setDragging(false)}
                  onDrop={(e) => {
                    e.preventDefault();
                    setDragging(false);
                    if (e.dataTransfer.files?.length) {
                      handleUploadFiles(e.dataTransfer.files);
                    }
                  }}
                  className={`rounded-md border border-dashed p-3 transition-colors ${
                    dragging
                      ? 'border-primary bg-primary-soft'
                      : 'border-black/[0.14] bg-parchment/60'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="text-fine text-ink-60">
                      支持拖拽图片、点击上传，或在弹窗内直接 <code className="px-1 py-0.5 rounded-xs bg-canvas border border-hairline text-ink">Ctrl+V</code> 粘贴截图
                    </div>
                    <button
                      type="button"
                      disabled={uploading || attachments.length >= maxAttachments}
                      onClick={() => fileInputRef.current?.click()}
                      className="btn btn-pearl btn-sm"
                    >
                      {uploading ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <ImagePlus className="w-3.5 h-3.5" />
                      )}
                      <span>{uploading ? '上传中...' : '选择截图'}</span>
                    </button>
                    <input
                      ref={fileInputRef}
                      type="file"
                      accept="image/png,image/jpeg,image/webp,image/gif"
                      multiple
                      className="hidden"
                      onChange={(e) => {
                        if (e.target.files?.length) {
                          handleUploadFiles(e.target.files);
                        }
                        e.target.value = '';
                      }}
                    />
                  </div>

                  {attachments.length > 0 && (
                    <div className="mt-3 grid grid-cols-4 gap-2.5">
                      {attachments.map((att) => {
                        const url = getFeedbackAttachmentUrl(att.id, att.accessToken);
                        return (
                          <div
                            key={att.id}
                            className="group relative rounded-sm overflow-hidden border border-black/[0.08] bg-canvas aspect-[4/3]"
                          >
                            <img
                              src={url}
                              alt={att.filename}
                              onClick={() => setLightboxUrl(url)}
                              className="w-full h-full object-cover cursor-zoom-in"
                            />
                            <button
                              type="button"
                              onClick={() =>
                                setAttachments((prev) => prev.filter((x) => x.id !== att.id))
                              }
                              title="移除截图"
                              aria-label="移除截图"
                              className="absolute top-1 right-1 w-5 h-5 rounded-full bg-ink/80 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
                            >
                              <X className="w-3 h-3" />
                            </button>
                            <div className="absolute inset-x-0 bottom-0 px-1.5 py-0.5 bg-ink/70 text-white text-micro truncate">
                              {att.filename}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              </Field>

              {/* Contact (internal only) */}
              <Field
                label="联系方式（选填）"
                hint="仅保存在内部系统供开发回访，绝不会公开写入 GitHub Issue。"
              >
                <input
                  maxLength={120}
                  value={contact}
                  onChange={(e) => setContact(e.target.value)}
                  placeholder="邮箱 / 微信 / 企微等，方便我们跟进确认"
                  className="field w-full"
                />
              </Field>

              {/* Auto-collected Environment Metadata */}
              <div className="panel space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => setEnvExpanded((v) => !v)}
                    className="flex items-center gap-1.5 text-caption font-semibold text-ink hover:text-primary"
                  >
                    {envExpanded ? (
                      <ChevronDown className="w-4 h-4 text-ink-60" />
                    ) : (
                      <ChevronRight className="w-4 h-4 text-ink-60" />
                    )}
                    <span>附带客户端环境诊断信息</span>
                  </button>
                  <Switch
                    checked={includeEnv}
                    onChange={setIncludeEnv}
                    label="附带客户端环境诊断信息"
                  />
                </div>
                <div className="text-fine text-ink-60">
                  仅包含软件版本、操作系统、指纹内核版本与来源页面，不含 Cookie、代理账密等任何隐私数据。
                </div>
                {envExpanded && includeEnv && (
                  <div className="pt-1 grid grid-cols-2 gap-2 text-fine">
                    <div className="px-2.5 py-1.5 rounded-xs bg-canvas border border-hairline">
                      <span className="text-ink-60">客户端版本：</span>
                      <span className="text-ink tnum">{envPreview.appVersion}</span>
                    </div>
                    <div className="px-2.5 py-1.5 rounded-xs bg-canvas border border-hairline">
                      <span className="text-ink-60">系统环境：</span>
                      <span className="text-ink tnum">
                        {[envPreview.platform, envPreview.osRelease, envPreview.arch]
                          .filter(Boolean)
                          .join(' ') || '-'}
                      </span>
                    </div>
                    <div className="px-2.5 py-1.5 rounded-xs bg-canvas border border-hairline">
                      <span className="text-ink-60">指纹内核：</span>
                      <span className="text-ink tnum">{envPreview.kernelVersion}</span>
                    </div>
                    <div className="px-2.5 py-1.5 rounded-xs bg-canvas border border-hairline">
                      <span className="text-ink-60">来源页面：</span>
                      <span className="text-ink">{envPreview.activeTab}</span>
                    </div>
                  </div>
                )}
              </div>
            </div>
          ) : (
            /* History View */
            <div className="space-y-3">
              {/* Filter Bar */}
              <div className="flex flex-wrap items-center gap-2">
                <Segment
                  value={filterKind}
                  onChange={(v) => {
                    setFilterKind(v);
                    setPage(0);
                  }}
                  label="类型筛选"
                  options={[
                    ['all', '全部'],
                    ['feature', '功能需求'],
                    ['bug', 'Bug'],
                  ]}
                />
                <SearchBox
                  value={keyword}
                  onChange={(v) => {
                    setKeyword(v);
                    setPage(0);
                  }}
                  placeholder="搜索标题、描述或单号"
                  className="flex-1 min-w-[160px]"
                />
                {isAdmin && (
                  <button
                    type="button"
                    onClick={() => {
                      setOnlyMine((v) => !v);
                      setPage(0);
                    }}
                    className={`btn btn-sm ${onlyMine ? 'btn-pearl' : 'btn-ghost'}`}
                    title="切换查看全团队或仅自己提交的反馈"
                  >
                    {onlyMine ? '仅看我的' : '全部团队'}
                  </button>
                )}
                {isAdmin && fbConfig?.configured && (
                  <button
                    type="button"
                    disabled={syncingStates}
                    onClick={handleSyncStates}
                    className="btn btn-pearl btn-sm"
                    title="从 GitHub 拉取最新 Issue 解决状态"
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${syncingStates ? 'animate-spin' : ''}`} />
                    <span>同步状态</span>
                  </button>
                )}
              </div>

              {/* Record List */}
              {loadingList && records.length === 0 ? (
                <div className="py-12 flex items-center justify-center gap-2 text-ink-60 text-caption">
                  <Loader2 className="w-4 h-4 animate-spin text-primary" />
                  <span>正在加载反馈记录...</span>
                </div>
              ) : records.length === 0 ? (
                <EmptyState
                  icon={MessageSquarePlus}
                  title="暂无反馈记录"
                  description="点击上方「提交反馈」，告诉我们你希望新增的功能或遇到的问题。"
                />
              ) : (
                <div className="space-y-2.5">
                  {records.map((rec) => {
                    const isBug = rec.kind === 'bug';
                    const isClosed = rec.githubIssueState === 'closed';
                    const isOpen = rec.githubIssueState === 'open';
                    return (
                      <div
                        key={rec.id}
                        className="p-3.5 rounded-md bg-canvas border border-black/[0.07] shadow-xs space-y-2"
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                            <span className={`tag ${isBug ? 'tag-danger' : 'bg-primary-soft text-primary'}`}>
                              {isBug ? <Bug className="w-3 h-3" /> : <Lightbulb className="w-3 h-3" />}
                              {isBug ? 'Bug' : '需求'}
                            </span>
                            <span className="tag">{moduleLabel(rec.module)}</span>
                            {isBug && rec.severity !== 'normal' && (
                              <span
                                className={`tag ${
                                  rec.severity === 'blocker' ? 'tag-danger' : 'tag-warning'
                                }`}
                              >
                                {severityLabel(rec.severity)}
                              </span>
                            )}
                            {rec.syncStatus === 'synced' ? (
                              <span className={`tag ${isClosed ? 'tag-success' : 'bg-primary-soft text-primary'}`}>
                                {isClosed ? (
                                  <CheckCircle2 className="w-3 h-3" />
                                ) : (
                                  <Clock className="w-3 h-3" />
                                )}
                                <span className="tnum">
                                  #{rec.githubIssueNumber} {isClosed ? '已解决' : isOpen ? '处理中' : '已同步'}
                                </span>
                              </span>
                            ) : rec.syncStatus === 'failed' ? (
                              <span className="tag tag-warning">
                                <AlertTriangle className="w-3 h-3" />
                                同步失败
                              </span>
                            ) : rec.syncStatus === 'disabled' ? (
                              <span className="tag">仅站内保存</span>
                            ) : (
                              <span className="tag">同步中</span>
                            )}
                          </div>
                          <span className="text-micro text-ink-48 tnum shrink-0">
                            {rec.createdTime}
                          </span>
                        </div>

                        <div className="text-caption font-semibold text-ink break-words">
                          {rec.title}
                        </div>
                        <div className="text-fine text-ink-80 whitespace-pre-wrap break-words line-clamp-4">
                          {rec.description}
                        </div>

                        {rec.attachments?.length > 0 && (
                          <div className="flex flex-wrap gap-2 pt-0.5">
                            {rec.attachments.map((att) => {
                              const url = getFeedbackAttachmentUrl(att.id, att.accessToken);
                              return (
                                <button
                                  key={att.id}
                                  type="button"
                                  onClick={() => setLightboxUrl(url)}
                                  className="w-16 h-12 rounded-xs overflow-hidden border border-black/[0.08] bg-parchment hover:border-primary"
                                  title={`查看截图：${att.filename}`}
                                >
                                  <img
                                    src={url}
                                    alt={att.filename}
                                    className="w-full h-full object-cover"
                                  />
                                </button>
                              );
                            })}
                          </div>
                        )}

                        {rec.syncError && rec.syncStatus !== 'synced' && (
                          <div className="px-2.5 py-1.5 rounded-xs bg-warning-soft text-warning text-micro break-all">
                            {rec.syncError}
                          </div>
                        )}

                        <div className="pt-1 flex items-center justify-between gap-2 text-micro text-ink-60 border-t border-divider">
                          <div className="flex items-center gap-3 min-w-0 truncate">
                            <span>提交人：{rec.username}</span>
                            {isAdmin && rec.contact && (
                              <span className="truncate">联系：{rec.contact}</span>
                            )}
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            {rec.syncStatus !== 'synced' && (
                              <button
                                type="button"
                                disabled={retryingId === rec.id}
                                onClick={() => handleRetry(rec.id)}
                                className="link text-micro"
                              >
                                <RotateCcw
                                  className={`w-3 h-3 ${retryingId === rec.id ? 'animate-spin' : ''}`}
                                />
                                <span>重试同步</span>
                              </button>
                            )}
                            {rec.githubIssueUrl && (
                              <button
                                type="button"
                                onClick={() => openExternalSafe(rec.githubIssueUrl)}
                                className="link text-micro"
                              >
                                <span>查看 Issue</span>
                                <ExternalLink className="w-3 h-3" />
                              </button>
                            )}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}

              {totalNum > pageSize && (
                <Pagination
                  total={totalNum}
                  page={page}
                  pageSize={pageSize}
                  unit="条反馈"
                  onPage={setPage}
                  onPageSize={(ps) => {
                    setPageSize(ps);
                    setPage(0);
                  }}
                />
              )}
            </div>
          )}
        </div>
      </Modal>

      {/* Lightbox for screenshot zoom */}
      {lightboxUrl && (
        <div
          onClick={() => setLightboxUrl('')}
          className="fixed inset-0 z-[80] bg-ink/80 backdrop-blur-sm flex items-center justify-center p-6 cursor-zoom-out"
        >
          <button
            type="button"
            onClick={() => setLightboxUrl('')}
            aria-label="关闭预览"
            title="关闭预览"
            className="fixed top-4 right-4 w-9 h-9 rounded-full bg-white/15 text-white flex items-center justify-center hover:bg-white/25"
          >
            <X className="w-5 h-5" />
          </button>
          <img
            src={lightboxUrl}
            alt="截图预览"
            onClick={(e) => e.stopPropagation()}
            className="max-w-full max-h-full rounded-md shadow-modal object-contain cursor-default"
          />
        </div>
      )}
    </>
  );
};
