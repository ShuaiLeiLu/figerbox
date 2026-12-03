import React from 'react';
import { AlertCircle, CheckCircle2, Loader2, Wifi } from 'lucide-react';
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

export const ProxySection: React.FC<ProxySectionProps> = ({ form, setForm, proxies, handleHostBlur, checkingProxy, handleCheckProxy, checkRes, checkErr }) => (
  <>
    <SectionHeading title="代理设置" />
    <div className="space-y-4">
      <Field label="代理方式">
        <div>
          <Segment
            label="代理方式"
            value={form.proxyMethod === 3 ? 'pool' : 'custom'}
            onChange={(v) => setForm({ ...form, proxyMethod: v === 'pool' ? 3 : 2 })}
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
              });
            }}
            className="field w-full"
          >
            <option value="">-- 请选择代理池中的代理 --</option>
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
                  <input
                    type="password"
                    value={form.proxyPassword || ''}
                    onChange={(e) => setForm({ ...form, proxyPassword: e.target.value })}
                    placeholder="请输入密码（选填）"
                    className="field w-full"
                  />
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
          <span className="inline-flex items-center gap-1.5 text-fine text-success bg-success-soft border border-hairline px-3 py-1 rounded-sm">
            <CheckCircle2 className="w-3.5 h-3.5" />
            {checkRes.ip} · {checkRes.countryName} ({checkRes.countryCode}) · {checkRes.timeZone} · {checkRes.latencyMs}ms
          </span>
        )}
        {checkErr && (
          <span className="inline-flex items-center gap-1.5 text-fine text-danger bg-danger-soft border border-hairline px-3 py-1 rounded-sm">
            <AlertCircle className="w-3.5 h-3.5" />
            {checkErr}
          </span>
        )}
      </div>
    </div>
  </>
);
