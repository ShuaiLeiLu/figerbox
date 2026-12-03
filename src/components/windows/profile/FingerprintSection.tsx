import React from 'react';
import { RefreshCw } from 'lucide-react';
import type { BrowserFingerPrint } from '../../../types';
import { Field } from '../../ui';
import { LANGUAGE_OPTIONS, RESOLUTION_OPTIONS, TIMEZONE_OPTIONS } from './constants';
import { SectionHeading } from './parts';

interface FingerprintSectionProps {
  fp: BrowserFingerPrint;
  handleRandomFp: (osName?: string) => Promise<void>;
  updateFp: (patch: Partial<BrowserFingerPrint>) => void;
}

export const FingerprintSection: React.FC<FingerprintSectionProps> = ({ fp, handleRandomFp, updateFp }) => (
  <>
    <SectionHeading title="指纹设置" />
    <div className="space-y-4">
      {/* 5.1 浏览器与系统 */}
      <div className="rounded-md border border-black/[0.05] bg-parchment/75 p-4 space-y-3">
        <div className="text-caption font-semibold text-ink-80">浏览器与系统</div>
        <div className="grid grid-cols-3 gap-3">
          <Field label="浏览器内核版本">
            <input
              readOnly
              value={`Chrome ${fp.coreVersion || '148'}`}
              className="field w-full"
            />
          </Field>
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
        </div>
        <div>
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
        </div>
      </div>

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
              <option value="3">替换（禁用非代理 UDP，推荐）</option>
              <option value="2">禁用 WebRTC</option>
              <option value="0">真实（使用本地真实 IP）</option>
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
        <div className="grid grid-cols-3 gap-3">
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
          <Field label="分辨率">
            <select
              value={fp.resolution}
              onChange={(e) => updateFp({ resolution: e.target.value })}
              className="field w-full"
            >
              {RESOLUTION_OPTIONS.map((r) => (
                <option key={r} value={r}>
                  {r}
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
              value={fp.webGL}
              onChange={(e) => updateFp({ webGL: e.target.value })}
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
              {['2', '4', '6', '8', '12', '16'].map((c) => (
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
    </div>
  </>
);
