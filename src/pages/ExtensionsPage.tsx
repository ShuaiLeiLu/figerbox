import { desktopHost } from '../desktopHost';
import React, { useCallback, useEffect, useState } from 'react';
import { FolderOpen, Globe, Loader2, Pin, Puzzle } from 'lucide-react';
import {
  confirmDialog,
  EmptyState,
  Field,
  Modal,
  PageHeader,
  RefreshButton,
  SearchBox,
  Segment,
  Switch,
} from '../components/ui';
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
    if (!desktopHost?.selectDirectory || !desktopHost?.inspectExtensionDir) {
      return onNotify('请在客户端中操作', 'error');
    }
    setInspectingLocal(true);
    try {
      const dir = await desktopHost.selectDirectory();
      if (!dir) return;
      const info = await desktopHost.inspectExtensionDir(dir);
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
      onNotify(localMeta.packageBase64 ? '扩展已上传' : '已保存本机扩展目录，扩展包未上传', localMeta.packageBase64 ? 'success' : 'info');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const handleDetectStore = async () => {
    if (!storeUrl.trim()) return onNotify('请输入Chrome应用商店扩展程序详情页面对应的URL', 'error');
    if (!desktopHost?.fetchStoreExtension) {
      return onNotify('请在客户端中操作', 'error');
    }
    setDetectingStore(true);
    setStoreMeta(null);
    try {
      const info = await desktopHost.fetchStoreExtension(storeUrl.trim());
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
    const ok = await confirmDialog({
      title: next ? `启用「${ext.name}」` : `停用「${ext.name}」`,
      message: next ? '确认启用此扩展吗？' : '确认要为所有浏览器移除此扩展吗？',
      confirmText: next ? '启用' : '停用',
      danger: !next,
    });
    if (!ok) return;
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
    const ok = await confirmDialog({
      title: `删除扩展「${ext.name}」`,
      message: '确定要删除这个扩展吗？',
      confirmText: '删除',
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteExtension(ext.id);
      onNotify('删除成功', 'success');
      await loadList();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  return (
    <div className="page">
      <PageHeader title="扩展中心">
        {canManage && (
          <>
            <button
              onClick={() => {
                setStoreUrl('');
                setStoreMeta(null);
                setStoreModalOpen(true);
              }}
              className="btn btn-pearl"
            >
              <Globe className="w-4 h-4" />
              <span>从商店添加</span>
            </button>
            <button
              onClick={() => {
                setLocalDir('');
                setLocalMeta({ name: '', version: '', description: '', iconData: '', packageBase64: '' });
                setLocalModalOpen(true);
              }}
              className="btn btn-primary"
            >
              <FolderOpen className="w-4 h-4" />
              <span>添加本地扩展</span>
            </button>
          </>
        )}
      </PageHeader>

      <div className="toolbar">
        <div className="flex items-center gap-2 flex-wrap">
          <SearchBox value={keyword} onChange={setKeyword} onSearch={loadList} placeholder="搜索扩展名称" />
          <Segment
            label="启用状态"
            value={statusFilter}
            onChange={setStatusFilter}
            options={[
              ['all', '全部'],
              ['1', '已启用'],
              ['0', '未启用'],
            ]}
          />
        </div>
        <RefreshButton loading={loading} onClick={loadList} />
      </div>

      {/* Extensions Card Grid */}
      <div className="flex-1 overflow-auto p-6 bg-parchment">
        {list.length === 0 ? (
          <EmptyState
            icon={Puzzle}
            title="还没有扩展"
            description="可以上传本地 Chrome 扩展目录（含 manifest.json），也可以粘贴 Chrome 应用商店链接自动下载。"
          />
        ) : (
          <div className="max-w-[1280px] mx-auto grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {list.map((ext) => (
              <div
                key={ext.id}
                className="hig-card p-5 flex flex-col justify-between hover:shadow-card-hover transition-shadow"
              >
                <div className="flex items-start gap-3.5">
                  <div className="w-11 h-11 rounded-md bg-parchment border border-black/[0.06] shrink-0 flex items-center justify-center overflow-hidden">
                    {ext.iconData ? (
                      <img src={ext.iconData} alt={ext.name} className="w-9 h-9 object-contain" />
                    ) : (
                      <Puzzle className="w-5 h-5 text-primary" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-2">
                      <h3 className="text-body font-semibold text-ink truncate" title={ext.name}>
                        {ext.name}
                      </h3>
                      <Switch
                        checked={ext.enabled}
                        onChange={() => handleToggle(ext)}
                        label={ext.enabled ? '已启用，点击停用' : '未启用，点击启用'}
                      />
                    </div>
                    <div className="mt-1 flex items-center gap-1.5 flex-wrap text-fine">
                      <span className="tag">
                        v{ext.version}
                      </span>
                      <span className="tag">
                        {ext.scope === 'selected'
                          ? `指定范围 (${ext.targetGroupIds.length}组/${ext.targetBrowserIds.length}窗)`
                          : '所有窗口'}
                      </span>
                      {ext.pinMode === 1 && (
                        <span className="tag tag-success">
                          <Pin className="w-2.5 h-2.5" /> 固定工具栏
                        </span>
                      )}
                    </div>
                    <p
                      className="mt-2 text-fine text-ink-60 line-clamp-2 min-h-[34px]"
                      title={ext.description}
                    >
                      {ext.description || '自定义 Chrome 扩展插件'}
                    </p>
                  </div>
                </div>

                <div className="mt-3 pt-2.5 border-t border-divider flex items-center justify-between text-fine text-ink-60">
                  <span className="truncate">上传人：{ext.uploaderName || '-'}</span>
                  {canManage && (
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        onClick={() => openSettings(ext)}
                        className="link"
                      >
                        <span>设置</span>
                      </button>
                      <button
                        onClick={() => handleDelete(ext)}
                        className="link-danger"
                      >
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
        <Modal
          title="添加本地扩展"
          width={500}
          onClose={() => setLocalModalOpen(false)}
          bodyClassName="space-y-3.5"
          footer={<>
            <button
              onClick={() => setLocalModalOpen(false)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              disabled={saving || !localDir}
              onClick={handleSaveLocal}
              className="btn btn-primary"
            >
              {saving ? '上传中...' : '确定添加'}
            </button>
          </>}
        >
          <p className="panel !py-2.5 text-fine text-ink-60 leading-relaxed">
            温馨提示：标准的 Chrome 扩展文件夹中包含一个 <code>manifest.json</code> 文件，请选择 <code>manifest.json</code> 所在的根目录文件夹。
          </p>
          <Field label="扩展文件目录">
            <div className="flex gap-2">
              <input
                readOnly
                value={localDir}
                placeholder="请选择扩展目录文件夹"
                className="field flex-1"
              />
              <button
                onClick={handlePickLocalDir}
                disabled={inspectingLocal}
                className="btn btn-pearl"
              >
                {inspectingLocal && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                <span>选择扩展目录</span>
              </button>
            </div>
          </Field>
          <div className="grid grid-cols-3 gap-3">
            <Field label="扩展名称" className="col-span-2">
              <input
                value={localMeta.name}
                onChange={(e) => setLocalMeta({ ...localMeta, name: e.target.value })}
                placeholder="自动识别扩展名称"
                className="field w-full"
              />
            </Field>
            <Field label="扩展版本">
              <input
                value={localMeta.version}
                onChange={(e) => setLocalMeta({ ...localMeta, version: e.target.value })}
                placeholder="自动识别"
                className="field w-full"
              />
            </Field>
          </div>
          <Field label="扩展描述">
            <textarea
              rows={2}
              value={localMeta.description}
              onChange={(e) => setLocalMeta({ ...localMeta, description: e.target.value })}
              placeholder="选填，扩展用途说明"
              className="field w-full"
            />
          </Field>
        </Modal>
      )}

      {/* Add Chrome Web Store Extension Modal */}
      {storeModalOpen && (
        <Modal
          title="识别Chrome商店扩展"
          width={500}
          onClose={() => setStoreModalOpen(false)}
          bodyClassName="space-y-3.5"
          footer={<>
            <button
              onClick={() => setStoreModalOpen(false)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              disabled={saving || !storeMeta}
              onClick={handleSaveStore}
              className="btn btn-primary"
            >
              {saving ? '保存中...' : '确定添加'}
            </button>
          </>}
        >
          <p className="panel !py-2.5 text-fine text-ink-60 leading-relaxed">
            温馨提示：输入 Google Chrome 应用商店指定扩展的详情页面 URL，自动识别并下载解压扩展。
          </p>
          <Field label="扩展详情 URL">
            <div className="flex gap-2">
              <input
                value={storeUrl}
                onChange={(e) => setStoreUrl(e.target.value)}
                placeholder="https://chromewebstore.google.com/detail/..."
                className="field flex-1"
              />
              <button
                onClick={handleDetectStore}
                disabled={detectingStore}
                className="btn btn-pearl"
              >
                {detectingStore && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                <span>识别</span>
              </button>
            </div>
          </Field>
          {storeMeta && (
            <div className="rounded-sm border border-hairline bg-success-soft p-3 flex items-start gap-3">
              {storeMeta.iconData ? (
                <img src={storeMeta.iconData} alt="" className="w-10 h-10 rounded-sm object-contain" />
              ) : (
                <Puzzle className="w-8 h-8 text-primary" />
              )}
              <div className="min-w-0 flex-1">
                <div className="font-semibold text-ink">
                  {storeMeta.name} <span className="text-fine tnum text-ink-60">v{storeMeta.version}</span>
                </div>
                <div className="text-fine text-ink-60 mt-0.5 line-clamp-2">{storeMeta.description}</div>
              </div>
            </div>
          )}
        </Modal>
      )}

      {/* Extension Scope & Pin Settings Modal (1:1 BitBrowser extensionsSetting.vue) */}
      {settingExt && (
        <Modal
          title={`设置扩展开启方式 — ${settingExt.name}`}
          width={540}
          onClose={() => setSettingExt(null)}
          bodyClassName="space-y-4"
          footer={<>
            <button
              onClick={() => setSettingExt(null)}
              className="btn btn-pearl"
            >
              取消
            </button>
            <button
              disabled={saving}
              onClick={handleSaveSettings}
              className="btn btn-primary"
            >
              {saving ? '保存中...' : '保存设置'}
            </button>
          </>}
        >
          <Field label="开启范围">
            <div className="grid grid-cols-2 gap-3">
              <button
                type="button"
                onClick={() => setSettingScope('all')}
                className={`p-3 rounded-md border text-left transition-all ${
                  settingScope === 'all'
                    ? 'border-primary bg-primary-soft shadow-xs'
                    : 'border-black/[0.08] bg-canvas hover:border-black/[0.15]'
                }`}
              >
                <div className={`font-semibold ${settingScope === 'all' ? 'text-primary' : 'text-ink'}`}>所有窗口</div>
                <div className="text-fine text-ink-60 mt-0.5">所有窗口均会开启此扩展</div>
              </button>
              <button
                type="button"
                onClick={() => setSettingScope('selected')}
                className={`p-3 rounded-md border text-left transition-all ${
                  settingScope === 'selected'
                    ? 'border-primary bg-primary-soft shadow-xs'
                    : 'border-black/[0.08] bg-canvas hover:border-black/[0.15]'
                }`}
              >
                <div className={`font-semibold ${settingScope === 'selected' ? 'text-primary' : 'text-ink'}`}>指定窗口</div>
                <div className="text-fine text-ink-60 mt-0.5">手动选择指定窗口或分组开启</div>
              </button>
            </div>
          </Field>

          {settingScope === 'selected' && (
            <div className="space-y-3 pt-1">
              <div>
                <div className="text-fine font-semibold text-ink-80 mb-1.5">
                  指定分组（已选 {settingGroupIds.length}）
                </div>
                <div className="flex flex-wrap gap-1.5 max-h-28 overflow-auto p-2.5 rounded-md border border-black/[0.06] bg-parchment/80">
                  {groups.length === 0 ? (
                    <span className="text-fine text-ink-60">暂无分组</span>
                  ) : (
                    groups.map((g) => {
                      const checked = settingGroupIds.includes(g.id);
                      return (
                        <label
                          key={g.id}
                          className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-sm text-fine cursor-pointer border transition-colors ${
                            checked
                              ? 'bg-primary-soft border-primary text-primary font-semibold'
                              : 'bg-canvas border-black/[0.08] text-ink-80 hover:border-black/[0.15]'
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
                          />
                          <span>{g.groupName}</span>
                        </label>
                      );
                    })
                  )}
                </div>
              </div>
              <div>
                <div className="text-fine font-semibold text-ink-80 mb-1.5">
                  指定窗口（已选 {settingBrowserIds.length}）
                </div>
                <div className="max-h-36 overflow-auto p-2 rounded-md border border-black/[0.06] bg-parchment/80 space-y-1">
                  {allBrowsers.length === 0 ? (
                    <span className="text-fine text-ink-60">暂无窗口</span>
                  ) : (
                    allBrowsers.map((b) => {
                      const checked = settingBrowserIds.includes(b.id);
                      return (
                        <label
                          key={b.id}
                          className="flex items-center gap-2 px-2 py-1 rounded-xs hover:bg-canvas text-fine cursor-pointer"
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() =>
                              setSettingBrowserIds((prev) =>
                                checked ? prev.filter((x) => x !== b.id) : [...prev, b.id]
                              )
                            }
                          />
                          <span className="tnum text-ink-60">#{b.seq}</span>
                          <span className="text-ink truncate">{b.name}</span>
                        </label>
                      );
                    })
                  )}
                </div>
              </div>
            </div>
          )}

          <Field label="固定到工具栏">
            <div className="space-y-1.5 text-caption">
              {[
                { val: 0, label: '在每个浏览器的扩展程序中设置' },
                { val: 1, label: '始终固定到工具栏' },
                { val: 2, label: '始终不固定到工具栏' },
              ].map((opt) => (
                <label key={opt.val} className="flex items-center gap-2 cursor-pointer text-ink">
                  <input
                    type="radio"
                    name="pinMode"
                    checked={settingPinMode === opt.val}
                    onChange={() => setSettingPinMode(opt.val)}
                  />
                  <span>{opt.label}</span>
                </label>
              ))}
            </div>
          </Field>
        </Modal>
      )}
    </div>
  );
};
