import React, { useState } from 'react';
import { AlertCircle, CheckCircle2, Eye, EyeOff, Loader2, Wifi } from 'lucide-react';
import type { BrowserProfile, IpGeoResult, ProxyItem } from '../../../types';
import { Field, Segment } from '../../ui';
import { SectionHeading } from './parts';

interface ProxySectionProps {
  form: Partial<BrowserProfile>;
  setForm: React.Dispatch<React.SetStateAction<Partial<BrowserProfile>>>;
  proxies: ProxyItem[];
  handleHostBlur: () => void;
  checkingProxy: boolean;
  handleCheckProxy: () => Promise<void>;
  checkRes: IpGeoResult | null;
  checkErr: string;
}

export const ProxySection: React.FC<ProxySectionProps> = ({ form, setForm, proxies, handleHostBlur, checkingProxy, handleCheckProxy, checkRes, checkErr }) => {
  const [showProxyPwd, setShowProxyPwd] = useState(false);

  return (
  <>
    <SectionHeading title="代理设置" />
    <div className="space-y-4">
      <Field label="代理方式">
        <div>
          <Segment
            label="代理方式"
            value={form.proxyMethod === 3 ? 'pool' : 'custom'}
            onChange={(v) => {
              if (v === 'pool') {
                const currentPoolProxy = proxies.find((p) => p.id === (form.proxyId || ''));
                setForm({
                  ...form,
                  proxyMethod: 3,
                  proxyId: currentPoolProxy ? currentPoolProxy.id : '',
                  proxyType: currentPoolProxy ? currentPoolProxy.proxyType : 'noproxy',
                  host: currentPoolProxy ? currentPoolProxy.host : '',
                  port: currentPoolProxy ? currentPoolProxy.port : 0,
                  proxyUserName: currentPoolProxy ? currentPoolProxy.proxyUserName : '',
                  proxyPassword: currentPoolProxy ? currentPoolProxy.proxyPassword : '',
                  enableSocks5Udp: currentPoolProxy ? Boolean(currentPoolProxy.enableSocks5Udp) : false,
                });
              } else {
                setForm({ ...form, proxyMethod: 2, proxyId: '' });
              }
            }}
            options={[
              ['custom', '自定义代理'],
              ['pool', '从代理 IP 池选择'],
            ]}
          />
        </div>
      </Field>

      {form.proxyMethod === 3 ? (
        <Field label="选择代理 IP">
          <select
            value={form.proxyId || ''}
            onChange={(e) => {
              const pid = e.target.value;
              const px = proxies.find((p) => p.id === pid);
              setForm({
                ...form,
                proxyId: pid,
                proxyType: px ? px.proxyType : 'noproxy',
                host: px ? px.host : '',
                port: px ? px.port : 0,
                proxyUserName: px ? px.proxyUserName : '',
                proxyPassword: px ? px.proxyPassword : '',
                enableSocks5Udp: px ? Boolean(px.enableSocks5Udp) : false,
              });
            }}
            className="field w-full"
          >
            <option value="">-- 请选择代理池中的代理（留空则直连） --</option>
            {proxies.map((p) => (
              <option key={p.id} value={p.id}>
                [{p.proxyType.toUpperCase()}] {p.host}:{p.port}
                {p.countryName ? ` (${p.countryName})` : ''}
              </option>
            ))}
          </select>
        </Field>
      ) : (
        <div className="space-y-3.5">
          <Field label="代理类型">
            <select
              value={form.proxyType || 'noproxy'}
              onChange={(e) => setForm({ ...form, proxyType: e.target.value })}
              className="field w-full"
            >
              <option value="noproxy">不使用代理（直连本地网络）</option>
              <option value="socks5">SOCKS5</option>
              <option value="http">HTTP</option>
              <option value="https">HTTPS</option>
              <option value="ssh">SSH 隧道</option>
            </select>
          </Field>

          {form.proxyType && form.proxyType !== 'noproxy' && (
            <>
              <div className="grid grid-cols-3 gap-3">
                <Field label="代理主机" className="col-span-2">
                  <input
                    value={form.host || ''}
                    onChange={(e) => setForm({ ...form, host: e.target.value })}
                    onBlur={handleHostBlur}
                    placeholder="支持“代理类型://主机:端口:账号:密码”自动拆分"
                    className="field w-full"
                  />
                </Field>
                <Field label="代理端口">
                  <input
                    type="number"
                    value={form.port || ''}
                    onChange={(e) => setForm({ ...form, port: Number(e.target.value) })}
                    placeholder="请输入端口"
                    className="field w-full"
                  />
                </Field>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <Field label="代理账号">
                  <input
                    value={form.proxyUserName || ''}
                    onChange={(e) => setForm({ ...form, proxyUserName: e.target.value })}
                    placeholder="请输入账号（选填）"
                    className="field w-full"
                  />
                </Field>
                <Field label="代理密码">
                  <div className="relative min-w-0">
                    <input
                      type={showProxyPwd ? 'text' : 'password'}
                      value={form.proxyPassword || ''}
                      onChange={(e) => setForm({ ...form, proxyPassword: e.target.value })}
                      placeholder="请输入密码（选填）"
                      className="field w-full !pr-9"
                    />
                    <button
                      type="button"
                      onClick={() => setShowProxyPwd((v) => !v)}
                      title={showProxyPwd ? '隐藏密码' : '显示密码'}
                      aria-label={showProxyPwd ? '隐藏密码' : '显示密码'}
                      className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-48 hover:text-ink transition-colors p-0.5"
                    >
                      {showProxyPwd ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                    </button>
                  </div>
                </Field>
              </div>
            </>
          )}
        </div>
      )}

      <div className="flex items-center gap-3 pt-1">
        <button
          type="button"
          disabled={checkingProxy}
          onClick={handleCheckProxy}
          className="btn btn-pearl"
        >
          {checkingProxy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Wifi className="w-3.5 h-3.5" />}
          <span>代理检测</span>
        </button>
        {checkRes && (
          <span className="tag tag-success tnum">
            <CheckCircle2 className="w-3.5 h-3.5" />
            {checkRes.ip} · {checkRes.countryName} ({checkRes.countryCode}) · {checkRes.timeZone} · {checkRes.latencyMs}ms
          </span>
        )}
        {checkErr && (
          <span className="tag tag-danger">
            <AlertCircle className="w-3.5 h-3.5" />
            {checkErr}
          </span>
        )}
      </div>
    </div>
  </>
  );
};
