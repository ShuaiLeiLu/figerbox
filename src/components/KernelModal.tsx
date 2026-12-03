import React, { useEffect, useState } from 'react';
import { AlertCircle, CheckCircle2, Cpu, Download, FolderOpen } from 'lucide-react';
import { api, getBackendUrl } from '../api';
import { Field, Modal, Switch } from './ui';
import type { AppSettings, KernelStatus } from '../types';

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
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      api.getSettings().then(setSettings).catch(() => { });
    }
  }, [open, kernel?.executablePath]);

  if (!open) return null;

  const handlePickKernel = async () => {
    const file = await window.bitElectron?.selectFile(settings?.kernelPath);
    if (!file) return;
    try {
      await api.setKernelPath(file);
      onNotify('内核路径已更新', 'success');
      onChanged();
      const s = await api.getSettings();
      setSettings(s);
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
    }
  };

  const handlePickCacheDir = async () => {
    const dir = await window.bitElectron?.selectDirectory(settings?.cacheDir);
    if (!dir || !settings) return;
    setSettings({ ...settings, cacheDir: dir });
  };

  const handleDownloadKernel = async () => {
    try {
      await api.downloadKernel();
      onNotify('已开始后台下载 fingerprint-chromium 内核', 'info');
      onChanged();
    } catch (e: unknown) {
      onNotify(String((e as Error).message || e), 'error');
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

  return (
    <Modal
      title="内核与本地服务设置"
      icon={<Cpu className="w-5 h-5 text-primary" />}
      width={560}
      onClose={onClose}
      bodyClassName="space-y-4"
      footer={<>
        <button
          onClick={onClose}
          className="btn btn-pearl"
        >
          取消
        </button>
        <button
          onClick={handleSaveSettings}
          disabled={saving}
          className="btn btn-primary"
        >
          {saving ? '保存中...' : '保存设置'}
        </button>
      </>}
    >
      {/* Kernel section */}
      <div className="panel space-y-3">
        <div className="flex items-center justify-between gap-2">
          <span className="text-caption font-semibold text-ink">C++ 指纹浏览器内核 (fingerprint-chromium)</span>
          {kernel?.ready ? (
            <span className="tag tag-success">
              <CheckCircle2 className="w-3.5 h-3.5" /> Chrome {kernel.version} 就绪
            </span>
          ) : (
            <span className="tag tag-warning">
              <AlertCircle className="w-3.5 h-3.5" /> 未安装内核
            </span>
          )}
        </div>

        <div className="px-3 py-2 rounded-sm bg-canvas border border-black/[0.06] font-mono text-fine text-ink-60 break-all">
          {kernel?.executablePath || '未检测到 chrome.exe，请点击一键下载或手动选择路径'}
        </div>

        {kernel?.downloading && (
          <div className="space-y-1.5">
            <div className="w-full h-1.5 bg-black/[0.08] rounded-full overflow-hidden">
              <div
                className="h-full bg-primary rounded-full transition-all duration-300"
                style={{ width: `${Math.min(100, Math.max(2, kernel.downloadPercent))}%` }}
              />
            </div>
            <div className="text-fine text-primary tnum">{kernel.downloadMessage}</div>
          </div>
        )}

        <div className="flex items-center gap-2 pt-0.5">
          <button
            onClick={handleDownloadKernel}
            disabled={kernel?.downloading}
            className="btn btn-primary"
          >
            <Download className="w-3.5 h-3.5" />
            {kernel?.downloading ? '下载中...' : '一键下载最新内核'}
          </button>
          <button
            onClick={handlePickKernel}
            className="btn btn-pearl"
          >
            <FolderOpen className="w-3.5 h-3.5" />
            选择本地 chrome.exe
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
              <button
                onClick={handlePickCacheDir}
                className="btn btn-pearl"
              >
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
