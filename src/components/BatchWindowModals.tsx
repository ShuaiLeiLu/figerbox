import React, { useState } from 'react';
import { X, Download, Upload, Plus, Trash2 } from 'lucide-react';
import { api } from '../api';
import type { BrowserProfile, Group, WindowTag } from '../types';

function downloadTextFile(filename: string, content: string, mime = 'text/csv;charset=utf-8') {
  const blob = new Blob(['\uFEFF' + content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

function escapeCsvCell(val: unknown): string {
  const s = String(val ?? '');
  if (/[",\r\n]/.test(s)) return `"${s.replace(/"/g, '""')}"`;
  return s;
}

function parseCsvRows(text: string): Record<string, string>[] {
  const clean = text.replace(/^\uFEFF/, '');
  const lines: string[] = [];
  let cur = '';
  let inQ = false;
  for (let i = 0; i < clean.length; i++) {
    const ch = clean[i];
    if (ch === '"') {
      if (inQ && clean[i + 1] === '"') {
        cur += '"';
        i++;
      } else {
        inQ = !inQ;
      }
    } else if ((ch === '\n' || ch === '\r') && !inQ) {
      if (ch === '\r' && clean[i + 1] === '\n') i++;
      if (cur.trim()) lines.push(cur);
      cur = '';
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) lines.push(cur);
  if (lines.length < 2) return [];

  const splitLine = (line: string) => {
    const out: string[] = [];
    let cell = '';
    let q = false;
    for (let i = 0; i < line.length; i++) {
      const ch = line[i];
      if (ch === '"') {
        if (q && line[i + 1] === '"') {
          cell += '"';
          i++;
        } else {
          q = !q;
        }
      } else if (ch === ',' && !q) {
        out.push(cell);
        cell = '';
      } else {
        cell += ch;
      }
    }
    out.push(cell);
    return out;
  };

  const headers = splitLine(lines[0]).map((h) => h.trim());
  return lines.slice(1).map((line) => {
    const cells = splitLine(line);
    const obj: Record<string, string> = {};
    headers.forEach((h, i) => {
      obj[h] = (cells[i] ?? '').trim();
    });
    return obj;
  });
}

// ==================== 1. Batch Create Modal ====================
export const BatchCreateModal: React.FC<{
  open: boolean;
  groups: Group[];
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}> = ({ open, groups, onClose, onSuccess, onNotify }) => {
  const [count, setCount] = useState(5);
  const [namePrefix, setNamePrefix] = useState('批量窗口');
  const [groupId, setGroupId] = useState('');
  const [osName, setOsName] = useState('Windows');
  const [proxyMode, setProxyMode] = useState('direct');
  const [platform, setPlatform] = useState('');
  const [remark, setRemark] = useState('');
  const [submitting, setSubmitting] = useState(false);

  if (!open) return null;

  const submit = async () => {
    if (count < 1 || count > 1000) return onNotify('最多一次可批量创建 1 - 1000 个窗口', 'error');
    setSubmitting(true);
    try {
      const res = await api.batchCreateBrowsers({
        count,
        namePrefix,
        groupId,
        osName,
        proxyMode,
        platform,
        remark,
      });
      onNotify(`成功批量创建 ${res.count} 个窗口`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
      <div className="w-full max-w-[480px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
        <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
          <span className="text-[14.5px] font-semibold text-[#1e293b]">批量创建窗口</span>
          <button onClick={onClose} className="text-[#94a3b8] hover:text-[#475569]">
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-5 space-y-3.5 text-[13px]">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">创建数量 (1~1000)</label>
              <input
                type="number"
                min={1}
                max={1000}
                value={count}
                onChange={(e) => setCount(Number(e.target.value) || 1)}
                className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2]"
              />
            </div>
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">窗口名称前缀</label>
              <input
                value={namePrefix}
                onChange={(e) => setNamePrefix(e.target.value)}
                placeholder="如：批量创建窗口"
                className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2]"
              />
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">目标分组</label>
              <select
                value={groupId}
                onChange={(e) => setGroupId(e.target.value)}
                className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white"
              >
                <option value="">未分组</option>
                {groups.map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.groupName}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">操作系统</label>
              <select
                value={osName}
                onChange={(e) => setOsName(e.target.value)}
                className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white"
              >
                <option value="Windows">Windows</option>
                <option value="macOS">macOS</option>
                <option value="Linux">Linux</option>
              </select>
            </div>
          </div>
          <div>
            <label className="block text-[12px] font-medium text-[#334155] mb-1">代理分配方式</label>
            <select
              value={proxyMode}
              onChange={(e) => setProxyMode(e.target.value)}
              className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white"
            >
              <option value="direct">直连模式（不分配代理）</option>
              <option value="random_unbound">从未绑定窗口的代理池随机分配</option>
              <option value="random_pool">从全部代理池随机分配</option>
            </select>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">账号平台 URL</label>
              <input
                value={platform}
                onChange={(e) => setPlatform(e.target.value)}
                placeholder="选填 https://..."
                className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2]"
              />
            </div>
            <div>
              <label className="block text-[12px] font-medium text-[#334155] mb-1">统一备注</label>
              <input
                value={remark}
                onChange={(e) => setRemark(e.target.value)}
                placeholder="选填"
                className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2]"
              />
            </div>
          </div>
        </div>
        <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
          <button onClick={onClose} className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]">
            取消
          </button>
          <button
            disabled={submitting}
            onClick={submit}
            className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8] disabled:opacity-50"
          >
            {submitting ? '创建中...' : `立即创建 ${count} 个`}
          </button>
        </div>
      </div>
    </div>
  );
};

// ==================== 2. Clone Window Modal ====================
export const CloneWindowModal: React.FC<{
  target: BrowserProfile | null;
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}> = ({ target, onClose, onSuccess, onNotify }) => {
  const [count, setCount] = useState(1);
  const [randomFp, setRandomFp] = useState(true);
  const [submitting, setSubmitting] = useState(false);

  if (!target) return null;

  const submit = async () => {
    setSubmitting(true);
    try {
      const res = await api.cloneBrowser(target.id, count, randomFp);
      onNotify(`成功克隆 ${res.count} 个窗口`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
      <div className="w-full max-w-[420px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
        <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
          <span className="text-[14.5px] font-semibold text-[#1e293b]">克隆窗口 — #{target.seq} {target.name}</span>
          <button onClick={onClose} className="text-[#94a3b8] hover:text-[#475569]"><X className="w-4 h-4" /></button>
        </div>
        <div className="p-5 space-y-4 text-[13px]">
          <div>
            <label className="block text-[12px] font-medium text-[#334155] mb-1">克隆数量 (1~100)</label>
            <input
              type="number"
              min={1}
              max={100}
              value={count}
              onChange={(e) => setCount(Number(e.target.value) || 1)}
              className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2]"
            />
          </div>
          <div>
            <label className="block text-[12px] font-medium text-[#334155] mb-1.5">指纹生成方式</label>
            <div className="grid grid-cols-2 gap-2.5">
              <button
                type="button"
                onClick={() => setRandomFp(true)}
                className={`p-2.5 rounded-[8px] border text-left ${randomFp ? 'border-[#2563eb] bg-[#eff5ff]' : 'border-[#dce4f2]'}`}
              >
                <div className="font-medium text-[#1e293b]">随机指纹</div>
                <div className="text-[11px] text-[#64748b] mt-0.5">随机生成全新 UA 与指纹参数</div>
              </button>
              <button
                type="button"
                onClick={() => setRandomFp(false)}
                className={`p-2.5 rounded-[8px] border text-left ${!randomFp ? 'border-[#2563eb] bg-[#eff5ff]' : 'border-[#dce4f2]'}`}
              >
                <div className="font-medium text-[#1e293b]">克隆指纹</div>
                <div className="text-[11px] text-[#64748b] mt-0.5">复制原窗口 UA 与指纹参数</div>
              </button>
            </div>
          </div>
        </div>
        <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
          <button onClick={onClose} className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]">取消</button>
          <button disabled={submitting} onClick={submit} className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium disabled:opacity-50">
            {submitting ? '克隆中...' : '确认克隆'}
          </button>
        </div>
      </div>
    </div>
  );
};

// ==================== 3. Batch Config & UA Modal ====================
export const BatchConfigModal: React.FC<{
  open: boolean;
  ids: string[];
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}> = ({ open, ids, onClose, onSuccess, onNotify }) => {
  const [chkOs, setChkOs] = useState(false);
  const [osName, setOsName] = useState('Windows');
  const [chkUa, setChkUa] = useState(false);
  const [uaMode, setUaMode] = useState<'random' | 'equal'>('random');
  const [customUa, setCustomUa] = useState('');
  const [chkRes, setChkRes] = useState(false);
  const [resolution, setResolution] = useState('1920x1080');
  const [chkWebrtc, setChkWebrtc] = useState(false);
  const [webRTC, setWebRTC] = useState('3');
  const [chkMute, setChkMute] = useState(false);
  const [muteAudio, setMuteAudio] = useState(true);
  const [submitting, setSubmitting] = useState(false);

  if (!open) return null;

  const submit = async () => {
    const patch: Record<string, unknown> = {};
    if (chkOs) patch.osName = osName;
    if (chkUa) {
      patch.uaMode = uaMode;
      if (uaMode === 'equal') patch.customUa = customUa;
    }
    if (chkRes) patch.resolution = resolution;
    if (chkWebrtc) patch.webRTC = webRTC;
    if (chkMute) patch.muteAudio = muteAudio;
    if (Object.keys(patch).length === 0) return onNotify('请至少勾选一项要修改的配置', 'info');
    setSubmitting(true);
    try {
      const res = await api.batchUpdateConfig(ids, patch);
      onNotify(`已批量更新 ${res.updated} 个窗口配置`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
      <div className="w-full max-w-[500px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
        <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
          <span className="text-[14.5px] font-semibold text-[#1e293b]">批量修改窗口配置（已选 {ids.length} 个）</span>
          <button onClick={onClose} className="text-[#94a3b8] hover:text-[#475569]"><X className="w-4 h-4" /></button>
        </div>
        <div className="p-5 space-y-3 text-[13px]">
          <p className="text-[12px] text-[#64748b] bg-[#f8faff] border border-[#dce7fb] rounded-lg p-2.5">
            需要对哪项进行修改，请勾选该项最左侧的勾选框，届时所有选中窗口的该项配置值将同步更新！
          </p>
          <div className="flex items-center gap-3">
            <input type="checkbox" checked={chkOs} onChange={(e) => setChkOs(e.target.checked)} className="accent-[#2563eb]" />
            <span className="w-24 text-[#334155]">操作系统</span>
            <select disabled={!chkOs} value={osName} onChange={(e) => setOsName(e.target.value)} className="flex-1 h-[32px] px-2.5 rounded border border-[#dce4f2] disabled:opacity-40">
              <option value="Windows">Windows</option>
              <option value="macOS">macOS</option>
              <option value="Linux">Linux</option>
            </select>
          </div>
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <input type="checkbox" checked={chkUa} onChange={(e) => setChkUa(e.target.checked)} className="accent-[#2563eb]" />
              <span className="w-24 text-[#334155]">批量改 UA</span>
              <select disabled={!chkUa} value={uaMode} onChange={(e) => setUaMode(e.target.value as 'random' | 'equal')} className="flex-1 h-[32px] px-2.5 rounded border border-[#dce4f2] disabled:opacity-40">
                <option value="random">随机生成新 UA</option>
                <option value="equal">统一替换为指定 UA</option>
              </select>
            </div>
            {chkUa && uaMode === 'equal' && (
              <input value={customUa} onChange={(e) => setCustomUa(e.target.value)} placeholder="输入目标 User-Agent" className="w-full h-[32px] px-3 rounded border border-[#dce4f2] text-[12px]" />
            )}
          </div>
          <div className="flex items-center gap-3">
            <input type="checkbox" checked={chkRes} onChange={(e) => setChkRes(e.target.checked)} className="accent-[#2563eb]" />
            <span className="w-24 text-[#334155]">屏幕分辨率</span>
            <select disabled={!chkRes} value={resolution} onChange={(e) => setResolution(e.target.value)} className="flex-1 h-[32px] px-2.5 rounded border border-[#dce4f2] disabled:opacity-40">
              {['1920x1080', '1600x900', '1536x864', '1440x900', '2560x1440', '1366x768'].map((r) => (
                <option key={r} value={r}>{r}</option>
              ))}
            </select>
          </div>
          <div className="flex items-center gap-3">
            <input type="checkbox" checked={chkWebrtc} onChange={(e) => setChkWebrtc(e.target.checked)} className="accent-[#2563eb]" />
            <span className="w-24 text-[#334155]">WebRTC</span>
            <select disabled={!chkWebrtc} value={webRTC} onChange={(e) => setWebRTC(e.target.value)} className="flex-1 h-[32px] px-2.5 rounded border border-[#dce4f2] disabled:opacity-40">
              <option value="3">替换（推荐）</option>
              <option value="0">允许（真实）</option>
              <option value="2">禁用</option>
            </select>
          </div>
          <div className="flex items-center gap-3">
            <input type="checkbox" checked={chkMute} onChange={(e) => setChkMute(e.target.checked)} className="accent-[#2563eb]" />
            <span className="w-24 text-[#334155]">静音模式</span>
            <select disabled={!chkMute} value={muteAudio ? '1' : '0'} onChange={(e) => setMuteAudio(e.target.value === '1')} className="flex-1 h-[32px] px-2.5 rounded border border-[#dce4f2] disabled:opacity-40">
              <option value="1">开启静音</option>
              <option value="0">允许播放声音</option>
            </select>
          </div>
        </div>
        <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
          <button onClick={onClose} className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]">取消</button>
          <button disabled={submitting} onClick={submit} className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium disabled:opacity-50">
            {submitting ? '更新中...' : '确定修改'}
          </button>
        </div>
      </div>
    </div>
  );
};

// ==================== 4. Import / Export Windows & Cookies Modal ====================
export const ImportExportModal: React.FC<{
  mode: 'none' | 'import' | 'batchUpdate' | 'export' | 'exportCookies' | 'importCookies';
  selectedIds: string[];
  groups: Group[];
  onClose: () => void;
  onSuccess: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}> = ({ mode, selectedIds, groups, onClose, onSuccess, onNotify }) => {
  const [exportScope, setExportScope] = useState<'selected' | 'seq' | 'group' | 'all'>('selected');
  const [minSeq, setMinSeq] = useState(1);
  const [maxSeq, setMaxSeq] = useState(100);
  const [groupId, setGroupId] = useState('');
  const [busy, setBusy] = useState(false);

  if (mode === 'none') return null;

  const handleDownloadTemplate = () => {
    const header = 'id,name,platform,url,username,password,tags,remark,proxyType,host,port,proxyUserName,proxyPassword,cookie';
    const sample = ',示例窗口1,https://example.com,,user01,pass123,,备注示例,noproxy,,0,,,';
    downloadTextFile('导入窗口模板.csv', `${header}\n${sample}\n`);
    onNotify('已下载 CSV/Excel 导入模板', 'success');
  };

  const handleImportFile = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const file = ev.target.files?.[0];
    if (!file) return;
    setBusy(true);
    try {
      const text = await file.text();
      const rows = parseCsvRows(text).map((r) => ({
        ...r,
        port: r.port ? Number(r.port) || 0 : 0,
      }));
      if (rows.length === 0) throw new Error('文件为空或格式不正确');
      const res = await api.importBrowsers(rows, mode === 'batchUpdate');
      onNotify(`导入完成：成功 ${res.success} 条，失败 ${res.failed} 条`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setBusy(false);
      ev.target.value = '';
    }
  };

  const handleExport = async () => {
    setBusy(true);
    try {
      if (mode === 'export') {
        const list = await api.exportBrowsers({
          mode: exportScope,
          ids: selectedIds,
          groupId,
          minSeq,
          maxSeq,
        });
        const cols = ['id', 'seq', 'name', 'groupName', 'platform', 'url', 'username', 'password', 'tags', 'remark', 'proxyType', 'host', 'port', 'proxyUserName', 'proxyPassword', 'cookie'];
        const lines = [cols.join(',')];
        for (const p of list) {
          const rec = p as unknown as Record<string, unknown>;
          lines.push(cols.map((c) => escapeCsvCell(rec[c])).join(','));
        }
        downloadTextFile(`导出窗口_${list.length}条.csv`, lines.join('\n'));
        onNotify(`已导出 ${list.length} 个窗口`, 'success');
      } else {
        const list = await api.exportBrowsersCookies({
          mode: exportScope,
          ids: selectedIds,
          groupId,
          minSeq,
          maxSeq,
        });
        const txt = list.map((x) => `=== #${x.seq} ${x.name} ===\n${x.cookie || ''}`).join('\n\n');
        downloadTextFile(`导出Cookie_${list.length}条.txt`, txt, 'text/plain;charset=utf-8');
        onNotify(`已导出 ${list.length} 个窗口 Cookie`, 'success');
      }
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setBusy(false);
    }
  };

  const handleImportCookies = async (ev: React.ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(ev.target.files || []);
    if (!files.length) return;
    setBusy(true);
    try {
      const items: { seq: number; cookie: string }[] = [];
      for (const f of files) {
        const m = f.name.match(/^(\d+)\.txt$/i);
        if (!m) continue;
        items.push({ seq: Number(m[1]), cookie: await f.text() });
      }
      if (!items.length) throw new Error('请选择以「窗口序号.txt」命名的文本文件（如 1.txt, 2.txt）');
      const res = await api.importBrowsersCookiesBatch(items);
      onNotify(`Cookie 更新成功（已更新 ${res.updated} 个窗口）`, 'success');
      onSuccess();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setBusy(false);
      ev.target.value = '';
    }
  };

  const titleMap = {
    import: '批量导入窗口',
    batchUpdate: '批量更新窗口信息',
    export: '批量导出窗口',
    exportCookies: '批量导出 Cookie',
    importCookies: '批量更新窗口 Cookie',
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
      <div className="w-full max-w-[460px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
        <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
          <span className="text-[14.5px] font-semibold text-[#1e293b]">{titleMap[mode]}</span>
          <button onClick={onClose} className="text-[#94a3b8] hover:text-[#475569]"><X className="w-4 h-4" /></button>
        </div>
        <div className="p-5 space-y-3.5 text-[13px]">
          {(mode === 'import' || mode === 'batchUpdate') && (
            <>
              <div className="text-[12px] text-[#64748b] bg-[#f8faff] border border-[#dce7fb] rounded-lg p-3 space-y-1">
                {mode === 'batchUpdate' ? (
                  <>
                    <div>1. 首先导出需要更新信息的窗口 CSV/Excel 文件；</div>
                    <div>2. 保留文件中的 <code>id</code> 列，不想更新的字段填写 <code>Skip</code>；</div>
                    <div>3. 上传修改后的文件即可批量覆盖更新（单次 ≤ 1000 条）。</div>
                  </>
                ) : (
                  <div>支持导入标准 CSV / Excel 另存 CSV 模板（单次最多 1000 条）。</div>
                )}
              </div>
              <div className="flex items-center gap-3">
                <button
                  onClick={handleDownloadTemplate}
                  className="inline-flex items-center gap-1.5 h-[34px] px-3.5 rounded-[8px] border border-[#dce4f2] text-[#334155] hover:border-[#2563eb] text-[12.5px]"
                >
                  <Download className="w-3.5 h-3.5" /> 下载导入模板
                </button>
                <label className="inline-flex items-center gap-1.5 h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[12.5px] font-medium hover:bg-[#1d4ed8] cursor-pointer">
                  <Upload className="w-3.5 h-3.5" />
                  <span>{busy ? '导入中...' : '选择 CSV 文件上传'}</span>
                  <input type="file" accept=".csv,.txt" className="hidden" onChange={handleImportFile} />
                </label>
              </div>
            </>
          )}

          {mode === 'importCookies' && (
            <>
              <div className="text-[12px] text-[#64748b] bg-[#f8faff] border border-[#dce7fb] rounded-lg p-3 space-y-1">
                <div>1. 每个窗口 Cookie 使用单独一个 txt 文件，以窗口序号命名（如 <code>1.txt</code>、<code>123.txt</code>）；</div>
                <div>2. 支持一次多选最多 100 个 txt 文件批量更新对应序号窗口的 Cookie。</div>
              </div>
              <label className="inline-flex items-center gap-1.5 h-[36px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[12.5px] font-medium hover:bg-[#1d4ed8] cursor-pointer">
                <Upload className="w-3.5 h-3.5" />
                <span>{busy ? '更新中...' : '选择序号 .txt 文件（支持多选）'}</span>
                <input type="file" accept=".txt" multiple className="hidden" onChange={handleImportCookies} />
              </label>
            </>
          )}

          {(mode === 'export' || mode === 'exportCookies') && (
            <>
              <div className="space-y-2">
                <label className="block text-[12px] font-medium text-[#334155]">导出范围</label>
                <select
                  value={exportScope}
                  onChange={(e) => setExportScope(e.target.value as 'selected' | 'seq' | 'group' | 'all')}
                  className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white"
                >
                  <option value="selected">导出选中窗口（已选 {selectedIds.length} 个）</option>
                  <option value="seq">按指定序号范围导出</option>
                  <option value="group">按指定分组导出</option>
                  <option value="all">导出全部可见窗口</option>
                </select>
              </div>
              {exportScope === 'seq' && (
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[12px] text-[#64748b] mb-1">起始序号</label>
                    <input type="number" min={1} value={minSeq} onChange={(e) => setMinSeq(Number(e.target.value) || 1)} className="w-full h-[32px] px-2.5 rounded border border-[#dce4f2]" />
                  </div>
                  <div>
                    <label className="block text-[12px] text-[#64748b] mb-1">结束序号</label>
                    <input type="number" min={1} value={maxSeq} onChange={(e) => setMaxSeq(Number(e.target.value) || 100)} className="w-full h-[32px] px-2.5 rounded border border-[#dce4f2]" />
                  </div>
                </div>
              )}
              {exportScope === 'group' && (
                <select value={groupId} onChange={(e) => setGroupId(e.target.value)} className="w-full h-[34px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white">
                  <option value="none">未分组</option>
                  {groups.map((g) => (
                    <option key={g.id} value={g.id}>{g.groupName}</option>
                  ))}
                </select>
              )}
            </>
          )}
        </div>
        <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
          <button onClick={onClose} className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]">关闭</button>
          {(mode === 'export' || mode === 'exportCookies') && (
            <button disabled={busy} onClick={handleExport} className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium disabled:opacity-50">
              {busy ? '导出中...' : '确认导出'}
            </button>
          )}
        </div>
      </div>
    </div>
  );
};

// ==================== 5. Tag Manager Modal ====================
export const TagManagerModal: React.FC<{
  open: boolean;
  tags: WindowTag[];
  onClose: () => void;
  onChanged: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}> = ({ open, tags, onClose, onChanged, onNotify }) => {
  const [name, setName] = useState('');
  const [color, setColor] = useState('#2563eb');
  const COLORS = ['#2563eb', '#16a34a', '#ea580c', '#dc2626', '#7c3aed', '#0891b2', '#db2777'];

  if (!open) return null;

  const handleAdd = async () => {
    if (!name.trim()) return onNotify('请输入标签名称', 'error');
    try {
      await api.addTag(name.trim(), color);
      setName('');
      onChanged();
      onNotify('标签创建成功', 'success');
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
      <div className="w-full max-w-[420px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
        <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
          <span className="text-[14.5px] font-semibold text-[#1e293b]">窗口标签管理</span>
          <button onClick={onClose} className="text-[#94a3b8] hover:text-[#475569]"><X className="w-4 h-4" /></button>
        </div>
        <div className="p-5 space-y-4 text-[13px]">
          <div className="flex gap-2">
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="创建新标签" className="flex-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2]" />
            <button onClick={handleAdd} className="h-[34px] px-3.5 rounded-[8px] bg-[#2563eb] text-white inline-flex items-center gap-1">
              <Plus className="w-3.5 h-3.5" /> 创建
            </button>
          </div>
          <div className="flex items-center gap-2">
            <span className="text-[12px] text-[#64748b]">颜色：</span>
            {COLORS.map((c) => (
              <button
                key={c}
                onClick={() => setColor(c)}
                className={`w-5 h-5 rounded-full border-2 ${color === c ? 'border-[#1e293b] scale-110' : 'border-transparent'}`}
                style={{ backgroundColor: c }}
              />
            ))}
          </div>
          <div className="max-h-48 overflow-auto space-y-1.5">
            {tags.length === 0 ? (
              <div className="text-center py-6 text-[12px] text-[#94a3b8]">暂无标签</div>
            ) : (
              tags.map((t) => (
                <div key={t.id} className="flex items-center justify-between px-3 py-1.5 rounded-lg bg-[#f8fafc] border border-[#edf2fa]">
                  <span className="inline-flex items-center gap-2">
                    <span className="w-2.5 h-2.5 rounded-full" style={{ backgroundColor: t.color }} />
                    <span className="text-[#1e293b]">{t.name}</span>
                  </span>
                  <button
                    onClick={async () => {
                      await api.deleteTag(t.id);
                      onChanged();
                    }}
                    className="text-red-500 hover:text-red-700"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
