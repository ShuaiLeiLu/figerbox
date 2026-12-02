import React, { useEffect, useState } from 'react';
import { X, Wifi, Loader2 } from 'lucide-react';
import { api } from '../api';
import type { IpGeoResult, ProxyItem } from '../types';

interface ProxyModalProps {
  open: boolean;
  mode: 'single' | 'batch';
  editing: ProxyItem | null;
  onClose: () => void;
  onSaved: () => void;
  onNotify: (msg: string, type?: 'success' | 'error' | 'info') => void;
}

export const ProxyModal: React.FC<ProxyModalProps> = ({
  open,
  mode,
  editing,
  onClose,
  onSaved,
  onNotify,
}) => {
  const [name, setName] = useState('');
  const [proxyType, setProxyType] = useState('socks5');
  const [host, setHost] = useState('');
  const [port, setPort] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [enableUdp, setEnableUdp] = useState(false);
  const [remark, setRemark] = useState('');
  const [batchLines, setBatchLines] = useState('');
  const [checking, setChecking] = useState(false);
  const [checkRes, setCheckRes] = useState<IpGeoResult | null>(null);
  const [checkErr, setCheckErr] = useState('');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setCheckRes(null);
      setCheckErr('');
      if (editing) {
        setName(editing.name || '');
        setProxyType(editing.proxyType || 'socks5');
        setHost(editing.host || '');
        setPort(String(editing.port || ''));
        setUsername(editing.proxyUserName || '');
        setPassword(editing.proxyPassword || '');
        setEnableUdp(!!editing.enableSocks5Udp);
        setRemark(editing.remark || '');
      } else {
        setName('');
        setProxyType('socks5');
        setHost('');
        setPort('');
        setUsername('');
        setPassword('');
        setEnableUdp(false);
        setRemark('');
        setBatchLines('');
      }
    }
  }, [open, editing, mode]);

  if (!open) return null;

  const handleCheck = async () => {
    if (!host.trim() || !Number(port)) {
      onNotify('请先输入代理主机和端口', 'error');
      return;
    }
    setChecking(true);
    setCheckRes(null);
    setCheckErr('');
    try {
      const res = await api.checkAgent({
        proxyType,
        host: host.trim(),
        port: Number(port),
        proxyUserName: username.trim(),
        proxyPassword: password,
      });
      setCheckRes(res);
    } catch (e: unknown) {
      setCheckErr(String((e as Error).message || e));
    } finally {
      setChecking(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      if (mode === 'batch') {
        if (!batchLines.trim()) {
          onNotify('请输入代理列表', 'error');
          setSaving(false);
          return;
        }
        const res = await api.batchAddProxies(proxyType, batchLines);
        onNotify(`成功导入 ${res.added} 条代理${res.failed ? `，失败 ${res.failed} 条` : ''}`, 'success');
      } else {
        if (!host.trim() || !Number(port)) {
          onNotify('请输入有效的代理主机和端口', 'error');
          setSaving(false);
          return;
        }
        const payload: Partial<ProxyItem> = {
          id: editing?.id || '',
          name: name.trim() || `${host.trim()}:${port.trim()}`,
          proxyType,
          host: host.trim(),
          port: Number(port),
          proxyUserName: username.trim(),
          proxyPassword: password,
          enableSocks5Udp: enableUdp,
          remark: remark.trim(),
          lastIp: checkRes?.ip || editing?.lastIp || '',
          countryName: checkRes?.countryName || editing?.countryName || '',
          countryCode: checkRes?.countryCode || editing?.countryCode || '',
          city: checkRes?.city || editing?.city || '',
          timeZone: checkRes?.timeZone || editing?.timeZone || '',
          latitude: checkRes?.latitude ?? editing?.latitude ?? null,
          longitude: checkRes?.longitude ?? editing?.longitude ?? null,
          languages: checkRes?.languages || editing?.languages || '',
          latencyMs: checkRes?.latencyMs ?? editing?.latencyMs ?? null,
          status: checkRes ? 1 : editing?.status ?? 0,
        };
        if (editing) {
          await api.updateProxy(payload);
          onNotify('代理已更新', 'success');
        } else {
          await api.addProxy(payload);
          onNotify('代理已添加', 'success');
        }
      }
      onSaved();
      onClose();
    } catch (err: unknown) {
      onNotify(String((err as Error).message || err), 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35">
      <form onSubmit={handleSubmit} className="w-[500px] rounded-xl bg-white shadow-2xl border border-[#e5ebf5] overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[#edf2fa] bg-[#f8faff]">
          <span className="font-semibold text-[15px]">
            {mode === 'batch' ? '批量导入代理 IP' : editing ? '编辑代理 IP' : '添加代理 IP'}
          </span>
          <button type="button" onClick={onClose} className="text-[#64748b] hover:text-[#1f2937]">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 space-y-3.5 text-[13px]">
          {mode === 'batch' ? (
            <>
              <div>
                <label className="block text-[12px] text-[#475569] mb-1">默认代理协议</label>
                <select
                  value={proxyType}
                  onChange={(e) => setProxyType(e.target.value)}
                  className="w-full h-9 px-3 rounded-md border border-[#d6dfee] bg-white"
                >
                  <option value="socks5">SOCKS5</option>
                  <option value="http">HTTP</option>
                  <option value="https">HTTPS</option>
                  <option value="ssh">SSH</option>
                </select>
              </div>
              <div>
                <label className="block text-[12px] text-[#475569] mb-1">
                  每行一条代理，支持以下格式：
                </label>
                <div className="text-[11px] text-[#64748b] mb-1.5 space-y-0.5 bg-[#f8fafc] p-2 rounded border border-[#e5ebf5]">
                  <div>host:port</div>
                  <div>host:port:username:password</div>
                  <div>socks5://username:password@host:port</div>
                </div>
                <textarea
                  rows={8}
                  value={batchLines}
                  onChange={(e) => setBatchLines(e.target.value)}
                  placeholder={'1.2.3.4:1080:user:pass\nsocks5://user:pass@5.6.7.8:1080'}
                  className="w-full px-3 py-2 rounded-md border border-[#d6dfee] font-mono text-[12px] focus:outline-none focus:border-[#2468f2]"
                />
              </div>
            </>
          ) : (
            <>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">代理名称</label>
                  <input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="选填，默认主机:端口"
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">代理协议</label>
                  <select
                    value={proxyType}
                    onChange={(e) => setProxyType(e.target.value)}
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee] bg-white"
                  >
                    <option value="socks5">SOCKS5</option>
                    <option value="http">HTTP</option>
                    <option value="https">HTTPS</option>
                    <option value="ssh">SSH</option>
                  </select>
                </div>
              </div>

              <div className="grid grid-cols-3 gap-3">
                <div className="col-span-2">
                  <label className="block text-[12px] text-[#475569] mb-1">
                    代理主机 <span className="text-red-500">*</span>
                  </label>
                  <input
                    value={host}
                    onChange={(e) => setHost(e.target.value)}
                    onBlur={() => {
                      const s = host.trim();
                      if (!s || (!s.includes(':') && !s.includes('@'))) return;
                      let body = s;
                      const si = body.indexOf('://');
                      if (si !== -1) {
                        const sc = body.slice(0, si).toLowerCase();
                        if (['http', 'https', 'socks5', 'ssh'].includes(sc)) {
                          setProxyType(sc);
                          body = body.slice(si + 3);
                        }
                      }
                      if (body.includes('@')) {
                        const [auth, hp] = body.split('@');
                        const [u, p] = auth.split(':');
                        const lc = hp.lastIndexOf(':');
                        if (lc !== -1 && Number(hp.slice(lc + 1)) > 0) {
                          setHost(hp.slice(0, lc));
                          setPort(hp.slice(lc + 1));
                          if (u) setUsername(u);
                          if (p) setPassword(p);
                        }
                      } else {
                        const parts = body.split(':');
                        if (parts.length >= 2 && Number(parts[1]) > 0) {
                          setHost(parts[0]);
                          setPort(parts[1]);
                          if (parts[2]) setUsername(parts[2]);
                          if (parts[3]) setPassword(parts[3]);
                        }
                      }
                    }}
                    placeholder="支持“代理类型://主机:端口:账号:密码”自动拆分"
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">
                    端口 <span className="text-red-500">*</span>
                  </label>
                  <input
                    type="number"
                    value={port}
                    onChange={(e) => setPort(e.target.value)}
                    placeholder="1080"
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">代理账号</label>
                  <input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="选填"
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                  />
                </div>
                <div>
                  <label className="block text-[12px] text-[#475569] mb-1">代理密码</label>
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder="选填"
                    className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                  />
                </div>
              </div>

              <div>
                <label className="block text-[12px] text-[#475569] mb-1">备注</label>
                <input
                  value={remark}
                  onChange={(e) => setRemark(e.target.value)}
                  placeholder="选填备注信息"
                  className="w-full h-9 px-3 rounded-md border border-[#d6dfee]"
                />
              </div>

              <div className="flex items-center justify-between pt-1">
                <button
                  type="button"
                  onClick={handleCheck}
                  disabled={checking}
                  className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-[#2468f2] text-[#2468f2] text-[12px] hover:bg-[#edf3ff] disabled:opacity-50"
                >
                  {checking ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Wifi className="w-3.5 h-3.5" />}
                  {checking ? '检测中...' : '代理检测'}
                </button>
                {checkRes && (
                  <span className="text-[12px] text-emerald-600">
                    连通成功：{checkRes.ip} · {checkRes.countryName} ({checkRes.countryCode}) · {checkRes.latencyMs}ms
                  </span>
                )}
                {checkErr && <span className="text-[12px] text-red-500">{checkErr}</span>}
              </div>
            </>
          )}
        </div>

        <div className="flex justify-end gap-2 px-5 py-3 border-t border-[#edf2fa] bg-[#fafcff]">
          <button type="button" onClick={onClose} className="px-4 py-1.5 rounded-md border border-[#d6dfee] bg-white text-[#475569]">
            取消
          </button>
          <button type="submit" disabled={saving} className="px-4 py-1.5 rounded-md bg-[#2468f2] text-white hover:bg-[#1d56d8] disabled:opacity-50">
            {saving ? '保存中...' : '确定'}
          </button>
        </div>
      </form>
    </div>
  );
};
