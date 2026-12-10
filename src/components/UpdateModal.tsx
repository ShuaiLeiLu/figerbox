import React, { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Download, Loader2, RefreshCw, RotateCw } from 'lucide-react';
import {
  applyMyGoAppUpdate,
  checkMyGoAppUpdate,
  deferMyGoAppUpdate,
  downloadMyGoAppUpdate,
  getMyGoAppUpdateStatus,
  isMyGoDesktop,
} from '../desktopHost';
import type { AppUpdateStatus } from '../types';
import { Modal } from './ui';

interface UpdateModalProps {
  open: boolean;
  appVersion?: string;
  onClose: () => void;
  onStatusChange?: (status: AppUpdateStatus) => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

function formatSize(bytes?: number) {
  if (!bytes || bytes <= 0) return '';
  return `${(bytes / 1048576).toFixed(2)} MiB`;
}

export const UpdateModal: React.FC<UpdateModalProps> = ({
  open,
  appVersion,
  onClose,
  onStatusChange,
  onNotify,
}) => {
  const [status, setStatus] = useState<AppUpdateStatus | null>(null);
  const [busy, setBusy] = useState(false);

  const syncStatus = useCallback((next: AppUpdateStatus) => {
    setStatus(next);
    onStatusChange?.(next);
  }, [onStatusChange]);

  const refresh = useCallback(async () => {
    if (!isMyGoDesktop) return;
    try {
      syncStatus(await getMyGoAppUpdateStatus());
    } catch {
      // ignore initial read failures
    }
  }, [syncStatus]);

  useEffect(() => {
    if (!open || !isMyGoDesktop) return;
    void refresh();
  }, [open, refresh]);

  useEffect(() => {
    if (!open || !isMyGoDesktop || status?.state !== 'downloading') return;
    const timer = window.setInterval(() => {
      void refresh();
    }, 400);
    return () => window.clearInterval(timer);
  }, [open, refresh, status?.state]);

  if (!open) return null;

  const handleCheck = async () => {
    setBusy(true);
    try {
      const next = await checkMyGoAppUpdate();
      syncStatus(next);
      if (next.state === 'up_to_date') {
        onNotify(next.message || '当前已是最新版本', 'info');
      } else if (next.state === 'available') {
        onNotify(`发现新版本 v${next.availableVersion}`, 'success');
      }
    } catch (err) {
      await refresh();
      onNotify(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setBusy(false);
    }
  };

  const handleDownload = async () => {
    setBusy(true);
    try {
      const next = await downloadMyGoAppUpdate();
      syncStatus(next);
      if (next.state === 'ready') {
        onNotify(`v${next.availableVersion} 已下载并校验通过`, 'success');
      }
    } catch (err) {
      await refresh();
      onNotify(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setBusy(false);
    }
  };

  const handleApply = async (force = false) => {
    setBusy(true);
    try {
      const next = await applyMyGoAppUpdate(force);
      syncStatus(next);
      onNotify(next.message || '正在退出并安装更新…', 'info');
    } catch (err) {
      await refresh();
      onNotify(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setBusy(false);
    }
  };

  const handleDefer = async () => {
    try {
      const next = await deferMyGoAppUpdate();
      syncStatus(next);
      onNotify('已推迟安装更新，可随时重新打开完成重启更新', 'info');
      onClose();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), 'error');
    }
  };

  const currentVersion = status?.currentVersion || appVersion || '1.0.0';
  const isReady = status?.state === 'ready' || status?.state === 'deferred';
  const isDownloading = status?.state === 'downloading';
  const isInstalling = status?.state === 'installing';
  const running = status?.runningBrowsers ?? 0;

  return (
    <Modal
      title="客户端版本与更新"
      width={460}
      onClose={isInstalling ? () => {} : onClose}
      bodyClassName="space-y-4"
      footer={
        <>
          {isReady ? (
            <>
              <button
                type="button"
                disabled={busy || isInstalling}
                onClick={handleDefer}
                className="btn btn-pearl"
              >
                稍后
              </button>
              <button
                type="button"
                disabled={busy || isInstalling}
                onClick={() => handleApply(running > 0)}
                className="btn btn-primary"
              >
                <RotateCw className="w-3.5 h-3.5" />
                <span>{running > 0 ? '关闭窗口并重启更新' : '立即重启并更新'}</span>
              </button>
            </>
          ) : status?.state === 'available' ? (
            <>
              <button type="button" onClick={onClose} className="btn btn-pearl">
                稍后
              </button>
              <button
                type="button"
                disabled={busy || isDownloading}
                onClick={handleDownload}
                className="btn btn-primary"
              >
                <Download className="w-3.5 h-3.5" />
                <span>下载并校验更新</span>
              </button>
            </>
          ) : (
            <>
              <button type="button" onClick={onClose} className="btn btn-pearl">
                关闭
              </button>
              {isMyGoDesktop && status?.configured !== false && (
                <button
                  type="button"
                  disabled={busy || isDownloading || isInstalling}
                  onClick={handleCheck}
                  className="btn btn-primary"
                >
                  {busy || isDownloading ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="w-3.5 h-3.5" />
                  )}
                  <span>{status?.state === 'error' ? '重试检查' : '检查更新'}</span>
                </button>
              )}
            </>
          )}
        </>
      }
    >
      <div className="rounded-md bg-parchment border border-hairline p-3.5 space-y-2 text-caption">
        <div className="flex items-center justify-between">
          <span className="text-ink-60">当前版本</span>
          <span className="font-mono font-semibold text-ink">v{currentVersion}</span>
        </div>
        {status?.availableVersion && (
          <div className="flex items-center justify-between">
            <span className="text-ink-60">最新可用版本</span>
            <span className="font-mono font-semibold text-primary">v{status.availableVersion}</span>
          </div>
        )}
        {status && (
          <div className="flex items-center justify-between text-fine text-ink-60">
            <span>渠道与平台</span>
            <span className="font-mono">{status.channel} · {status.platform}/{status.arch}</span>
          </div>
        )}
        {status?.totalBytes ? (
          <div className="flex items-center justify-between text-fine text-ink-60">
            <span>更新包大小</span>
            <span className="tnum">{formatSize(status.totalBytes)}</span>
          </div>
        ) : null}
      </div>

      {status?.state === 'up_to_date' && (
        <div className="flex items-center gap-2 rounded-md bg-success-soft px-3.5 py-2.5 text-caption text-success-dark">
          <CheckCircle2 className="w-4 h-4 shrink-0" />
          <span>{status.message || `当前已是最新版本 v${currentVersion}`}</span>
        </div>
      )}

      {status?.state === 'error' && (
        <div role="alert" className="flex items-start gap-2 rounded-md bg-danger-soft px-3.5 py-2.5 text-caption text-danger">
          <AlertTriangle className="w-4 h-4 mt-0.5 shrink-0" />
          <div className="space-y-1">
            <div>{status.message || '更新失败，已保留当前可用版本'}</div>
            <div className="text-fine text-ink-60">已有浏览器环境、应用设置与内核缓存不会受影响，可稍后重试。</div>
          </div>
        </div>
      )}

      {status?.state === 'unconfigured' && (
        <div className="rounded-md bg-parchment px-3.5 py-2.5 text-fine text-ink-60">
          当前候选包尚未绑定正式发布签名更新源；正式切换渠道并配置发布公钥后，可在此一键检查与升级。
        </div>
      )}

      {isDownloading && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-fine text-ink-80">
            <span>{status.message || '正在下载更新包…'}</span>
            <span className="tnum">{status.downloadPercent}%</span>
          </div>
          <div className="h-2 w-full rounded-full bg-black/[0.08] overflow-hidden">
            <div
              className="h-full bg-primary transition-all duration-200"
              style={{ width: `${Math.min(100, Math.max(2, status.downloadPercent))}%` }}
            />
          </div>
        </div>
      )}

      {isReady && running > 0 && (
        <div role="alert" className="flex items-start gap-2 rounded-md bg-warning-soft px-3.5 py-2.5 text-caption text-warning-dark">
          <AlertTriangle className="w-4 h-4 mt-0.5 shrink-0" />
          <span>
            当前有 {running} 个浏览器环境正在运行。建议先保存网页工作再重启更新，或点击“稍后”推迟安装。
          </span>
        </div>
      )}

      {status?.releaseNotes && (
        <div className="space-y-1">
          <div className="text-fine font-semibold text-ink-80">更新说明</div>
          <div className="max-h-36 overflow-auto rounded-sm bg-canvas border border-hairline p-3 text-fine text-ink-80 whitespace-pre-wrap">
            {status.releaseNotes}
          </div>
        </div>
      )}

      <p className="text-micro text-ink-48">
        更新包经内置发行公钥验签与 SHA-256 校验后才会安装，仅替换客户端应用文件，保留用户设置、历史环境与兼容内核缓存。
      </p>
    </Modal>
  );
};
