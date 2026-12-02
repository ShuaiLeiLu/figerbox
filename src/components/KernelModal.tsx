import React, { useEffect, useState } from 'react';
import { X, Cpu, FolderOpen, Download, CheckCircle2, AlertCircle } from 'lucide-react';
import { api } from '../api';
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
      api.getSettings().then(setSettings).catch(() => {});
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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-[1px]">
      <div className="w-[560px] rounded-xl bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#edf2fa] bg-[#f8faff]">
          <div className="flex items-center gap-2 font-semibold text-[15px] text-[#1f2937]">
            <Cpu className="w-4 h-4 text-[#2468f2]" />
            <span>内核与本地服务设置</span>
          </div>
          <button onClick={onClose} className="text-[#64748b] hover:text-[#1f2937]">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-4 max-h-[75vh] overflow-y-auto">
          {/* Kernel section */}
          <div className="rounded-lg border border-[#e5ebf5] p-3.5 bg-[#fafcff] space-y-2.5">
            <div className="flex items-center justify-between">
              <span className="font-medium text-[#1f2937]">C++ 指纹浏览器内核 (fingerprint-chromium)</span>
              {kernel?.ready ? (
                <span className="inline-flex items-center gap-1 text-[12px] text-emerald-600 bg-emerald-50 px-2 py-0.5 rounded-full">
                  <CheckCircle2 className="w-3.5 h-3.5" /> Chrome {kernel.version} 就绪
                </span>
              ) : (
                <span className="inline-flex items-center gap-1 text-[12px] text-amber-600 bg-amber-50 px-2 py-0.5 rounded-full">
                  <AlertCircle className="w-3.5 h-3.5" /> 未安装内核
                </span>
              )}
            </div>

            <div className="text-[12px] text-[#64748b] break-all bg-white border border-[#e5ebf5] rounded px-2.5 py-1.5">
              {kernel?.executablePath || '未检测到 chrome.exe，请点击一键下载或手动选择路径'}
            </div>

            {kernel?.downloading && (
              <div className="space-y-1">
                <div className="w-full h-2 bg-[#e5ebf5] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-[#2468f2] transition-all duration-300"
                    style={{ width: `${Math.min(100, Math.max(2, kernel.downloadPercent))}%` }}
                  />
                </div>
                <div className="text-[11px] text-[#2468f2]">{kernel.downloadMessage}</div>
              </div>
            )}

            <div className="flex items-center gap-2 pt-1">
              <button
                onClick={handleDownloadKernel}
                disabled={kernel?.downloading}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-[#2468f2] text-white text-[12px] hover:bg-[#1d56d8] disabled:opacity-50"
              >
                <Download className="w-3.5 h-3.5" />
                {kernel?.downloading ? '下载中...' : '一键下载最新内核'}
              </button>
              <button
                onClick={handlePickKernel}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-[#d6dfee] bg-white text-[#334155] text-[12px] hover:bg-[#f5f8ff]"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                选择本地 chrome.exe
              </button>
            </div>
          </div>

          {settings && (
            <>
              <div className="space-y-1.5">
                <label className="block text-[12px] font-medium text-[#475569]">
                  浏览器缓存目录 (UserDataDir 根目录)
                </label>
                <div className="flex gap-2">
                  <input
                    value={settings.cacheDir}
                    onChange={(e) => setSettings({ ...settings, cacheDir: e.target.value })}
                    className="flex-1 h-8 px-2.5 rounded-md border border-[#d6dfee] text-[12px] focus:outline-none focus:border-[#2468f2]"
                  />
                  <button
                    onClick={handlePickCacheDir}
                    className="px-3 h-8 rounded-md border border-[#d6dfee] bg-white text-[12px] text-[#334155] hover:bg-[#f5f8ff]"
                  >
                    浏览
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1">
                  <label className="block text-[12px] font-medium text-[#475569]">
                    批量打开间隔 (ms)
                  </label>
                  <input
                    type="number"
                    min={200}
                    step={100}
                    value={settings.batchOpenIntervalMs}
                    onChange={(e) =>
                      setSettings({ ...settings, batchOpenIntervalMs: Number(e.target.value) || 1000 })
                    }
                    className="w-full h-8 px-2.5 rounded-md border border-[#d6dfee] text-[12px]"
                  />
                </div>
                <div className="space-y-1">
                  <label className="block text-[12px] font-medium text-[#475569]">
                    本地 Rust API 地址
                  </label>
                  <input
                    readOnly
                    value={`http://127.0.0.1:${settings.serverPort}`}
                    className="w-full h-8 px-2.5 rounded-md border border-[#e5ebf5] bg-[#f8fafc] text-[#64748b] text-[12px]"
                  />
                </div>
              </div>

              <div className="rounded-lg border border-[#e5ebf5] p-3 space-y-2.5">
                <label className="flex items-center gap-2 text-[12px] font-medium text-[#334155] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={settings.perfGuardEnabled}
                    onChange={(e) => setSettings({ ...settings, perfGuardEnabled: e.target.checked })}
                    className="rounded border-[#cbd5e1] text-[#2468f2]"
                  />
                  启用启动前性能保护（同原版内存/磁盘阈值守卫）
                </label>
                {settings.perfGuardEnabled && (
                  <div className="grid grid-cols-2 gap-3 pt-1">
                    <div>
                      <label className="block text-[11px] text-[#64748b] mb-1">最大内存占用阈值 (%)</label>
                      <input
                        type="number"
                        min={50}
                        max={99}
                        value={settings.maxMemPercent}
                        onChange={(e) =>
                          setSettings({ ...settings, maxMemPercent: Number(e.target.value) || 95 })
                        }
                        className="w-full h-8 px-2.5 rounded-md border border-[#d6dfee] text-[12px]"
                      />
                    </div>
                    <div>
                      <label className="block text-[11px] text-[#64748b] mb-1">最小缓存盘剩余空间 (GB)</label>
                      <input
                        type="number"
                        min={0.5}
                        step={0.5}
                        value={settings.minFreeDiskGb}
                        onChange={(e) =>
                          setSettings({ ...settings, minFreeDiskGb: Number(e.target.value) || 1 })
                        }
                        className="w-full h-8 px-2.5 rounded-md border border-[#d6dfee] text-[12px]"
                      />
                    </div>
                  </div>
                )}
              </div>
            </>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-5 py-3 border-t border-[#edf2fa] bg-[#fafcff]">
          <button
            onClick={onClose}
            className="px-4 py-1.5 rounded-md border border-[#d6dfee] bg-white text-[#475569] hover:bg-[#f5f8ff]"
          >
            取消
          </button>
          <button
            onClick={handleSaveSettings}
            disabled={saving}
            className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white hover:bg-[#1d56d8] disabled:opacity-50"
          >
            {saving ? '保存中...' : '保存设置'}
          </button>
        </div>
      </div>
    </div>
  );
};
