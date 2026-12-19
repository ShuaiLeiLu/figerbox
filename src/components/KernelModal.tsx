import { desktopHost, isMyGoDesktop } from '../desktopHost';
import React, { useEffect, useState } from 'react';
import { AlertCircle, CheckCircle2, ChevronDown, ChevronRight, Cpu, Download, FolderOpen, HardDrive, Loader2, Trash2 } from 'lucide-react';
import { api, getBackendUrl } from '../api';
import { Field, Modal, Switch } from './ui';
import type { AppSettings, KernelStatus, KernelVersionItem } from '../types';

interface KernelModalProps {
  open: boolean;
  kernel: KernelStatus | null;
  onClose: () => void;
  onChanged: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const KernelModal: React.FC<KernelModalProps> = ({
  open,
  kernel,
  onClose,
  onChanged,
  onNotify,
}) => {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [liveKernel, setLiveKernel] = useState<KernelStatus | null>(kernel);
  const [saving, setSaving] = useState(false);
  const [deletingMajor, setDeletingMajor] = useState('');
  const [statusError, setStatusError] = useState('');
  const [retry, setRetry] = useState(0);
  const [showUnsupported, setShowUnsupported] = useState(false);

  useEffect(() => {
    setLiveKernel(kernel);
  }, [kernel]);

  useEffect(() => {
    if (!open) {
      setShowUnsupported(false);
      return;
    }
    let active = true;
    setStatusError('');
    api.getSettings().then(s => { if (active) setSettings(s); }).catch(() => {});
    api.kernelStatus().then(s => { if (active) setLiveKernel(s); }).catch((err: Error) => {
      if (active) setStatusError(err.message || '读取内核状态失败');
    });
    return () => { active = false; };
  }, [open, kernel?.executablePath, retry]);

  // Live poll while a kernel is being prepared.
  useEffect(() => {
    if (!open || !liveKernel?.downloading || statusError) return;
    let active = true;
    const iv = setInterval(() => {
      api
        .kernelStatus()
        .then((st) => {
          if (!active) return;
          setLiveKernel(st);
          if (!st.downloading) {
            onChanged();
          }
        })
        .catch((err: Error) => { if (active) setStatusError(err.message || '读取内核状态失败'); });
    }, 800);
    return () => { active = false; clearInterval(iv); };
  }, [open, liveKernel?.downloading, onChanged, statusError]);

  if (!open) return null;

  const currentKernel = liveKernel || kernel;
  const kernels: KernelVersionItem[] = currentKernel?.kernels || [];
  const availableKernels = kernels.filter(
    item => item.installed || item.offlineAvailable || item.downloadable || item.downloading,
  );
  const unsupportedKernels = kernels.filter(
    item => !item.installed && !item.offlineAvailable && !item.downloadable && !item.downloading,
  );
  const failedKernels = availableKernels.filter(item => !item.installed && !item.downloading &&
    (item.downloadFailed ?? item.downloadMessage?.includes('失败')));
  const pendingOffline = availableKernels.some(item => item.offlineAvailable && !item.installed);
  const installingOffline = availableKernels.some(item => item.major === currentKernel?.downloadingMajor && item.offlineAvailable);

  const handlePickKernel = async () => {
    try {
      const file = await desktopHost?.selectFile(settings?.kernelPath);
      if (!file) return;
      const st = await api.setKernelPath(file);
      setLiveKernel(st);
      onNotify(isMyGoDesktop ? '本机内核已确认' : '内核路径已更新', 'success');
      onChanged();
      const s = await api.getSettings();
      setSettings(s);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handlePickCacheDir = async () => {
    try {
      const dir = await desktopHost?.selectDirectory(settings?.cacheDir, 'cache');
      if (dir) setSettings(prev => prev && ({ ...prev, cacheDir: dir }));
    } catch (err) {
      onNotify(`无法选择本机目录，请重试。\n${err instanceof Error ? err.message : String(err)}`, 'error');
    }
  };

  const handleDownloadVersion = async ({ major, offlineAvailable }: KernelVersionItem) => {
    try {
      const { started } = await api.downloadKernel(major);
      if (started) {
        onNotify(offlineAvailable ? `正在从安装包安装 Chrome ${major} 内核` : `已开始后台下载 Chrome ${major} 真实指纹内核`, 'info');
      }
      const st = await api.kernelStatus();
      setLiveKernel(st);
      onChanged();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handleDeleteVersion = async (major: string) => {
    setDeletingMajor(major);
    try {
      const st = await api.deleteKernel(major);
      setLiveKernel(st);
      onNotify(`已删除本地 Chrome ${major} 内核`, 'success');
      onChanged();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setDeletingMajor('');
    }
  };

  const handleSaveSettings = async () => {
    if (!settings) return;
    setSaving(true);
    try {
      await api.saveSettings({
        cacheDir: settings.cacheDir,
        batchOpenIntervalMs: settings.batchOpenIntervalMs,
        perfGuardEnabled: settings.perfGuardEnabled,
        maxMemPercent: settings.maxMemPercent,
        minFreeDiskGb: settings.minFreeDiskGb,
      });
      onNotify('系统配置已保存', 'success');
      onChanged();
      onClose();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    } finally {
      setSaving(false);
    }
  };

  const installedCount = currentKernel?.installedCount ?? kernels.filter((k) => k.installed).length;

  return (
    <Modal
      title="多版本内核与本地服务设置"
      icon={<Cpu className="w-5 h-5 text-primary" />}
      width={660}
      onClose={onClose}
      bodyClassName="space-y-4"
      footer={
        <>
          <button onClick={onClose} className="btn btn-pearl">
            取消
          </button>
          <button onClick={handleSaveSettings} disabled={saving} className="btn btn-primary">
            {saving ? '保存中...' : '保存设置'}
          </button>
        </>
      }
    >
      {/* Multi-Kernel Manager */}
      <div className="panel space-y-3">
        {statusError && (
          <div role="alert" className="flex items-center justify-between gap-3 text-fine text-danger">
            <span>无法读取内核状态。{statusError}</span>
            <button type="button" className="btn btn-pearl" onClick={() => setRetry(n => n + 1)}>重试</button>
          </div>
        )}
        <div className="flex items-center justify-between gap-2">
          <div>
            <div className="text-caption font-semibold text-ink">
              C++ 真实指纹内核库 (fingerprint-chromium)
            </div>
            <div className="text-fine text-ink-60 mt-0.5">
              {pendingOffline
                ? '安装包内的版本首次使用前只需解包一次，安装后保存在本机内核缓存。其他可下载版本仍可按需下载。'
                : availableKernels.length > 0
                  ? '每个窗口严格匹配对应真实 Chromium 内核；已优先展示当前系统可安装或已安装的内核版本'
                  : '当前系统架构暂未提供预编译指纹内核包，请点击下方手动指定本机 Chromium 内核'}
            </div>
          </div>
          {currentKernel?.ready ? (
            <span className="tag tag-success shrink-0">
              <CheckCircle2 className="w-3.5 h-3.5" /> 已装 {installedCount || 1} 个内核
            </span>
          ) : (
            <span className="tag tag-warning shrink-0">
              <AlertCircle className="w-3.5 h-3.5" /> {pendingOffline ? installingOffline ? '正在安装本机内核' : '本机内核待安装' : '未安装内核'}
            </span>
          )}
        </div>

        {failedKernels.map(item => (
          <p key={item.major} role="alert" className="text-fine text-danger">
            {item.downloadMessage || `Chrome ${item.major} ${item.offlineAvailable ? '安装失败' : '下载失败'}`}
            {item.offlineAvailable && ' 可点击“重新安装”重试。'}
          </p>
        ))}
        {!failedKernels.length && !kernels.some(item => item.downloadFailed !== undefined) && !currentKernel?.downloading && currentKernel?.downloadMessage?.includes('失败') && (
          <p role="alert" className="text-fine text-danger">{currentKernel.downloadMessage}。可重新点击对应版本的“下载内核”。</p>
        )}
        {currentKernel?.downloading && (
          <div className="px-3 py-2.5 rounded-sm bg-primary-soft/60 border border-primary/20 space-y-1.5">
            <div className="flex items-center justify-between text-fine text-primary font-medium tnum">
              <span>{currentKernel.downloadMessage || (installingOffline ? '正在从安装包安装内核…' : '正在下载内核...')}</span>
              <span>{Math.round(currentKernel.downloadPercent)}%</span>
            </div>
            <div className="w-full h-1.5 bg-black/[0.08] rounded-full overflow-hidden">
              <div
                className="h-full bg-primary rounded-full transition-all duration-300"
                style={{ width: `${Math.min(100, Math.max(2, currentKernel.downloadPercent))}%` }}
              />
            </div>
          </div>
        )}

        <div className="max-h-[260px] overflow-y-auto rounded-sm border border-black/[0.06] bg-canvas divide-y divide-black/[0.05]">
          {availableKernels.length > 0 ? (
            availableKernels.map((item) => (
              <div
                key={item.major}
                className="flex items-center justify-between gap-3 px-3 py-2 text-fine hover:bg-black/[0.02]"
              >
                <div className="min-w-0 flex items-center gap-2.5">
                  <span className="font-semibold text-ink tnum w-[76px] shrink-0">
                    Chrome {item.major}
                  </span>
                  <span className="font-mono text-micro text-ink-60 truncate">{item.version}</span>
                  {item.sizeMb > 0 && (
                    <span className="text-micro text-ink-48 tnum shrink-0">{item.sizeMb} MB</span>
                  )}
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  {item.downloading ? (
                    <span className="inline-flex items-center gap-1.5 text-micro text-primary font-medium tnum">
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      {item.offlineAvailable && '安装中 '}{Math.round(item.downloadPercent)}%
                    </span>
                  ) : item.installed ? (
                    <>
                      <span className="tag tag-success !py-0.5 !text-micro">
                        {item.source === 'bundled' ? '已内置' : item.offlineAvailable ? '已安装' : '已下载'}
                      </span>
                      {item.source === 'downloaded' && (
                        <button
                          type="button"
                          onClick={() => handleDeleteVersion(item.major)}
                          disabled={deletingMajor === item.major}
                          title={item.offlineAvailable ? '删除已安装的内核' : '删除已下载的内核'}
                          className="p-1 rounded text-ink-48 hover:text-danger hover:bg-danger/10"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </>
                  ) : (
                    <button
                      type="button"
                      onClick={() => handleDownloadVersion(item)}
                      className="btn btn-pearl !h-6 !px-2.5 !text-micro"
                    >
                      {item.offlineAvailable ? <HardDrive className="w-3 h-3" /> : <Download className="w-3 h-3" />}
                      {item.offlineAvailable
                        ? failedKernels.includes(item) ? '重新安装' : '从安装包安装'
                        : failedKernels.includes(item) ? '重新下载' : '下载内核'}
                    </button>
                  )}
                </div>
              </div>
            ))
          ) : (
            <div className="px-3 py-4 text-center text-fine text-ink-48">
              <HardDrive className="w-4 h-4 mx-auto mb-1 opacity-60" />
              {currentKernel?.executablePath
                ? currentKernel.executablePath
                : unsupportedKernels.length > 0
                  ? '当前系统暂未提供可在线下载的预编译内核，请点击下方手动选择本机 Chromium 内核'
                  : '未检测到浏览器内核，请下载或手动选择路径'}
            </div>
          )}

          {unsupportedKernels.length > 0 && (
            <div>
              <button
                type="button"
                onClick={() => setShowUnsupported((prev) => !prev)}
                className="w-full flex items-center justify-between px-3 py-2 text-micro text-ink-48 hover:text-ink-80 hover:bg-black/[0.02] transition-colors"
              >
                <span className="inline-flex items-center gap-1">
                  {showUnsupported ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
                  当前系统暂不支持其他 {unsupportedKernels.length} 个版本
                </span>
                <span>{showUnsupported ? '收起' : '展开查看'}</span>
              </button>
              {showUnsupported && (
                <div className="divide-y divide-black/[0.04] bg-black/[0.015]">
                  {unsupportedKernels.map((item) => (
                    <div
                      key={item.major}
                      className="flex items-center justify-between gap-3 px-3 py-1.5 text-fine opacity-65"
                    >
                      <div className="min-w-0 flex items-center gap-2.5">
                        <span className="font-medium text-ink-80 tnum w-[76px] shrink-0">
                          Chrome {item.major}
                        </span>
                        <span className="font-mono text-micro text-ink-48 truncate">{item.version}</span>
                      </div>
                      <span className="text-micro text-ink-48 shrink-0">当前系统暂不支持</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center justify-between gap-2 pt-0.5">
          <div className="text-micro text-ink-48 truncate font-mono" title={currentKernel?.executablePath}>
            默认内核{currentKernel?.version ? `（${currentKernel.version}）` : ''}：{currentKernel?.executablePath || '未设置'}
          </div>
          <button onClick={handlePickKernel} className="btn btn-pearl shrink-0">
            <FolderOpen className="w-3.5 h-3.5" />
            {navigator.platform.startsWith('Win') ? '手动指定 chrome.exe' : '选择本机 Chromium 内核'}
          </button>
        </div>
      </div>

      {settings && (
        <>
          <Field label="浏览器缓存目录 (UserDataDir 根目录)">
            <div className="flex gap-2">
              <input
                value={settings.cacheDir}
                onChange={(e) => setSettings({ ...settings, cacheDir: e.target.value })}
                className="field flex-1 font-mono text-fine"
              />
              <button onClick={handlePickCacheDir} className="btn btn-pearl">
                浏览
              </button>
            </div>
          </Field>

          <div className="grid grid-cols-2 gap-3">
            <Field label="批量打开间隔 (ms)">
              <input
                type="number"
                min={200}
                step={100}
                value={settings.batchOpenIntervalMs}
                onChange={(e) =>
                  setSettings({ ...settings, batchOpenIntervalMs: Number(e.target.value) || 1000 })
                }
                className="field w-full tnum"
              />
            </Field>
            <Field label="后端服务地址">
              <input
                readOnly
                value={getBackendUrl()}
                className="field w-full font-mono text-fine text-ink-60"
              />
            </Field>
          </div>

          <div className="panel space-y-3">
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="text-caption font-semibold text-ink">启动前性能保护</div>
                <div className="text-fine text-ink-60 mt-0.5">在内存占用过高或磁盘空间不足时阻止批量打开窗口</div>
              </div>
              <Switch
                checked={settings.perfGuardEnabled}
                onChange={(v) => setSettings({ ...settings, perfGuardEnabled: v })}
                label="启用启动前性能保护"
              />
            </div>
            {settings.perfGuardEnabled && (
              <div className="grid grid-cols-2 gap-3 pt-2 border-t border-divider">
                <Field label="最大内存占用阈值 (%)">
                  <input
                    type="number"
                    min={50}
                    max={99}
                    value={settings.maxMemPercent}
                    onChange={(e) =>
                      setSettings({ ...settings, maxMemPercent: Number(e.target.value) || 95 })
                    }
                    className="field w-full tnum"
                  />
                </Field>
                <Field label="最小缓存盘剩余空间 (GB)">
                  <input
                    type="number"
                    min={0.5}
                    step={0.5}
                    value={settings.minFreeDiskGb}
                    onChange={(e) =>
                      setSettings({ ...settings, minFreeDiskGb: Number(e.target.value) || 1 })
                    }
                    className="field w-full tnum"
                  />
                </Field>
              </div>
            )}
          </div>
        </>
      )}
    </Modal>
  );
};
