import React, { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Download, Loader2, RefreshCw, ShieldCheck } from 'lucide-react';
import { api } from '../../../api';
import type { BrowserFingerPrint, KernelStatus, KernelVersionItem } from '../../../types';
import { Field } from '../../ui';
import {
  checkFingerprintCompatibility,
  detectNoiseMode,
  LANGUAGE_OPTIONS,
  RESOLUTION_OPTIONS,
  TIMEZONE_OPTIONS,
} from './constants';
import { SectionHeading } from './parts';

const FALLBACK_KERNEL_VERSIONS: { major: string; version: string; sizeMb: number }[] = [
  { major: '150', version: '150.0.7871.186', sizeMb: 184 },
  { major: '148', version: '148.0.7778.215', sizeMb: 180 },
  { major: '144', version: '144.0.7559.132', sizeMb: 168 },
  { major: '142', version: '142.0.7444.175', sizeMb: 391 },
  { major: '139', version: '139.0.7258.154', sizeMb: 385 },
  { major: '138', version: '138.0.7204.183', sizeMb: 382 },
  { major: '136', version: '136.0.7103.113', sizeMb: 376 },
  { major: '135', version: '135.0.7049.95', sizeMb: 373 },
  { major: '134', version: '134.0.6998.165', sizeMb: 370 },
  { major: '133', version: '133.0.6943.126', sizeMb: 370 },
  { major: '132', version: '132.0.6834.159', sizeMb: 366 },
  { major: '130', version: '130.0.6723.116', sizeMb: 363 },
  { major: '129', version: '129.0.6668.100', sizeMb: 356 },
];

const STARTUP_OPTIONS = new Map([
  ['--force-dark-mode', '深色模式'],
  ['--start-maximized', '以最大化窗口打开'],
  ['--start-fullscreen', '以全屏打开'],
  ['--mute-audio', '启动静音'],
  ['--disable-gpu', '关闭硬件加速'],
]);

function StartupOptions({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const current = value.split(',').map((flag) => flag.trim()).filter(Boolean);
  const selected = new Set(current.filter((flag) => STARTUP_OPTIONS.has(flag)));
  const hasLegacyOptions = current.some((flag) => !STARTUP_OPTIONS.has(flag));

  return (
    <fieldset className="space-y-2">
      <legend className="form-label">启动选项</legend>
      <div className="grid grid-cols-2 gap-2">
        {Array.from(STARTUP_OPTIONS, ([flag, label]) => (
          <label key={flag} className="flex items-center gap-1.5 text-fine text-ink-80">
            <input
              type="checkbox"
              checked={selected.has(flag)}
              onChange={(event) => {
                if (event.target.checked) selected.add(flag);
                else selected.delete(flag);
                onChange([...selected].join(','));
              }}
            />
            {label}
          </label>
        ))}
      </div>
      {hasLegacyOptions && (
        <div className="flex flex-wrap items-center gap-2 text-fine text-warning-dark">
          <span>旧配置含当前客户端不支持的启动参数。修改此处选项时会替换旧参数。</span>
          <button type="button" className="link" onClick={() => onChange([...selected].join(','))}>
            清除不支持的参数
          </button>
        </div>
      )}
    </fieldset>
  );
}

interface FingerprintSectionProps {
  ordinary: boolean;
  fp: BrowserFingerPrint;
  handleRandomFp: (osName?: string, noiseMode?: 'stealth' | 'isolation') => Promise<void>;
  updateFp: (patch: Partial<BrowserFingerPrint>) => void;
}

export const FingerprintSection: React.FC<FingerprintSectionProps> = ({ ordinary, fp, handleRandomFp, updateFp }) => {
  const [kernelStatus, setKernelStatus] = useState<KernelStatus | null>(null);
  const [kernelStatusFailed, setKernelStatusFailed] = useState(false);
  const [dlError, setDlError] = useState('');

  useEffect(() => {
    api.kernelStatus().then(setKernelStatus).catch(() => setKernelStatusFailed(true));
  }, []);

  useEffect(() => {
    if (!kernelStatus?.downloading) return;
    const iv = setInterval(() => {
      api.kernelStatus().then(setKernelStatus).catch(() => {});
    }, 800);
    return () => clearInterval(iv);
  }, [kernelStatus?.downloading]);

  const kernels: KernelVersionItem[] =
    kernelStatus?.kernels && kernelStatus.kernels.length > 0
      ? kernelStatus.kernels
      : ordinary ? [] : FALLBACK_KERNEL_VERSIONS.map((k) => ({
          ...k,
          downloadable: true,
          installed: k.major === '148',
          executablePath: '',
          source: k.major === '148' ? 'bundled' : '',
          downloading: false,
          downloadPercent: 0,
          downloadMessage: '',
        }));

  const currentMajor = String(fp.coreVersion || '148').trim().split('.')[0] || '148';
  const usableKernels = kernels.filter((k) => k.installed || k.offlineAvailable || k.downloadable || k.downloading);
  const selectedKernel = kernels.find((k) => k.major === currentMajor) || null;
  const canInstallSelectedKernel = Boolean(selectedKernel?.downloadable || selectedKernel?.offlineAvailable);
  const selectedUnsupported = Boolean(
    selectedKernel && !selectedKernel.installed && !canInstallSelectedKernel && !selectedKernel.downloading,
  );
  const recommendedKernel = (() => {
    const curNum = Number(currentMajor) || 148;
    const installedKernels = usableKernels.filter((k) => k.installed);
    const pool = installedKernels.length > 0 ? installedKernels : usableKernels;
    return [...pool].sort((a, b) => Math.abs(Number(a.major) - curNum) - Math.abs(Number(b.major) - curNum))[0] || null;
  })();

  const handleSelectCoreVersion = (major: string) => {
    setDlError('');
    if (ordinary) {
      updateFp({ coreVersion: major });
      return;
    }
    const target = kernels.find((k) => k.major === major);
    const fullVer = target?.version || `${major}.0.0.0`;
    const curUa = String(fp.userAgent || '');
    const nextUa = curUa
      ? curUa.replace(/Chrome\/\d{2,3}(?:\.\d+\.\d+\.\d+)?/i, `Chrome/${major}.0.0.0`)
      : `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${major}.0.0.0 Safari/537.36`;
    updateFp({
      coreVersion: major,
      brandVersion: fullVer,
      userAgent: nextUa,
    });
  };

  const handleDownloadSelectedKernel = async () => {
    if (!selectedKernel || !canInstallSelectedKernel) return;
    setDlError('');
    try {
      await api.downloadKernel(selectedKernel.major);
      const st = await api.kernelStatus();
      setKernelStatus(st);
    } catch (e: unknown) {
      setDlError(String((e as Error).message || e));
    }
  };

  const windowSizeFields = (
    <>
      <Field label="窗口宽度">
        <input
          type="number"
          value={fp.openWidth}
          onChange={(e) => updateFp({ openWidth: Number(e.target.value) })}
          className="field w-full"
        />
      </Field>
      <Field label="窗口高度">
        <input
          type="number"
          value={fp.openHeight}
          onChange={(e) => updateFp({ openHeight: Number(e.target.value) })}
          className="field w-full"
        />
      </Field>
    </>
  );

  const noiseMode = detectNoiseMode(fp);
  const compatError = ordinary ? null : checkFingerprintCompatibility(fp);
  const hostOsName = (() => {
    if (typeof navigator === 'undefined') return 'Windows';
    const ua = navigator.userAgent || '';
    if (/Mac OS X|Macintosh/i.test(ua)) return 'macOS';
    if (/Linux/i.test(ua) && !/Android/i.test(ua)) return 'Linux';
    return 'Windows';
  })();

  return (
  <>
    <SectionHeading title={ordinary ? '内核与窗口' : '指纹设置'} />
    <div className="space-y-4">
      {!ordinary && compatError && (
        <div className="flex items-center justify-between gap-3 px-3.5 py-2.5 rounded-md bg-danger-soft/75 border border-danger/25 text-fine text-danger">
          <div className="flex items-center gap-2">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            <span>{compatError}</span>
          </div>
          <button
            type="button"
            onClick={() => handleRandomFp(fp.osName)}
            className="btn btn-pearl !h-7 !px-3 !text-micro shrink-0"
          >
            一键对齐真机规格
          </button>
        </div>
      )}

      {!ordinary && (
        <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-2.5">
          <div className="flex items-center justify-between gap-2">
            <div className="inline-flex items-center gap-1.5 text-caption font-semibold text-ink-80">
              <ShieldCheck className="w-4 h-4 text-primary" />
              <span>风控噪声策略分档</span>
            </div>
            <span className="text-micro text-ink-60">
              {noiseMode === 'stealth'
                ? '当前：高隐匿（零像素/音频注噪）'
                : noiseMode === 'isolation'
                  ? '当前：强隔离（C++ 确定性噪声）'
                  : '当前：自定义'}
            </span>
          </div>
          <div className="grid grid-cols-2 gap-2.5">
            <button
              type="button"
              onClick={() =>
                updateFp({
                  canvas: '1',
                  webGl: '1',
                  audioContext: '1',
                  clientRectNoiseEnabled: false,
                })
              }
              className={`text-left px-3 py-2 rounded-sm border transition-colors ${
                noiseMode === 'stealth'
                  ? 'border-primary bg-primary-soft/60 text-ink'
                  : 'border-black/[0.08] bg-canvas hover:border-black/[0.16] text-ink-80'
              }`}
            >
              <div className="text-fine font-semibold">高隐匿模式（Stealth）</div>
              <div className="text-micro text-ink-60 mt-0.5">
                关闭 Canvas / WebGL / Audio / ClientRects 注噪，降低支付、广告与 ML 引擎异常分
              </div>
            </button>
            <button
              type="button"
              onClick={() =>
                updateFp({
                  canvas: '0',
                  webGl: '0',
                  audioContext: '0',
                  clientRectNoiseEnabled: true,
                })
              }
              className={`text-left px-3 py-2 rounded-sm border transition-colors ${
                noiseMode === 'isolation'
                  ? 'border-primary bg-primary-soft/60 text-ink'
                  : 'border-black/[0.08] bg-canvas hover:border-black/[0.16] text-ink-80'
              }`}
            >
              <div className="text-fine font-semibold">强隔离模式（Isolation）</div>
              <div className="text-micro text-ink-60 mt-0.5">
                开启 C++ 底层确定性噪声，适合同机大规模多号硬件哈希去重
              </div>
            </button>
          </div>
        </div>
      )}

      {/* 5.1 浏览器与系统 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        {!ordinary && <div className="text-caption font-semibold text-ink-80">浏览器与系统</div>}
        <div className="grid grid-cols-3 gap-3">
          <Field label="浏览器内核版本">
            <select
              value={currentMajor}
              onChange={(e) => handleSelectCoreVersion(e.target.value)}
              className="field w-full"
            >
              {!selectedKernel && (
                <option value={currentMajor}>
                  Chrome {currentMajor}{ordinary ? '' : '（无独立内核包 · 建议切换）'}
                </option>
              )}
              {selectedUnsupported && (
                <option value={currentMajor}>
                  Chrome {currentMajor}（当前系统暂不支持 · 建议切换）
                </option>
              )}
              {usableKernels.map((k) => (
                <option key={k.major} value={k.major}>
                  Chrome {k.major}{' '}
                  {k.installed
                    ? '（已安装）'
                    : k.offlineAvailable
                      ? '（安装包内置）'
                      : `（可下载 · ${k.sizeMb}MB）`}
                </option>
              ))}
            </select>
          </Field>
          {ordinary ? windowSizeFields : <>
          <Field label="操作系统">
            <select
              value={fp.osName}
              onChange={(e) => handleRandomFp(e.target.value)}
              className="field w-full"
            >
              <option value="Windows">Windows</option>
              <option value="macOS">macOS</option>
              <option value="Linux">Linux</option>
            </select>
          </Field>
          <Field label="平台版本">
            <input
              value={fp.platformVersion}
              onChange={(e) => updateFp({ platformVersion: e.target.value })}
              className="field w-full"
            />
          </Field>
          </>}
        </div>

        {/* Inline Kernel Status / One-Click Auto-Download Banner */}
        {selectedKernel && !selectedKernel.installed && !selectedUnsupported && (
          <div className="flex items-center justify-between gap-3 px-3 py-2 rounded-sm bg-primary-soft/60 border border-primary/20 text-fine">
            {selectedKernel.downloading ? (
              <div className="flex-1 space-y-1">
                <div className="flex items-center justify-between text-primary font-medium tnum">
                  <span className="inline-flex items-center gap-1.5">
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    {selectedKernel.downloadMessage || (ordinary
                      ? `正在${selectedKernel.offlineAvailable ? '安装' : '下载'} Chrome ${selectedKernel.major} 内核…`
                      : `正在下载 Chrome ${selectedKernel.major} 真实内核...`)}
                  </span>
                  <span>{Math.round(selectedKernel.downloadPercent)}%</span>
                </div>
                <div className="w-full h-1.5 bg-black/[0.08] rounded-full overflow-hidden">
                  <div
                    className="h-full bg-primary rounded-full transition-all duration-300"
                    style={{ width: `${Math.min(100, Math.max(2, selectedKernel.downloadPercent))}%` }}
                  />
                </div>
              </div>
            ) : (
              <>
                <div className="text-ink-80">
                  本地尚未安装 <span className="font-semibold text-ink">Chrome {selectedKernel.major}</span>（{selectedKernel.version}）
                  {ordinary
                    ? selectedKernel.offlineAvailable ? '，可从安装包准备内核。' : '，可下载后使用。'
                    : selectedKernel.offlineAvailable ? '，可从安装包直接解包就绪。' : '，保存后启动窗口也会自动按需下载真实内核。'}
                  {dlError && <div className="text-danger text-micro mt-0.5">{dlError}</div>}
                </div>
                <button
                  type="button"
                  onClick={handleDownloadSelectedKernel}
                  className="btn btn-primary !h-7 !px-3 !text-micro shrink-0"
                >
                  <Download className="w-3.5 h-3.5" />
                  {selectedKernel.offlineAvailable
                    ? selectedKernel.downloadFailed || dlError ? '重新安装' : '从安装包安装'
                    : `立即下载 (${selectedKernel.sizeMb}MB)`}
                </button>
              </>
            )}
          </div>
        )}
        {selectedUnsupported && (
          <div className="flex items-center justify-between gap-3 px-3 py-2 rounded-sm bg-warning-soft/70 border border-warning/25 text-fine text-warning-dark">
            <div className="flex items-center gap-1.5">
              <AlertTriangle className="w-4 h-4 shrink-0" />
              <span>
                当前系统暂未提供 Chrome {currentMajor} 的预编译内核包，请切换至其他可用版本或在内核设置中手动指定本机内核。
              </span>
            </div>
            {recommendedKernel && (
              <button
                type="button"
                onClick={() => handleSelectCoreVersion(recommendedKernel.major)}
                className="btn btn-primary !h-7 !px-3 !text-micro shrink-0"
              >
                一键对齐 Chrome {recommendedKernel.major}
              </button>
            )}
          </div>
        )}
        {selectedKernel && selectedKernel.installed && (
          <div className="flex items-center gap-1.5 text-micro text-success-dark">
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            <span>{ordinary ? `Chrome ${selectedKernel.version} 内核已就绪` : `已就绪真实 C++ 指纹内核 Chrome ${selectedKernel.version}（非版本伪装）`}</span>
          </div>
        )}
        {ordinary && !selectedKernel && (
          <p className="text-micro text-ink-60">
            {kernelStatus
              ? `未找到 Chrome ${currentMajor} 内核，可选择其他已安装或可安装的版本。`
              : kernelStatusFailed ? '无法读取本机内核状态。' : '正在读取本机内核状态…'}
          </p>
        )}
        {!ordinary && !selectedKernel && (
          <div className="flex items-center justify-between gap-3 px-3 py-2 rounded-sm bg-warning-soft/70 border border-warning/25 text-fine text-warning-dark">
            <div className="flex items-center gap-1.5">
              <AlertTriangle className="w-4 h-4 shrink-0" />
              <span>
                上游指纹内核仓库未发布 Chrome {currentMajor} 独立二进制，建议切换为真实内核以避免版本伪装特征。
              </span>
            </div>
            {recommendedKernel && (
              <button
                type="button"
                onClick={() => handleSelectCoreVersion(recommendedKernel.major)}
                className="btn btn-primary !h-7 !px-3 !text-micro shrink-0"
              >
                一键对齐 Chrome {recommendedKernel.major}
              </button>
            )}
          </div>
        )}
        {!ordinary && fp.osName && fp.osName !== hostOsName && (
          <div className="flex items-center gap-1.5 text-micro text-warning-dark">
            <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
            <span>
              当前宿主机为 {hostOsName}，高风控平台建议保持操作系统为 {hostOsName} 以获得与系统字体/图形栈完全一致的防检测效果。
            </span>
          </div>
        )}
        {!ordinary && fp.ostype === 'iOS' && (
          <div className="flex items-center gap-1.5 text-micro text-warning-dark">
            <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
            <span>
              iOS 模拟底层仍为 Chromium BoringSSL（非 WebKit SecureTransport），高风控移动场景建议优先选用 Android 画像以保持 JA3/JA4 原生一致。
            </span>
          </div>
        )}
        {!ordinary && <div>
          <div className="flex items-center justify-between mb-1">
            <label className="text-fine text-ink-60">User-Agent</label>
            <button
              type="button"
              onClick={() => handleRandomFp(fp.osName)}
              className="link"
            >
              <RefreshCw className="w-3 h-3" />
              <span>换一换</span>
            </button>
          </div>
          <input
            value={fp.userAgent}
            onChange={(e) => updateFp({ userAgent: e.target.value })}
            placeholder="建议自动生成"
            className="field w-full font-mono"
          />
        </div>}
        {ordinary && (
          <StartupOptions value={fp.launchArgs || ''} onChange={(launchArgs) => updateFp({ launchArgs })} />
        )}
      </div>

      {!ordinary && <>
      {/* 5.2 区域与网络 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        <div className="text-caption font-semibold text-ink-80">区域与网络</div>
        <div className="grid grid-cols-2 gap-3">
          <div>
            <div className="flex items-center justify-between mb-1">
              <label className="text-fine text-ink-60">时区</label>
              <label className="inline-flex items-center gap-1 text-fine text-primary cursor-pointer">
                <input
                  type="checkbox"
                  checked={fp.isIpCreateTimeZone}
                  onChange={(e) => updateFp({ isIpCreateTimeZone: e.target.checked })}
                />
                <span>跟随 IP</span>
              </label>
            </div>
            <select
              disabled={fp.isIpCreateTimeZone}
              value={fp.timeZone || 'Asia/Shanghai'}
              onChange={(e) => updateFp({ timeZone: e.target.value })}
              className="field w-full"
            >
              {TIMEZONE_OPTIONS.map((tz) => (
                <option key={tz} value={tz}>
                  {tz}
                </option>
              ))}
            </select>
          </div>
          <Field label="WebRTC">
            <select
              value={fp.webRTC}
              onChange={(e) => updateFp({ webRTC: e.target.value })}
              className="field w-full"
            >
              <option value="3">禁用非代理 UDP（推荐，零泄露）</option>
              <option value="0">替换公网 IP（伪装为代理出口 IP）</option>
              <option value="2">完全禁用 WebRTC</option>
            </select>
          </Field>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <div className="flex items-center justify-between mb-1">
              <label className="text-fine text-ink-60">语言</label>
              <label className="inline-flex items-center gap-1 text-fine text-primary cursor-pointer">
                <input
                  type="checkbox"
                  checked={fp.isIpCreateLanguage}
                  onChange={(e) => updateFp({ isIpCreateLanguage: e.target.checked })}
                />
                <span>跟随 IP</span>
              </label>
            </div>
            <select
              disabled={fp.isIpCreateLanguage}
              value={fp.languages}
              onChange={(e) => updateFp({ languages: e.target.value })}
              className="field w-full"
            >
              {LANGUAGE_OPTIONS.map((l) => (
                <option key={l.value} value={l.value}>
                  {l.label}
                </option>
              ))}
            </select>
          </div>
          <div>
            <div className="flex items-center justify-between mb-1">
              <label className="text-fine text-ink-60">地理位置</label>
              {fp.position === '1' && (
                <label className="inline-flex items-center gap-1 text-fine text-primary cursor-pointer">
                  <input
                    type="checkbox"
                    checked={fp.isIpCreatePosition}
                    onChange={(e) => updateFp({ isIpCreatePosition: e.target.checked })}
                  />
                  <span>跟随 IP</span>
                </label>
              )}
            </div>
            <select
              value={fp.position}
              onChange={(e) => updateFp({ position: e.target.value })}
              className="field w-full"
            >
              <option value="1">允许（自动模拟经纬度）</option>
              <option value="0">询问</option>
              <option value="2">禁止</option>
            </select>
          </div>
        </div>

        {fp.position === '1' && !fp.isIpCreatePosition && (
          <div className="grid grid-cols-3 gap-2.5">
            <input
              value={fp.lat}
              onChange={(e) => updateFp({ lat: e.target.value })}
              placeholder="纬度（如 35.6762）"
              className="field"
            />
            <input
              value={fp.lng}
              onChange={(e) => updateFp({ lng: e.target.value })}
              placeholder="经度（如 139.6503）"
              className="field"
            />
            <input
              value={fp.precisionData}
              onChange={(e) => updateFp({ precisionData: e.target.value })}
              placeholder="精度（米）"
              className="field"
            />
          </div>
        )}
      </div>

      {/* 5.3 显示与图形 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        <div className="text-caption font-semibold text-ink-80">显示与图形</div>
        <div className="grid grid-cols-4 gap-3">
          {windowSizeFields}
          <Field label="分辨率">
            <select
              value={fp.resolution}
              onChange={(e) => updateFp({ resolution: e.target.value })}
              className="field w-full"
            >
              {!RESOLUTION_OPTIONS.includes(fp.resolution) && fp.resolution && (
                <option value={fp.resolution}>{fp.resolution}</option>
              )}
              {RESOLUTION_OPTIONS.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </select>
          </Field>
          <Field label="缩放比 (DPR)">
            <select
              value={String(fp.devicePixelRatio || 1)}
              onChange={(e) => updateFp({ devicePixelRatio: Number(e.target.value) })}
              className="field w-full"
            >
              {!['1', '1.25', '1.5', '2', '2.625', '3'].includes(String(fp.devicePixelRatio || 1)) && (
                <option value={String(fp.devicePixelRatio)}>{fp.devicePixelRatio}x</option>
              )}
              {['1', '1.25', '1.5', '2', '2.625', '3'].map((d) => (
                <option key={d} value={d}>
                  {d}x
                </option>
              ))}
            </select>
          </Field>
        </div>
        <div className="grid grid-cols-3 gap-3">
          <Field label="Canvas">
            <select
              value={fp.canvas}
              onChange={(e) => updateFp({ canvas: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机噪声（C++ 底层）</option>
              <option value="1">真实</option>
            </select>
          </Field>
          <Field label="WebGL 图像">
            <select
              value={fp.webGl}
              onChange={(e) => updateFp({ webGl: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机噪声（C++ 底层）</option>
              <option value="1">真实</option>
            </select>
          </Field>
          <Field label="ClientRects">
            <select
              value={fp.clientRectNoiseEnabled ? '0' : '1'}
              onChange={(e) => updateFp({ clientRectNoiseEnabled: e.target.value === '0' })}
              className="field w-full"
            >
              <option value="0">随机噪声</option>
              <option value="1">真实</option>
            </select>
          </Field>
        </div>
        <div className="grid grid-cols-3 gap-3 pt-1">
          <Field label="设备类型 (PC / 移动端)">
            <select
              value={fp.ostype || 'PC'}
              onChange={(e) => {
                const v = e.target.value;
                if (v === 'Android') {
                  updateFp({
                    ostype: 'Android',
                    resolution: '412x915',
                    devicePixelRatio: 2.625,
                    userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Mobile Safari/537.36',
                  });
                } else if (v === 'iOS') {
                  updateFp({
                    ostype: 'iOS',
                    resolution: '390x844',
                    devicePixelRatio: 3.0,
                    userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1',
                  });
                } else {
                  updateFp({ ostype: 'PC', resolution: '1920x1080', devicePixelRatio: 1.0 });
                }
              }}
              className="field w-full"
            >
              <option value="PC">PC 电脑端</option>
              <option value="Android">Android 手机端</option>
              <option value="iOS">iOS 苹果手机端</option>
            </select>
          </Field>
          <Field label="WebGL 厂商 (Vendor)">
            <input
              value={fp.webglVendor || ''}
              onChange={(e) => updateFp({ webglMetaMode: '1', webglVendor: e.target.value })}
              placeholder="Google Inc. (NVIDIA)"
              className="field w-full"
            />
          </Field>
          <Field label="WebGL 渲染器 (Renderer)">
            <input
              value={fp.webglRenderer || ''}
              onChange={(e) => updateFp({ webglMetaMode: '1', webglRenderer: e.target.value })}
              placeholder="ANGLE (NVIDIA, RTX 3060...)"
              className="field w-full"
            />
          </Field>
        </div>
      </div>

      {/* 5.4 媒体与设备 + 5.5 安全与隐私 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        <div className="text-caption font-semibold text-ink-80">媒体与设备 · 安全与隐私</div>
        <div className="grid grid-cols-3 gap-3">
          <Field label="AudioContext">
            <select
              value={fp.audioContext}
              onChange={(e) => updateFp({ audioContext: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机噪声</option>
              <option value="1">真实</option>
            </select>
          </Field>
          <Field label="媒体设备 ID">
            <select
              value={fp.mediaDevice || '0'}
              onChange={(e) => updateFp({ mediaDevice: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机匹配</option>
              <option value="1">真实设备</option>
            </select>
          </Field>
          <Field label="Speech Voices">
            <select
              value={fp.speechVoices || '0'}
              onChange={(e) => updateFp({ speechVoices: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机匹配</option>
              <option value="1">真实</option>
            </select>
          </Field>
          <Field label="设备名称 (ComputerName)">
            <input
              value={fp.computerName || ''}
              onChange={(e) => updateFp({ computerName: e.target.value })}
              placeholder="DESKTOP-XXXXXX"
              className="field w-full font-mono"
            />
          </Field>
          <Field label="MAC 地址">
            <input
              value={fp.macAddress || ''}
              onChange={(e) => updateFp({ macAddress: e.target.value })}
              placeholder="AA-BB-CC-DD-EE-FF"
              className="field w-full font-mono"
            />
          </Field>
          <Field label="端口扫描保护白名单">
            <input
              value={fp.portScanWhitelist || ''}
              onChange={(e) => updateFp({ portScanProtect: true, portScanWhitelist: e.target.value })}
              placeholder="如 80,443 (留空拦截全部)"
              className="field w-full"
            />
          </Field>
          <Field label="字体">
            <select
              value={fp.fontType}
              onChange={(e) => updateFp({ fontType: e.target.value })}
              className="field w-full"
            >
              <option value="0">随机替换</option>
              <option value="1">真实</option>
            </select>
          </Field>
          <Field label="SSL 禁用特性">
            <input
              value={fp.sslDisableFeatures || ''}
              onChange={(e) => updateFp({ sslDisableFeatures: e.target.value })}
              placeholder="选填（十六进制套件）"
              className="field w-full"
            />
          </Field>
          <Field label="Do Not Track">
            <select
              value={fp.doNotTrack}
              onChange={(e) => updateFp({ doNotTrack: e.target.value })}
              className="field w-full"
            >
              <option value="0">默认</option>
              <option value="1">开启</option>
              <option value="2">关闭</option>
            </select>
          </Field>
        </div>
      </div>

      {/* 5.6 硬件与高级 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        <div className="text-caption font-semibold text-ink-80">硬件与高级</div>
        <div className="grid grid-cols-3 gap-3">
          <Field label="CPU 核心数">
            <select
              value={fp.hardwareConcurrency}
              onChange={(e) => updateFp({ hardwareConcurrency: e.target.value })}
              className="field w-full"
            >
              {!['2', '4', '6', '8', '10', '11', '12', '14', '16'].includes(String(fp.hardwareConcurrency)) &&
                fp.hardwareConcurrency && (
                  <option value={fp.hardwareConcurrency}>{fp.hardwareConcurrency} 核</option>
                )}
              {['2', '4', '6', '8', '10', '11', '12', '14', '16'].map((c) => (
                <option key={c} value={c}>
                  {c} 核
                </option>
              ))}
            </select>
          </Field>
          <Field label="设备内存">
            <select
              value={fp.deviceMemory}
              onChange={(e) => updateFp({ deviceMemory: e.target.value })}
              className="field w-full"
            >
              {['2', '4', '8', '16', '32'].map((m) => (
                <option key={m} value={m}>
                  {m} GB
                </option>
              ))}
            </select>
          </Field>
          <Field label="指纹种子 (Seed)">
            <input
              type="number"
              value={fp.seed}
              onChange={(e) => updateFp({ seed: Number(e.target.value) })}
              className="field w-full font-mono"
            />
          </Field>
        </div>
        <Field label="自定义启动参数（逗号分隔）">
          <input
            value={fp.launchArgs || ''}
            onChange={(e) => updateFp({ launchArgs: e.target.value })}
            placeholder="选填，如 --force-dark-mode"
            className="field w-full font-mono"
          />
        </Field>
      </div>
      </>}
    </div>
  </>
  );
};
