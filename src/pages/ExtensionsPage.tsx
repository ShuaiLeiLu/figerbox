import React, { useCallback, useEffect, useState } from 'react';
import {
  Puzzle,
  FolderOpen,
  Globe,
  Search,
  RefreshCw,
  Settings,
  Trash2,
  X,
  Loader2,
  Pin,
} from 'lucide-react';
import { api } from '../api';
import type { BrowserProfile, ExtensionItem, Group, UserAccount } from '../types';

interface ExtensionsPageProps {
  currentUser: UserAccount;
  groups: Group[];
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const ExtensionsPage: React.FC<ExtensionsPageProps> = ({ currentUser, groups, onNotify }) => {
  const [list, setList] = useState<ExtensionItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [keyword, setKeyword] = useState('');
  const [statusFilter, setStatusFilter] = useState<'all' | '1' | '0'>('all');

  // Add Local Extension Modal
  const [localModalOpen, setLocalModalOpen] = useState(false);
  const [localDir, setLocalDir] = useState('');
  const [localMeta, setLocalMeta] = useState({
    name: '',
    version: '',
    description: '',
    iconData: '',
    packageBase64: '',
  });
  const [inspectingLocal, setInspectingLocal] = useState(false);

  // Add Chrome Web Store Extension Modal
  const [storeModalOpen, setStoreModalOpen] = useState(false);
  const [storeUrl, setStoreUrl] = useState('');
  const [storeMeta, setStoreMeta] = useState<{
    name: string;
    version: string;
    description: string;
    iconData: string;
    chromeExtId: string;
    localPath: string;
    packageBase64: string;
  } | null>(null);
  const [detectingStore, setDetectingStore] = useState(false);

  // Extension Settings Modal (1:1 BitBrowser extensionsSetting.vue)
  const [settingExt, setSettingExt] = useState<ExtensionItem | null>(null);
  const [settingScope, setSettingScope] = useState<'all' | 'selected'>('all');
  const [settingPinMode, setSettingPinMode] = useState<number>(0);
  const [settingGroupIds, setSettingGroupIds] = useState<string[]>([]);
  const [settingBrowserIds, setSettingBrowserIds] = useState<string[]>([]);
  const [allBrowsers, setAllBrowsers] = useState<BrowserProfile[]>([]);

  const [saving, setSaving] = useState(false);

  const canManage =
    currentUser.userType <= 2 || currentUser.permissions.includes('extensions:manage');

  const loadList = useCallback(async () => {
    setLoading(true);
    try {
      const res = await api.listExtensions({
        keyword: keyword.trim() || undefined,
        status: statusFilter === 'all' ? null : Number(statusFilter),
      });
      setList(res || []);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setLoading(false);
    }
  }, [keyword, statusFilter, onNotify]);

  useEffect(() => {
    loadList();
  }, [loadList]);

  const handlePickLocalDir = async () => {
    if (!window.bitElectron?.selectDirectory || !window.bitElectron?.inspectExtensionDir) {
      return onNotify('请在客户端中操作', 'error');
    }
    const dir = await window.bitElectron.selectDirectory();
    if (!dir) return;
    setInspectingLocal(true);
    try {
      const info = await window.bitElectron.inspectExtensionDir(dir);
      setLocalDir(dir);
      setLocalMeta({
        name: info.name || '',
        version: info.version || '1.0.0',
        description: info.description || '',
        iconData: info.iconData || '',
        packageBase64: info.packageBase64 || '',
      });
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setInspectingLocal(false);
    }
  };

  const handleSaveLocal = async () => {
    if (!localDir) return onNotify('请点击上方按钮选择扩展目录', 'error');
    if (!localMeta.name.trim()) return onNotify('请输入扩展名称', 'error');
    setSaving(true);
    try {
      await api.addExtension({
        name: localMeta.name.trim(),
        version: localMeta.version.trim() || '1.0.0',
        description: localMeta.description.trim(),
        iconData: localMeta.iconData,
        sourceType: 'local',
        localPath: localDir,
        packageBase64: localMeta.packageBase64,
      });
      setLocalModalOpen(false);
      setLocalDir('');
      setLocalMeta({ name: '', version: '', description: '', iconData: '', packageBase64: '' });
      onNotify('上传成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const handleDetectStore = async () => {
    if (!storeUrl.trim()) return onNotify('请输入Chrome应用商店扩展程序详情页面对应的URL', 'error');
    if (!window.bitElectron?.fetchStoreExtension) {
      return onNotify('请在客户端中操作', 'error');
    }
    setDetectingStore(true);
    setStoreMeta(null);
    try {
      const info = await window.bitElectron.fetchStoreExtension(storeUrl.trim());
      setStoreMeta(info);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setDetectingStore(false);
    }
  };

  const handleSaveStore = async () => {
    if (!storeMeta) return onNotify('请识别正确后再进行添加', 'error');
    setSaving(true);
    try {
      await api.addExtension({
        name: storeMeta.name,
        version: storeMeta.version,
        description: storeMeta.description,
        iconData: storeMeta.iconData,
        sourceType: 'store',
        storeUrl: storeUrl.trim(),
        chromeExtId: storeMeta.chromeExtId,
        localPath: storeMeta.localPath,
        packageBase64: storeMeta.packageBase64,
      });
      setStoreModalOpen(false);
      setStoreUrl('');
      setStoreMeta(null);
      onNotify('保存成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const handleToggle = async (ext: ExtensionItem) => {
    if (!canManage) return onNotify('无操作权限，联系主账号授权！', 'error');
    const next = !ext.enabled;
    const msg = next ? '确认启用此扩展吗？' : '确认要为所有浏览器移除此扩展吗？';
    if (!window.confirm(msg)) return;
    try {
      await api.toggleExtension(ext.id, next);
      onNotify(next ? '扩展已启用' : '扩展已停用', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const openSettings = async (ext: ExtensionItem) => {
    setSettingExt(ext);
    setSettingScope(ext.scope === 'selected' ? 'selected' : 'all');
    setSettingPinMode(ext.pinMode || 0);
    setSettingGroupIds(ext.targetGroupIds || []);
    setSettingBrowserIds(ext.targetBrowserIds || []);
    try {
      const res = await api.listBrowsers({ page: 0, pageSize: 500 });
      setAllBrowsers(res.list || []);
    } catch {
      setAllBrowsers([]);
    }
  };

  const handleSaveSettings = async () => {
    if (!settingExt) return;
    setSaving(true);
    try {
      await api.updateExtensionSettings({
        id: settingExt.id,
        scope: settingScope,
        pinMode: settingPinMode,
        targetBrowserIds: settingScope === 'selected' ? settingBrowserIds : [],
        targetGroupIds: settingScope === 'selected' ? settingGroupIds : [],
      });
      setSettingExt(null);
      onNotify('保存成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (ext: ExtensionItem) => {
    if (!window.confirm(`确定要删除扩展「${ext.name}」吗？`)) return;
    try {
      await api.deleteExtension(ext.id);
      onNotify('删除成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  return (
    <div className="h-full flex flex-col bg-white rounded-[14px] border border-white shadow-[0_2px_18px_rgba(30,64,175,0.06)] overflow-hidden">
      {/* Header */}
      <div className="px-5 pt-4 pb-3 border-b border-[#f0f4fa] flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <h2 className="text-[15px] font-semibold text-[#1e293b] mr-1">扩展中心</h2>
          {canManage && (
            <>
              <button
                onClick={() => {
                  setLocalDir('');
                  setLocalMeta({ name: '', version: '', description: '', iconData: '', packageBase64: '' });
                  setLocalModalOpen(true);
                }}
                className="inline-flex items-center gap-1.5 h-[34px] px-3.5 rounded-[8px] bg-gradient-to-b from-[#3378ff] to-[#1e5ef3] text-white text-[12.5px] font-medium hover:from-[#2b6ff5] hover:to-[#1852dc] shadow-[0_2px_8px_rgba(37,99,235,0.22)] transition"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>添加本地扩展</span>
              </button>
              <button
                onClick={() => {
                  setStoreUrl('');
                  setStoreMeta(null);
                  setStoreModalOpen(true);
                }}
                className="inline-flex items-center gap-1.5 h-[34px] px-3.5 rounded-[8px] border border-[#dce4f2] bg-white text-[#334155] text-[12.5px] font-medium hover:border-[#2563eb] hover:text-[#2563eb] transition"
              >
                <Globe className="w-3.5 h-3.5" />
                <span>添加Chrome扩展</span>
              </button>
            </>
          )}
        </div>

        <div className="flex items-center gap-2 text-[12px]">
          <select
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value as 'all' | '1' | '0')}
            className="h-[32px] px-2.5 rounded-[8px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
          >
            <option value="all">全部状态</option>
            <option value="1">已启用</option>
            <option value="0">未启用</option>
          </select>
          <div className="relative">
            <input
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && loadList()}
              placeholder="搜索扩展名称"
              className="h-[32px] w-48 pl-3 pr-8 rounded-[8px] border border-[#dce4f2] bg-white text-[#334155] outline-none focus:border-[#2563eb]"
            />
            <button
              onClick={loadList}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-[#94a3b8] hover:text-[#2563eb]"
            >
              <Search className="w-3.5 h-3.5" />
            </button>
          </div>
          <button
            onClick={loadList}
            title="刷新"
            className="w-8 h-8 flex items-center justify-center rounded-[8px] border border-[#dce4f2] text-[#64748b] hover:text-[#2563eb] hover:border-[#2563eb]"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </div>
      </div>

      {/* Extensions Card Grid */}
      <div className="flex-1 overflow-auto p-5">
        {list.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-[#94a3b8] gap-3">
            <div className="w-14 h-14 rounded-2xl bg-[#f1f6ff] flex items-center justify-center text-[#2563eb]">
              <Puzzle className="w-7 h-7" />
            </div>
            <div className="text-[14px] text-[#64748b]">暂未添加任何扩展</div>
            <div className="text-[12px] text-[#94a3b8]">
              支持上传本地 Chrome 扩展目录（含 manifest.json）或直接粘贴 Chrome 应用商店链接自动识别下载
            </div>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {list.map((ext) => (
              <div
                key={ext.id}
                className="rounded-[12px] border border-[#e6edf8] bg-[#fcfdff] p-4 flex flex-col justify-between hover:border-[#b9d0fb] hover:shadow-[0_4px_14px_rgba(37,99,235,0.08)] transition"
              >
                <div className="flex items-start gap-3">
                  <div className="w-11 h-11 rounded-[10px] bg-[#eef4ff] border border-[#dce7fb] shrink-0 flex items-center justify-center overflow-hidden">
                    {ext.iconData ? (
                      <img src={ext.iconData} alt={ext.name} className="w-9 h-9 object-contain" />
                    ) : (
                      <Puzzle className="w-5 h-5 text-[#2563eb]" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-2">
                      <h3 className="text-[13.5px] font-semibold text-[#1e293b] truncate" title={ext.name}>
                        {ext.name}
                      </h3>
                      <button
                        onClick={() => handleToggle(ext)}
                        className={`relative w-9 h-5 rounded-full transition-colors shrink-0 ${
                          ext.enabled ? 'bg-[#2563eb]' : 'bg-[#cbd5e1]'
                        }`}
                        title={ext.enabled ? '已启用' : '未启用'}
                      >
                        <span
                          className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform ${
                            ext.enabled ? 'translate-x-4.5 left-0' : 'translate-x-0.5 left-0'
                          }`}
                        />
                      </button>
                    </div>
                    <div className="mt-1 flex items-center gap-1.5 flex-wrap text-[11px]">
                      <span className="px-1.5 py-0.5 rounded bg-slate-100 text-[#64748b] font-mono">
                        v{ext.version}
                      </span>
                      <span className="px-1.5 py-0.5 rounded bg-[#eff5ff] text-[#2563eb]">
                        {ext.scope === 'selected'
                          ? `指定范围 (${ext.targetGroupIds.length}组/${ext.targetBrowserIds.length}窗)`
                          : '所有窗口'}
                      </span>
                      {ext.pinMode === 1 && (
                        <span className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded bg-emerald-50 text-emerald-700">
                          <Pin className="w-2.5 h-2.5" /> 固定工具栏
                        </span>
                      )}
                    </div>
                    <p
                      className="mt-2 text-[12px] text-[#64748b] line-clamp-2 min-h-[34px]"
                      title={ext.description}
                    >
                      {ext.description || '自定义 Chrome 扩展插件'}
                    </p>
                  </div>
                </div>

                <div className="mt-3 pt-2.5 border-t border-[#eff4fb] flex items-center justify-between text-[11.5px] text-[#94a3b8]">
                  <span className="truncate">上传人：{ext.uploaderName || '-'}</span>
                  {canManage && (
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        onClick={() => openSettings(ext)}
                        className="inline-flex items-center gap-1 text-[#2563eb] hover:underline"
                      >
                        <Settings className="w-3.5 h-3.5" />
                        <span>设置</span>
                      </button>
                      <button
                        onClick={() => handleDelete(ext)}
                        className="inline-flex items-center gap-1 text-red-500 hover:underline"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        <span>删除</span>
                      </button>
                    </div>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Add Local Extension Modal */}
      {localModalOpen && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[500px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
              <span className="text-[14.5px] font-semibold text-[#1e293b]">添加本地扩展</span>
              <button onClick={() => setLocalModalOpen(false)} className="text-[#94a3b8] hover:text-[#475569]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3.5 text-[13px]">
              <p className="text-[12px] text-[#64748b] bg-[#f8faff] border border-[#e4ecfb] rounded-lg p-2.5 leading-relaxed">
                温馨提示：标准的 Chrome 扩展文件夹中包含一个 <code>manifest.json</code> 文件，请选择 <code>manifest.json</code> 所在的根目录文件夹。
              </p>
              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-1">扩展文件目录</label>
                <div className="flex gap-2">
                  <input
                    readOnly
                    value={localDir}
                    placeholder="请选择扩展目录文件夹"
                    className="flex-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] bg-[#f8fafc] text-[#475569] text-[12px]"
                  />
                  <button
                    onClick={handlePickLocalDir}
                    disabled={inspectingLocal}
                    className="h-[34px] px-3 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12.5px] font-medium hover:bg-[#e0ecff] inline-flex items-center gap-1.5"
                  >
                    {inspectingLocal && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                    <span>选择扩展目录</span>
                  </button>
                </div>
              </div>
              <div className="grid grid-cols-3 gap-3">
                <div className="col-span-2">
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1">扩展名称</label>
                  <input
                    value={localMeta.name}
                    onChange={(e) => setLocalMeta({ ...localMeta, name: e.target.value })}
                    placeholder="自动识别扩展名称"
                    className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2] outline-none focus:border-[#2563eb]"
                  />
                </div>
                <div>
                  <label className="block text-[12.5px] font-medium text-[#334155] mb-1">扩展版本</label>
                  <input
                    value={localMeta.version}
                    onChange={(e) => setLocalMeta({ ...localMeta, version: e.target.value })}
                    placeholder="自动识别"
                    className="w-full h-[34px] px-3 rounded-[8px] border border-[#dce4f2] outline-none focus:border-[#2563eb]"
                  />
                </div>
              </div>
              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-1">扩展描述</label>
                <textarea
                  rows={2}
                  value={localMeta.description}
                  onChange={(e) => setLocalMeta({ ...localMeta, description: e.target.value })}
                  placeholder="选填，扩展用途说明"
                  className="w-full p-2.5 rounded-[8px] border border-[#dce4f2] outline-none focus:border-[#2563eb] text-[12.5px]"
                />
              </div>
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setLocalModalOpen(false)}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                disabled={saving || !localDir}
                onClick={handleSaveLocal}
                className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8] disabled:opacity-50"
              >
                {saving ? '上传中...' : '确定添加'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Add Chrome Web Store Extension Modal */}
      {storeModalOpen && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[500px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
              <span className="text-[14.5px] font-semibold text-[#1e293b]">识别Chrome商店扩展</span>
              <button onClick={() => setStoreModalOpen(false)} className="text-[#94a3b8] hover:text-[#475569]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3.5 text-[13px]">
              <p className="text-[12px] text-[#64748b] bg-[#f8faff] border border-[#e4ecfb] rounded-lg p-2.5 leading-relaxed">
                温馨提示：输入 Google Chrome 应用商店指定扩展的详情页面 URL，自动识别并下载解压扩展。
              </p>
              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-1">扩展详情 URL</label>
                <div className="flex gap-2">
                  <input
                    value={storeUrl}
                    onChange={(e) => setStoreUrl(e.target.value)}
                    placeholder="https://chromewebstore.google.com/detail/..."
                    className="flex-1 h-[34px] px-3 rounded-[8px] border border-[#dce4f2] outline-none focus:border-[#2563eb] text-[12.5px]"
                  />
                  <button
                    onClick={handleDetectStore}
                    disabled={detectingStore}
                    className="h-[34px] px-3.5 rounded-[8px] bg-[#eff5ff] text-[#2563eb] text-[12.5px] font-medium hover:bg-[#e0ecff] inline-flex items-center gap-1.5"
                  >
                    {detectingStore && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                    <span>识别</span>
                  </button>
                </div>
              </div>
              {storeMeta && (
                <div className="rounded-[10px] border border-emerald-200 bg-emerald-50/50 p-3 flex items-start gap-3">
                  {storeMeta.iconData ? (
                    <img src={storeMeta.iconData} alt="" className="w-10 h-10 rounded-lg object-contain" />
                  ) : (
                    <Puzzle className="w-8 h-8 text-[#2563eb]" />
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="font-semibold text-[#1e293b]">
                      {storeMeta.name} <span className="text-[11px] font-mono text-[#64748b]">v{storeMeta.version}</span>
                    </div>
                    <div className="text-[12px] text-[#64748b] mt-0.5 line-clamp-2">{storeMeta.description}</div>
                  </div>
                </div>
              )}
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setStoreModalOpen(false)}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                disabled={saving || !storeMeta}
                onClick={handleSaveStore}
                className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8] disabled:opacity-50"
              >
                {saving ? '保存中...' : '确定添加'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Extension Scope & Pin Settings Modal (1:1 BitBrowser extensionsSetting.vue) */}
      {settingExt && (
        <div className="fixed inset-0 z-50 bg-black/35 flex items-center justify-center p-4">
          <div className="w-full max-w-[540px] rounded-[12px] bg-white shadow-xl border border-[#e2e8f0] overflow-hidden">
            <div className="px-5 py-3.5 border-b border-[#f1f5f9] flex items-center justify-between">
              <span className="text-[14.5px] font-semibold text-[#1e293b]">
                设置扩展开启方式 — {settingExt.name}
              </span>
              <button onClick={() => setSettingExt(null)} className="text-[#94a3b8] hover:text-[#475569]">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-4 text-[13px] max-h-[70vh] overflow-auto">
              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-2">开启范围</label>
                <div className="grid grid-cols-2 gap-3">
                  <button
                    type="button"
                    onClick={() => setSettingScope('all')}
                    className={`p-3 rounded-[10px] border text-left transition ${
                      settingScope === 'all'
                        ? 'border-[#2563eb] bg-[#eff5ff]'
                        : 'border-[#e2e8f0] hover:border-[#cbd5e1]'
                    }`}
                  >
                    <div className="font-semibold text-[#1e293b]">所有窗口</div>
                    <div className="text-[11.5px] text-[#64748b] mt-0.5">所有窗口均会开启此扩展</div>
                  </button>
                  <button
                    type="button"
                    onClick={() => setSettingScope('selected')}
                    className={`p-3 rounded-[10px] border text-left transition ${
                      settingScope === 'selected'
                        ? 'border-[#2563eb] bg-[#eff5ff]'
                        : 'border-[#e2e8f0] hover:border-[#cbd5e1]'
                    }`}
                  >
                    <div className="font-semibold text-[#1e293b]">指定窗口</div>
                    <div className="text-[11.5px] text-[#64748b] mt-0.5">手动选择指定窗口或分组开启</div>
                  </button>
                </div>
              </div>

              {settingScope === 'selected' && (
                <div className="space-y-3 pt-1">
                  <div>
                    <div className="text-[12px] font-medium text-[#475569] mb-1.5">
                      指定分组（已选 {settingGroupIds.length}）
                    </div>
                    <div className="flex flex-wrap gap-1.5 max-h-28 overflow-auto p-2 rounded-lg border border-[#e2e8f0] bg-[#fafcff]">
                      {groups.length === 0 ? (
                        <span className="text-[12px] text-[#94a3b8]">暂无分组</span>
                      ) : (
                        groups.map((g) => {
                          const checked = settingGroupIds.includes(g.id);
                          return (
                            <label
                              key={g.id}
                              className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] cursor-pointer border ${
                                checked
                                  ? 'bg-[#eff5ff] border-[#2563eb] text-[#2563eb]'
                                  : 'bg-white border-[#dce4f2] text-[#475569]'
                              }`}
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() =>
                                  setSettingGroupIds((prev) =>
                                    checked ? prev.filter((x) => x !== g.id) : [...prev, g.id]
                                  )
                                }
                                className="accent-[#2563eb]"
                              />
                              <span>{g.groupName}</span>
                            </label>
                          );
                        })
                      )}
                    </div>
                  </div>
                  <div>
                    <div className="text-[12px] font-medium text-[#475569] mb-1.5">
                      指定窗口（已选 {settingBrowserIds.length}）
                    </div>
                    <div className="max-h-36 overflow-auto p-2 rounded-lg border border-[#e2e8f0] bg-[#fafcff] space-y-1">
                      {allBrowsers.length === 0 ? (
                        <span className="text-[12px] text-[#94a3b8]">暂无窗口</span>
                      ) : (
                        allBrowsers.map((b) => {
                          const checked = settingBrowserIds.includes(b.id);
                          return (
                            <label
                              key={b.id}
                              className="flex items-center gap-2 px-2 py-1 rounded hover:bg-white text-[12px] cursor-pointer"
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() =>
                                  setSettingBrowserIds((prev) =>
                                    checked ? prev.filter((x) => x !== b.id) : [...prev, b.id]
                                  )
                                }
                                className="accent-[#2563eb]"
                              />
                              <span className="font-mono text-[#64748b]">#{b.seq}</span>
                              <span className="text-[#1e293b] truncate">{b.name}</span>
                            </label>
                          );
                        })
                      )}
                    </div>
                  </div>
                </div>
              )}

              <div>
                <label className="block text-[12.5px] font-medium text-[#334155] mb-1.5">固定到工具栏</label>
                <div className="space-y-1.5 text-[12.5px]">
                  {[
                    { val: 0, label: '在每个浏览器的扩展程序中设置' },
                    { val: 1, label: '始终固定到工具栏' },
                    { val: 2, label: '始终不固定到工具栏' },
                  ].map((opt) => (
                    <label key={opt.val} className="flex items-center gap-2 cursor-pointer text-[#334155]">
                      <input
                        type="radio"
                        name="pinMode"
                        checked={settingPinMode === opt.val}
                        onChange={() => setSettingPinMode(opt.val)}
                        className="accent-[#2563eb]"
                      />
                      <span>{opt.label}</span>
                    </label>
                  ))}
                </div>
              </div>
            </div>
            <div className="px-5 py-3 bg-[#f8fafc] border-t border-[#f1f5f9] flex justify-end gap-2">
              <button
                onClick={() => setSettingExt(null)}
                className="h-[34px] px-4 rounded-[8px] border border-[#dce4f2] bg-white text-[#475569] text-[13px]"
              >
                取消
              </button>
              <button
                disabled={saving}
                onClick={handleSaveSettings}
                className="h-[34px] px-4 rounded-[8px] bg-[#2563eb] text-white text-[13px] font-medium hover:bg-[#1d4ed8] disabled:opacity-50"
              >
                {saving ? '保存中...' : '保存设置'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
