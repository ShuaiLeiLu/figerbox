import React, { useEffect, useMemo, useState } from 'react';
import {
  CheckCircle2,
  FileText,
  FolderPlus,
  Hash,
  Loader2,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../../api';
import { Field, Modal, Segment, promptDialog } from '../ui';
import { matchPlatformPreset } from './profile/constants';
import { PlatformPicker } from './profile/PlatformPicker';
import {
  DELIMITER_OPTIONS,
  IMPORT_COLUMN_FIELDS,
  TEXT_FORMAT_PRESETS,
  buildTextPlaceholder,
  detectColumnMapping,
  detectTextDelimiter,
  parseDelimitedText,
  type DelimiterPresetKey,
  type ImportColumnField,
  type ImportDefaults,
} from './textImportParser';
import type { AutoFillCredential, Group, ProxyItem } from '../../types';

interface BatchCreateModalProps {
  open: boolean;
  initialMode?: 'count' | 'text';
  groups: Group[];
  proxies?: ProxyItem[];
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

const PREVIEW_LIMIT = 100;
const MODE_STORAGE_KEY = 'fingerbox_batch_create_mode_v1';

type BatchProxyMode = 'direct' | 'specific' | 'random_unbound' | 'random_pool';

function formatProxyOptionLabel(p: ProxyItem): string {
  const proto = (p.proxyType || 'socks5').toUpperCase();
  const addr = `${p.host}:${p.port}`;
  const location = [p.countryName, p.city].filter(Boolean).join(' ');
  const meta = [
    p.name && p.name !== addr ? p.name : '',
    p.lastIp && p.lastIp !== p.host ? `出口 ${p.lastIp}` : '',
    location,
    p.remark || '',
  ]
    .filter(Boolean)
    .join(' · ');
  const bound = (p.boundCount || 0) > 0 ? `已绑 ${p.boundCount}` : '未绑定';
  return `[${proto}] ${addr}${meta ? ` · ${meta}` : ''} (${bound})`;
}

function shuffleArray<T>(arr: T[]): T[] {
  const copy = [...arr];
  for (let i = copy.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [copy[i], copy[j]] = [copy[j], copy[i]];
  }
  return copy;
}

export const BatchCreateModal: React.FC<BatchCreateModalProps> = ({
  open,
  initialMode,
  groups,
  proxies = [],
  onClose,
  onSuccess,
  onNotify,
}) => {
  const [mode, setMode] = useState<'count' | 'text'>(() => {
    try {
      const saved = localStorage.getItem(MODE_STORAGE_KEY);
      if (saved === 'count' || saved === 'text') return saved;
    } catch {}
    return 'text';
  });

  // Shared settings (Platform, Group, OS, Proxy, URL, Prefix, Tags, Remark)
  const [platform, setPlatform] = useState('');
  const [url, setUrl] = useState('');
  const [groupId, setGroupId] = useState('');
  const [localAddedGroups, setLocalAddedGroups] = useState<Group[]>([]);
  const [osName, setOsName] = useState('Windows');
  const [proxyMode, setProxyMode] = useState<BatchProxyMode>('direct');
  const [selectedProxyId, setSelectedProxyId] = useState('');
  const [proxySearch, setProxySearch] = useState('');
  const [tags, setTags] = useState('');
  const [remark, setRemark] = useState('');

  // Count mode state
  const [count, setCount] = useState(5);
  const [countNamePrefix, setCountNamePrefix] = useState('批量窗口');

  // Text mode state
  const [textNamePrefix, setTextNamePrefix] = useState('');
  const [delimiterPreset, setDelimiterPreset] = useState<DelimiterPresetKey>('---');
  const [customDelimiter, setCustomDelimiter] = useState('---');
  const [userLockedDelimiter, setUserLockedDelimiter] = useState(false);
  const [userLockedMapping, setUserLockedMapping] = useState(false);
  const [autoDetectedHint, setAutoDetectedHint] = useState('');
  const [columnMapping, setColumnMapping] = useState<ImportColumnField[]>([
    'username',
    'password',
    'remark',
  ]);
  const [skipFirstLine, setSkipFirstLine] = useState(false);
  const [rawText, setRawText] = useState('');
  const [excludedIndices, setExcludedIndices] = useState<Set<number>>(new Set());
  const [syncAutoFill, setSyncAutoFill] = useState(true);

  const [submitting, setSubmitting] = useState(false);
  const [progressText, setProgressText] = useState('');

  useEffect(() => {
    if (open) {
      if (initialMode) setMode(initialMode);
      setLocalAddedGroups([]);
      setExcludedIndices(new Set());
      setProgressText('');
      setAutoDetectedHint('');
      setProxySearch('');
      if (!rawText.trim()) {
        setUserLockedDelimiter(false);
        setUserLockedMapping(false);
      }
    }
  }, [open, initialMode]);

  useEffect(() => {
    if (!open) return;
    if (selectedProxyId && !proxies.some((p) => p.id === selectedProxyId)) {
      setSelectedProxyId(proxies[0]?.id || '');
    }
  }, [open, proxies, selectedProxyId]);

  const mergedGroups = useMemo(() => {
    const map = new Map<string, Group>();
    for (const g of groups) map.set(g.id, g);
    for (const g of localAddedGroups) map.set(g.id, g);
    return Array.from(map.values());
  }, [groups, localAddedGroups]);

  const groupNameMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const g of mergedGroups) map.set(g.id, g.groupName);
    return map;
  }, [mergedGroups]);

  const unboundProxyCount = useMemo(
    () => proxies.filter((p) => (p.boundCount || 0) === 0).length,
    [proxies]
  );

  const selectedProxy = useMemo(
    () => proxies.find((p) => p.id === selectedProxyId) || null,
    [proxies, selectedProxyId]
  );

  const filteredProxies = useMemo(() => {
    const q = proxySearch.trim().toLowerCase();
    if (!q) return proxies;
    return proxies.filter((p) =>
      [p.name, p.host, String(p.port), p.lastIp, p.countryName, p.city, p.remark, p.proxyType]
        .filter(Boolean)
        .some((v) => v.toLowerCase().includes(q))
    );
  }, [proxies, proxySearch]);

  const effectiveDelimiter =
    delimiterPreset === 'custom' ? customDelimiter : delimiterPreset;

  const textDefaults = useMemo<ImportDefaults>(
    () => ({
      platform,
      url,
      groupId,
      osName,
      namePrefix: textNamePrefix,
      tags,
      remark,
      defaultProxyProtocol: 'socks5',
    }),
    [platform, url, groupId, osName, textNamePrefix, tags, remark]
  );

  const parsedTextResult = useMemo(
    () =>
      parseDelimitedText(
        rawText,
        effectiveDelimiter,
        columnMapping,
        textDefaults,
        skipFirstLine
      ),
    [rawText, effectiveDelimiter, columnMapping, textDefaults, skipFirstLine]
  );

  const visibleColumnCount = useMemo(
    () => Math.min(10, Math.max(columnMapping.length, parsedTextResult.maxCols, 1)),
    [columnMapping.length, parsedTextResult.maxCols]
  );

  const selectedRows = useMemo(
    () => parsedTextResult.rows.filter((_, idx) => !excludedIndices.has(idx)),
    [parsedTextResult.rows, excludedIndices]
  );

  const activePresetId = useMemo(() => {
    const sig = columnMapping.join('|');
    return TEXT_FORMAT_PRESETS.find((p) => p.columns.join('|') === sig)?.id || '';
  }, [columnMapping]);

  const placeholderText = useMemo(
    () => buildTextPlaceholder(columnMapping, effectiveDelimiter),
    [columnMapping, effectiveDelimiter]
  );

  if (!open) return null;

  const handleModeChange = (next: 'count' | 'text') => {
    setMode(next);
    try {
      localStorage.setItem(MODE_STORAGE_KEY, next);
    } catch {}
  };

  const handleProxyModeChange = (next: BatchProxyMode) => {
    setProxyMode(next);
    if (next === 'specific' && (!selectedProxyId || !proxies.some((p) => p.id === selectedProxyId))) {
      setSelectedProxyId(proxies[0]?.id || '');
    }
  };

  const handlePlatformChange = (val: string, preset?: { url?: string }) => {
    const prevPreset = matchPlatformPreset(platform);
    setPlatform(val);
    if (preset?.url) {
      if (!url.trim() || (prevPreset && url.trim() === prevPreset.url)) {
        setUrl(preset.url);
      }
    } else if (!val.trim() && prevPreset && url.trim() === prevPreset.url) {
      setUrl('');
    } else if (/^https?:\/\//i.test(val) && !url.trim()) {
      setUrl(val);
    }
  };

  const handleQuickCreateGroup = async () => {
    const name = await promptDialog({
      title: '新建窗口分组',
      label: '分组名称',
      placeholder: '例如：美区主力、Gmail 养号',
      confirmText: '创建并选中',
    });
    const clean = (name || '').trim();
    if (!clean) return;
    const existing = mergedGroups.find(
      (g) => g.groupName.trim().toLowerCase() === clean.toLowerCase()
    );
    if (existing) {
      setGroupId(existing.id);
      onNotify(`已选中已有分组「${existing.groupName}」`, 'info');
      return;
    }
    try {
      const created = await api.addGroup({ groupName: clean, sortNum: 0, remark: '' });
      setLocalAddedGroups((prev) => [...prev, created]);
      setGroupId(created.id);
      onNotify(`已创建并选中分组「${created.groupName}」`, 'success');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    }
  };

  const runAutoDetect = (
    text: string,
    opts: { forceDelimiter?: boolean; forceMapping?: boolean } = {}
  ): { detectedSep: Exclude<DelimiterPresetKey, 'custom'> | null; detectedCols: ImportColumnField[] | null } => {
    let resolvedDelimiter = effectiveDelimiter;
    let detectedSep: Exclude<DelimiterPresetKey, 'custom'> | null = null;
    if (opts.forceDelimiter || !userLockedDelimiter) {
      detectedSep = detectTextDelimiter(text);
      if (detectedSep) {
        resolvedDelimiter = detectedSep;
        if (detectedSep !== delimiterPreset) {
          setDelimiterPreset(detectedSep);
        }
      }
    }

    let detectedCols: ImportColumnField[] | null = null;
    if (opts.forceMapping || !userLockedMapping) {
      detectedCols = detectColumnMapping(text, resolvedDelimiter, skipFirstLine);
      if (detectedCols && detectedCols.length > 0) {
        setColumnMapping(detectedCols);
      }
    }

    const hintParts: string[] = [];
    if (detectedSep) {
      const label = DELIMITER_OPTIONS.find((d) => d.key === detectedSep)?.display || detectedSep;
      hintParts.push(`分隔符「${label}」`);
    }
    if (detectedCols && detectedCols.length > 0) {
      const extras = [
        detectedCols.includes('faSecretKey') ? '2FA' : '',
        detectedCols.includes('proxy') ? '代理' : '',
        detectedCols.includes('cookie') ? 'Cookie' : '',
      ].filter(Boolean);
      hintParts.push(
        `${detectedCols.length} 列映射${extras.length ? `（含 ${extras.join('/')}）` : ''}`
      );
    }
    setAutoDetectedHint(hintParts.length ? `已自动识别${hintParts.join('与')}` : '');
    return { detectedSep, detectedCols };
  };

  const handleTextChange = (nextText: string, forceAutoDetect = false) => {
    const wasEmpty = !rawText.trim();
    setRawText(nextText);
    setExcludedIndices(new Set());

    if (!nextText.trim()) {
      setAutoDetectedHint('');
      return;
    }
    if (wasEmpty || forceAutoDetect) {
      runAutoDetect(nextText, {
        forceDelimiter: forceAutoDetect,
        forceMapping: forceAutoDetect,
      });
    }
  };

  const handleAutoDetectDelimiter = () => {
    if (!rawText.trim()) {
      onNotify('请先粘贴文本内容', 'info');
      return;
    }
    setUserLockedDelimiter(false);
    setUserLockedMapping(false);
    const { detectedSep, detectedCols } = runAutoDetect(rawText, {
      forceDelimiter: true,
      forceMapping: true,
    });
    if (!detectedSep && !detectedCols) {
      onNotify('未检测到常见分隔符，可手动选择或输入自定义分隔符', 'info');
    }
  };

  const handleColumnFieldChange = (colIdx: number, field: ImportColumnField) => {
    setUserLockedMapping(true);
    setColumnMapping((prev) => {
      const next = [...prev];
      while (next.length <= colIdx) next.push('remark');
      next[colIdx] = field;
      return next;
    });
  };

  const handleLoadTxtFile = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    if (!file) return;
    try {
      const content = await file.text();
      setUserLockedDelimiter(false);
      setUserLockedMapping(false);
      handleTextChange(content, true);
      onNotify(`已读取 ${file.name}`, 'success');
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      ev.target.value = '';
    }
  };

  const toggleRow = (idx: number) => {
    setExcludedIndices((prev) => {
      const next = new Set(prev);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      return next;
    });
  };

  const allSelected = parsedTextResult.rows.length > 0 && excludedIndices.size === 0;
  const toggleAllRows = () => {
    if (allSelected) {
      setExcludedIndices(new Set(parsedTextResult.rows.map((_, i) => i)));
    } else {
      setExcludedIndices(new Set());
    }
  };

  const submitCountMode = async () => {
    if (count < 1 || count > 1000) {
      return onNotify('最多一次可批量创建 1 - 1000 个窗口', 'error');
    }
    if (proxyMode === 'specific' && !selectedProxy) {
      return onNotify('请选择要绑定的具体代理 IP', 'error');
    }
    setSubmitting(true);
    setProgressText(`正在批量创建 ${count} 个窗口...`);
    try {
      const res = await api.batchCreateBrowsers({
        count,
        namePrefix: countNamePrefix,
        groupId,
        osName,
        proxyMode,
        proxyId: proxyMode === 'specific' ? selectedProxy?.id : '',
        platform,
        url,
        remark,
        tags,
      });
      onNotify(`成功批量创建 ${res.count} 个窗口`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
      setProgressText('');
    }
  };

  const submitTextMode = async () => {
    if (selectedRows.length === 0) {
      return onNotify('请先粘贴或输入至少 1 条有效窗口文本', 'info');
    }
    if (selectedRows.length > 1000) {
      return onNotify('最多一次可批量创建 1 - 1000 个窗口，请分批创建', 'error');
    }
    if (proxyMode === 'specific' && !selectedProxy) {
      return onNotify('请选择要绑定的具体代理 IP', 'error');
    }

    let poolCandidates: ProxyItem[] = [];
    if (proxyMode === 'specific' && selectedProxy) {
      poolCandidates = [selectedProxy];
    } else if (proxyMode === 'random_unbound') {
      poolCandidates = shuffleArray(proxies.filter((p) => (p.boundCount || 0) === 0));
    } else if (proxyMode === 'random_pool') {
      poolCandidates = shuffleArray(proxies);
    }

    let poolCursor = 0;
    const preparedRows = selectedRows.map((row) => {
      let proxyMethod = 2;
      let proxyId = '';
      let proxyType = row.proxyType;
      let host = row.host;
      let port = row.port;
      let proxyUserName = row.proxyUserName;
      let proxyPassword = row.proxyPassword;
      let enableSocks5Udp = false;

      if (!row.hasInlineProxy && poolCandidates.length > 0) {
        const px = poolCandidates[poolCursor % poolCandidates.length];
        poolCursor++;
        proxyMethod = 3;
        proxyId = px.id;
        proxyType = px.proxyType || 'socks5';
        host = px.host;
        port = px.port;
        proxyUserName = px.proxyUserName || '';
        proxyPassword = px.proxyPassword || '';
        enableSocks5Udp = Boolean(px.enableSocks5Udp);
      }

      return {
        row,
        payload: {
          name: row.name,
          groupId: row.groupId,
          platform: row.platform,
          url: row.url,
          username: row.username,
          password: row.password,
          faSecretKey: row.faSecretKey,
          tags: row.tags,
          remark: row.remark,
          osName: row.osName,
          proxyMethod,
          proxyId,
          proxyType,
          host,
          port,
          proxyUserName,
          proxyPassword,
          enableSocks5Udp,
        },
      };
    });

    setSubmitting(true);
    setProgressText(`正在批量创建 ${preparedRows.length} 个窗口...`);

    let okCount = 0;
    let failCount = 0;
    let cookieSavedCount = 0;
    let localSaveFailures = 0;
    const credsToSync: AutoFillCredential[] = [];

    try {
      const rowsWithCookie = preparedRows.filter((item) => Boolean(item.row.cookie));
      const rowsWithoutCookie = preparedRows.filter((item) => !item.row.cookie);

      if (rowsWithoutCookie.length > 0) {
        setProgressText(`正在写入 ${rowsWithoutCookie.length} 个窗口...`);
        const res = await api.importBrowsers(
          rowsWithoutCookie.map((x) => x.payload),
          false
        );
        okCount += res.success || 0;
        failCount += res.failed || 0;
        for (const item of rowsWithoutCookie) {
          const credUrl = (item.row.url || item.row.platform || '').trim();
          if (syncAutoFill && credUrl && item.row.username) {
            credsToSync.push({
              id: `batch-${Date.now()}-${item.row.lineNo}`,
              url: credUrl,
              username: item.row.username,
              password: item.row.password || '',
            });
          }
        }
      }

      if (rowsWithCookie.length > 0) {
        for (let i = 0; i < rowsWithCookie.length; i++) {
          const item = rowsWithCookie[i];
          setProgressText(
            `正在创建含 Cookie 窗口 (${i + 1} / ${rowsWithCookie.length})：${item.row.name}`
          );
          try {
            const fp = await api.randomFingerprint(item.row.osName || 'Windows');
            const saved = await api.saveBrowser({
              ...item.payload,
              cookie: item.row.cookie,
              browserFingerPrint: fp,
            });
            okCount++;
            if (saved?.id) {
              if (saved.localSaveWarning) localSaveFailures++;
              else cookieSavedCount++;
              const credUrl = (item.row.url || item.row.platform || '').trim();
              if (syncAutoFill && credUrl && item.row.username) {
                credsToSync.push({
                  id: `batch-${saved.id}-${Date.now()}`,
                  url: credUrl,
                  username: item.row.username,
                  password: item.row.password || '',
                });
              }
            }
          } catch {
            failCount++;
          }
        }
      }

      let syncedCredCount = 0;
      if (syncAutoFill && credsToSync.length > 0 && okCount > 0) {
        try {
          setProgressText('正在同步账号密码到自动填充库...');
          const extCfg = await api.getExtendedSettings();
          const existing = Array.isArray(extCfg.autoFillCredentials)
            ? extCfg.autoFillCredentials
            : [];
          const seen = new Set(
            existing.map(
              (c) => `${(c.url || '').toLowerCase()}|${(c.username || '').toLowerCase()}`
            )
          );
          const merged = [...existing];
          for (const c of credsToSync) {
            const k = `${(c.url || '').toLowerCase()}|${(c.username || '').toLowerCase()}`;
            if (!seen.has(k)) {
              seen.add(k);
              merged.push(c);
              syncedCredCount++;
            }
          }
          if (syncedCredCount > 0) {
            await api.saveExtendedSettings({ autoFillCredentials: merged });
          }
        } catch {
          // non-fatal if user lacks setting:manage permission
        }
      }

      const extras = [
        cookieSavedCount > 0 ? `含本地 Cookie ${cookieSavedCount} 个` : '',
        localSaveFailures ? `${localSaveFailures} 个窗口的本机 Cookie 写入未确认` : '',
        syncedCredCount > 0 ? `入自动填充库 ${syncedCredCount} 条` : '',
      ].filter(Boolean);

      onNotify(
        `批量创建完成：成功 ${okCount} 个窗口${extras.length ? `（${extras.join('，')}）` : ''}${
          failCount > 0 ? `，失败 ${failCount} 个` : ''
        }`,
        okCount > 0 && !localSaveFailures ? 'success' : 'error'
      );

      if (okCount > 0) {
        onSuccess();
        onClose();
      }
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
      setProgressText('');
    }
  };

  const handleSubmit = () => {
    if (mode === 'count') submitCountMode();
    else submitTextMode();
  };

  const previewRows = parsedTextResult.rows.slice(0, PREVIEW_LIMIT);
  const proxyPoolWarning =
    (proxyMode === 'specific' && proxies.length === 0) ||
    (proxyMode === 'random_unbound' && unboundProxyCount === 0) ||
    (proxyMode === 'random_pool' && proxies.length === 0);

  const specificProxySelector = proxyMode === 'specific' && (
    <Field
      label="选择指定代理 IP"
      hint={
        mode === 'text'
          ? '文本行内已填写代理时优先使用文本代理，其余窗口统一绑定所选代理 IP。'
          : undefined
      }
    >
      <div className="space-y-2">
        {proxies.length > 8 && (
          <input
            value={proxySearch}
            onChange={(e) => setProxySearch(e.target.value)}
            placeholder="搜索代理 IP、名称、国家或备注..."
            className="field w-full"
          />
        )}
        <select
          value={selectedProxyId}
          onChange={(e) => setSelectedProxyId(e.target.value)}
          className="field w-full"
        >
          {proxies.length === 0 ? (
            <option value="">-- 代理池暂无可用代理 --</option>
          ) : (
            <>
              {!selectedProxy && <option value="">-- 请选择具体代理 IP --</option>}
              {selectedProxy && !filteredProxies.some((p) => p.id === selectedProxy.id) && (
                <option value={selectedProxy.id}>
                  当前已选：{formatProxyOptionLabel(selectedProxy)}
                </option>
              )}
              {filteredProxies.length === 0 ? (
                <option value="" disabled>
                  -- 未匹配到符合条件的代理 IP --
                </option>
              ) : (
                filteredProxies.map((p) => (
                  <option key={p.id} value={p.id}>
                    {formatProxyOptionLabel(p)}
                  </option>
                ))
              )}
            </>
          )}
        </select>
      </div>
    </Field>
  );

  return (
    <Modal
      title="批量创建窗口"
      description={
        mode === 'text'
          ? '先选择导入平台、分组等公共信息，再粘贴账号/卡密文本（自动识别 |、---、2FA 与 === 标题行）一键批量新增'
          : '按指定数量批量生成随机指纹窗口（单次 1 ~ 1000 个）'
      }
      width={mode === 'text' ? 880 : 540}
      closeOnEsc={mode !== 'text'}
      onClose={onClose}
      bodyClassName="space-y-4"
      footer={
        <div className="w-full flex items-center justify-between gap-3">
          <div className="text-fine text-primary truncate">
            {progressText ||
              (mode === 'text' && selectedRows.length > 0
                ? `即将新增 ${selectedRows.length} 个窗口${platform ? ` · 平台：${platform}` : ''}${
                    groupId ? ` · 分组：${groupNameMap.get(groupId) || ''}` : ''
                  }`
                : '')}
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button type="button" disabled={submitting} onClick={onClose} className="btn btn-pearl">
              取消
            </button>
            <button
              type="button"
              disabled={submitting || (mode === 'text' && selectedRows.length === 0)}
              onClick={handleSubmit}
              className="btn btn-primary"
            >
              {submitting && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              <span>
                {submitting
                  ? '创建中...'
                  : mode === 'count'
                  ? `立即创建 ${count} 个`
                  : `立即创建 ${selectedRows.length} 个`}
              </span>
            </button>
          </div>
        </div>
      }
    >
      {/* Mode Switch */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <Segment
          value={mode}
          onChange={handleModeChange}
          label="批量创建方式"
          options={[
            [
              'text',
              <span key="text" className="inline-flex items-center gap-1.5">
                <FileText className="w-3.5 h-3.5" />
                <span>文本直接新增</span>
              </span>,
            ],
            [
              'count',
              <span key="count" className="inline-flex items-center gap-1.5">
                <Hash className="w-3.5 h-3.5" />
                <span>按数量创建</span>
              </span>,
            ],
          ]}
        />
        {mode === 'text' && (
          <span className="text-fine text-ink-60">
            支持 <code className="font-mono text-ink">|</code> / <code className="font-mono text-ink">---</code> 等分隔符，自动跳过 <code className="font-mono text-ink">=== 标题 ===</code> 并识别 2FA
          </span>
        )}
      </div>

      {/* Shared Basic Info: Platform, Group, OS, Proxy */}
      <div className="panel space-y-3">
        <div className="flex items-center justify-between gap-2 flex-wrap">
          <span className="text-caption font-semibold text-ink">
            {mode === 'text' ? '第一步：选择平台、分组与基础配置' : '基础配置'}
          </span>
          {proxyPoolWarning && (
            <span className="tag tag-warning">
              {proxyMode === 'specific'
                ? '当前代理池暂无代理，请先添加代理或切换为直连'
                : '当前代理池无可用代理，将按直连创建'}
            </span>
          )}
        </div>

        {mode === 'count' ? (
          <>
            <div className="grid grid-cols-2 gap-3">
              <Field label="创建数量 (1~1000)">
                <input
                  type="number"
                  min={1}
                  max={1000}
                  value={count}
                  onChange={(e) => setCount(Number(e.target.value) || 1)}
                  className="field w-full"
                />
              </Field>
              <Field label="窗口名称前缀">
                <input
                  value={countNamePrefix}
                  onChange={(e) => setCountNamePrefix(e.target.value)}
                  placeholder="如：批量创建窗口"
                  className="field w-full"
                />
              </Field>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <Field label="目标分组">
                <div className="flex items-center gap-1.5">
                  <select
                    value={groupId}
                    onChange={(e) => setGroupId(e.target.value)}
                    className="field flex-1 min-w-0"
                  >
                    <option value="">未分组</option>
                    {mergedGroups.map((g) => (
                      <option key={g.id} value={g.id}>
                        {g.groupName}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    onClick={handleQuickCreateGroup}
                    title="新建分组"
                    aria-label="新建分组"
                    className="btn btn-pearl !px-2 shrink-0"
                  >
                    <FolderPlus className="w-3.5 h-3.5 text-primary" />
                  </button>
                </div>
              </Field>

              <Field label="操作系统">
                <select
                  value={osName}
                  onChange={(e) => setOsName(e.target.value)}
                  className="field w-full"
                >
                  <option value="Windows">Windows</option>
                  <option value="macOS">macOS</option>
                  <option value="Linux">Linux</option>
                </select>
              </Field>
            </div>

            <Field label="代理分配方式">
              <select
                value={proxyMode}
                onChange={(e) => handleProxyModeChange(e.target.value as BatchProxyMode)}
                className="field w-full"
              >
                <option value="direct">直连模式（不分配代理）</option>
                <option value="specific">指定代理池中的代理 IP（共 {proxies.length}）</option>
                <option value="random_unbound">
                  从未绑定代理池随机分配（可用 {unboundProxyCount}）
                </option>
                <option value="random_pool">
                  从全部代理池随机分配（共 {proxies.length}）
                </option>
              </select>
            </Field>

            {specificProxySelector}

            <div className="grid grid-cols-2 gap-3">
              <Field label="账号平台">
                <PlatformPicker
                  value={platform}
                  onChange={handlePlatformChange}
                  placeholder="选填 · 搜索平台"
                />
              </Field>
              <Field label="统一备注">
                <input
                  value={remark}
                  onChange={(e) => setRemark(e.target.value)}
                  placeholder="选填"
                  className="field w-full"
                />
              </Field>
            </div>

            <Field label="打开网址（选填）">
              <input
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="选择平台自动填充，或手动输入网址"
                className="field w-full"
              />
            </Field>
          </>
        ) : (
          <>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <Field label="账号平台">
                <PlatformPicker
                  value={platform}
                  onChange={handlePlatformChange}
                  placeholder="选择或搜索平台"
                />
              </Field>

              <Field label="目标分组">
                <div className="flex items-center gap-1.5">
                  <select
                    value={groupId}
                    onChange={(e) => setGroupId(e.target.value)}
                    className="field flex-1 min-w-0"
                  >
                    <option value="">未分组</option>
                    {mergedGroups.map((g) => (
                      <option key={g.id} value={g.id}>
                        {g.groupName}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    onClick={handleQuickCreateGroup}
                    title="新建分组"
                    aria-label="新建分组"
                    className="btn btn-pearl !px-2 shrink-0"
                  >
                    <FolderPlus className="w-3.5 h-3.5 text-primary" />
                  </button>
                </div>
              </Field>

              <Field label="操作系统">
                <select
                  value={osName}
                  onChange={(e) => setOsName(e.target.value)}
                  className="field w-full"
                >
                  <option value="Windows">Windows</option>
                  <option value="macOS">macOS</option>
                  <option value="Linux">Linux</option>
                </select>
              </Field>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <Field label="代理分配方式">
                <select
                  value={proxyMode}
                  onChange={(e) => handleProxyModeChange(e.target.value as BatchProxyMode)}
                  className="field w-full"
                >
                  <option value="direct">直连（文本含代理则优先用文本代理）</option>
                  <option value="specific">指定代理池中的代理 IP（共 {proxies.length}）</option>
                  <option value="random_unbound">
                    从未绑定代理池随机分配（可用 {unboundProxyCount}）
                  </option>
                  <option value="random_pool">
                    从全部代理池随机分配（共 {proxies.length}）
                  </option>
                </select>
              </Field>

              <Field label="打开网址（选填）">
                <input
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="选平台自动填充，或手动输入网址"
                  className="field w-full"
                />
              </Field>

              <Field label="窗口名称前缀（选填）">
                <input
                  value={textNamePrefix}
                  onChange={(e) => setTextNamePrefix(e.target.value)}
                  placeholder="留空则优先用账号名，如填 美区"
                  className="field w-full"
                />
              </Field>
            </div>

            {specificProxySelector}

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <Field label="统一标签（选填）">
                <input
                  value={tags}
                  onChange={(e) => setTags(e.target.value)}
                  placeholder="多个标签用逗号分隔，如：新号,美区"
                  className="field w-full"
                />
              </Field>
              <Field label="统一备注（选填）">
                <input
                  value={remark}
                  onChange={(e) => setRemark(e.target.value)}
                  placeholder="会与文本行内备注自动合并"
                  className="field w-full"
                />
              </Field>
            </div>
          </>
        )}
      </div>

      {/* Text Direct Creation Section */}
      {mode === 'text' && (
        <div className="space-y-3">
          <div className="rounded-md border border-black/[0.06] bg-canvas p-3.5 space-y-3 shadow-xs">
            {/* Delimiter Selector */}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 flex-wrap">
                <span className="text-fine font-semibold text-ink-80 shrink-0">字段分隔符：</span>
                <div className="flex items-center gap-1 flex-wrap">
                  {DELIMITER_OPTIONS.map((opt) => {
                    const active = delimiterPreset === opt.key;
                    return (
                      <button
                        key={opt.key}
                        type="button"
                        onClick={() => {
                          setDelimiterPreset(opt.key);
                          setUserLockedDelimiter(true);
                          setAutoDetectedHint('');
                          if (rawText.trim() && !userLockedMapping && opt.key !== 'custom') {
                            const detectedCols = detectColumnMapping(rawText, opt.key, skipFirstLine);
                            if (detectedCols && detectedCols.length > 0) {
                              setColumnMapping(detectedCols);
                            }
                          }
                        }}
                        className={`h-7 px-2.5 rounded-full text-fine font-mono transition-colors ${
                          active
                            ? 'bg-primary text-white font-semibold'
                            : 'bg-parchment text-ink-80 hover:bg-black/[0.07]'
                        }`}
                      >
                        {opt.display}
                      </button>
                    );
                  })}
                </div>
                {delimiterPreset === 'custom' && (
                  <input
                    value={customDelimiter}
                    onChange={(e) => setCustomDelimiter(e.target.value)}
                    placeholder="输入分隔符"
                    className="field !h-7 w-28 font-mono text-fine"
                  />
                )}
              </div>

              <div className="flex items-center gap-2">
                {autoDetectedHint && <span className="tag tag-success">{autoDetectedHint}</span>}
                <button
                  type="button"
                  onClick={handleAutoDetectDelimiter}
                  className="btn btn-pearl btn-sm"
                >
                  <Sparkles className="w-3.5 h-3.5 text-primary" />
                  <span>自动识别</span>
                </button>
              </div>
            </div>

            {/* Format Presets */}
            <div className="flex items-start gap-2 flex-wrap">
              <span className="text-fine font-semibold text-ink-80 shrink-0 leading-7">
                常用格式：
              </span>
              <div className="flex items-center gap-1.5 flex-wrap flex-1">
                {TEXT_FORMAT_PRESETS.map((preset) => {
                  const active = activePresetId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => {
                        setUserLockedMapping(true);
                        setColumnMapping([...preset.columns]);
                      }}
                      className={`h-7 px-2.5 rounded-sm border text-fine transition-colors ${
                        active
                          ? 'border-primary bg-primary-soft text-primary font-semibold'
                          : 'border-black/[0.08] bg-canvas text-ink-80 hover:border-black/[0.16]'
                      }`}
                    >
                      {preset.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Per-Column Mapping */}
            <div className="pt-2 border-t border-divider space-y-2">
              <div className="flex items-center justify-between gap-2 text-fine text-ink-60 flex-wrap">
                <span>
                  列字段映射（当前识别{' '}
                  <strong className="text-ink tnum">{visibleColumnCount}</strong> 列，可逐列修改）：
                </span>
                <label className="inline-flex items-center gap-1.5 cursor-pointer text-ink-80">
                  <input
                    type="checkbox"
                    checked={skipFirstLine}
                    onChange={(e) => setSkipFirstLine(e.target.checked)}
                  />
                  <span>跳过首行（含表头时勾选）</span>
                </label>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2">
                {Array.from({ length: visibleColumnCount }).map((_, colIdx) => {
                  const currentVal: ImportColumnField = columnMapping[colIdx] ?? 'remark';
                  const sampleVal = parsedTextResult.sampleCells[colIdx] || '';
                  return (
                    <div
                      key={colIdx}
                      className="rounded-sm bg-parchment border border-black/[0.05] p-2 space-y-1"
                    >
                      <div className="flex items-center justify-between gap-1 text-micro text-ink-60">
                        <span className="font-semibold text-ink tnum">第 {colIdx + 1} 列</span>
                        {sampleVal && (
                          <span
                            className="font-mono text-ink-48 truncate max-w-[110px]"
                            title={sampleVal}
                          >
                            {sampleVal}
                          </span>
                        )}
                      </div>
                      <select
                        value={currentVal}
                        onChange={(e) =>
                          handleColumnFieldChange(colIdx, e.target.value as ImportColumnField)
                        }
                        className="field !h-7 w-full text-fine"
                      >
                        {IMPORT_COLUMN_FIELDS.map((opt) => (
                          <option key={opt.value} value={opt.value}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>

          {/* Textarea */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-fine font-semibold text-ink-80">
                第二步：粘贴账号文本（每行新增一个窗口）
              </span>
              <div className="flex items-center gap-2">
                <label className="btn btn-pearl btn-sm cursor-pointer">
                  <Upload className="w-3.5 h-3.5 text-primary" />
                  <span>从 TXT 读取</span>
                  <input
                    type="file"
                    accept=".txt,.csv,.log"
                    className="hidden"
                    onChange={handleLoadTxtFile}
                  />
                </label>
                {rawText && (
                  <button
                    type="button"
                    onClick={() => {
                      setUserLockedDelimiter(false);
                      setUserLockedMapping(false);
                      handleTextChange('');
                    }}
                    className="btn btn-pearl btn-sm"
                  >
                    <Trash2 className="w-3.5 h-3.5 text-ink-60" />
                    <span>清空</span>
                  </button>
                )}
              </div>
            </div>
            <textarea
              rows={6}
              value={rawText}
              onChange={(e) => handleTextChange(e.target.value)}
              placeholder={placeholderText}
              className="field w-full font-mono text-fine"
            />
          </div>

          {/* Live Preview Table */}
          {parsedTextResult.rows.length > 0 && (
            <div className="space-y-2.5 pt-2 border-t border-divider">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-caption font-semibold text-ink tnum">
                  <CheckCircle2 className="w-4 h-4 text-success" />
                  <span>
                    解析预览（已选 {selectedRows.length} / {parsedTextResult.rows.length} 条）
                  </span>
                  {parsedTextResult.skippedDecorativeCount > 0 && (
                    <span className="tag">
                      已自动忽略 {parsedTextResult.skippedDecorativeCount} 行标题/分隔线
                    </span>
                  )}
                  {parsedTextResult.rows.length > 1000 && (
                    <span className="tag tag-danger">超过 1000 条上限，请删减后创建</span>
                  )}
                  {parsedTextResult.rows.length > PREVIEW_LIMIT && (
                    <span className="text-fine font-normal text-ink-60">
                      仅展示前 {PREVIEW_LIMIT} 条，提交后将创建全部选中项
                    </span>
                  )}
                </div>

                <label className="inline-flex items-center gap-1.5 cursor-pointer text-fine text-ink-80">
                  <input
                    type="checkbox"
                    checked={syncAutoFill}
                    onChange={(e) => setSyncAutoFill(e.target.checked)}
                  />
                  <span>账号密码同步入自动填充库</span>
                </label>
              </div>

              <div className="max-h-[210px] overflow-auto rounded-md border border-hairline">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th className="w-10 !pl-3">
                        <input
                          type="checkbox"
                          checked={allSelected}
                          onChange={toggleAllRows}
                          aria-label="全选预览行"
                        />
                      </th>
                      <th className="w-12">行</th>
                      <th>窗口名称</th>
                      <th>平台 / 分组</th>
                      <th>账号 / 密码</th>
                      <th>代理</th>
                      <th className="!pr-3">备注 / Cookie</th>
                    </tr>
                  </thead>
                  <tbody>
                    {previewRows.map((row, idx) => {
                      const checked = !excludedIndices.has(idx);
                      const gName = row.groupId ? groupNameMap.get(row.groupId) || '' : '';
                      const proxyLabel = row.hasInlineProxy
                        ? `${row.proxyType}://${row.host}:${row.port}`
                        : proxyMode === 'specific'
                        ? selectedProxy
                          ? `${selectedProxy.proxyType || 'socks5'}://${selectedProxy.host}:${selectedProxy.port}`
                          : '未选择代理'
                        : proxyMode === 'random_unbound' && unboundProxyCount > 0
                        ? '未绑定代理池随机'
                        : proxyMode === 'random_pool' && proxies.length > 0
                        ? '代理池随机'
                        : '直连';
                      return (
                        <tr key={`${row.lineNo}-${idx}`} className={checked ? '' : 'opacity-45'}>
                          <td className="!pl-3">
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() => toggleRow(idx)}
                              aria-label={`选择第 ${row.lineNo} 行`}
                            />
                          </td>
                          <td className="text-ink-48 text-fine tnum">{row.lineNo}</td>
                          <td
                            className="font-semibold text-ink max-w-[150px] truncate"
                            title={row.name}
                          >
                            {row.name}
                          </td>
                          <td className="max-w-[160px]">
                            <div className="flex items-center gap-1 flex-wrap">
                              {row.platform ? (
                                <span className="tag">{row.platform}</span>
                              ) : (
                                <span className="text-ink-48 text-fine">未选平台</span>
                              )}
                              {gName && <span className="tag tag-success">{gName}</span>}
                            </div>
                          </td>
                          <td className="max-w-[180px]">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <span
                                className="truncate text-ink-80 font-mono text-fine"
                                title={
                                  row.username
                                    ? `${row.username}${row.password ? ` / ${row.password}` : ''}`
                                    : ''
                                }
                              >
                                {row.username || '—'}
                                {row.password ? (
                                  <span className="text-ink-48"> · ••••</span>
                                ) : null}
                              </span>
                              {row.faSecretKey && (
                                <span
                                  className="tag tag-warning"
                                  title={`2FA 秘钥：${row.faSecretKey}`}
                                >
                                  2FA
                                </span>
                              )}
                            </div>
                          </td>
                          <td
                            className="text-ink-60 font-mono text-micro tnum max-w-[140px] truncate"
                            title={proxyLabel}
                          >
                            {proxyLabel}
                          </td>
                          <td className="!pr-3 max-w-[150px]">
                            <div className="flex items-center gap-1 min-w-0">
                              {row.cookie && <span className="tag tag-success">Cookie</span>}
                              <span
                                className="truncate text-fine text-ink-60"
                                title={row.remark || ''}
                              >
                                {row.remark || (row.cookie ? '' : '—')}
                              </span>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </div>
      )}
    </Modal>
  );
};
