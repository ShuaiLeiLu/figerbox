/** 识别「类型://主机:端口:账号:密码」一类的整串代理。 */
export function parseProxyQuickString(raw: string): {
  proxyType?: string;
  host: string;
  port?: number;
  username?: string;
  password?: string;
} | null {
  const s = raw.trim();
  if (!s || (!s.includes(':') && !s.includes('@'))) return null;
  let proxyType: string | undefined;
  let body = s;
  const schemeIdx = body.indexOf('://');
  if (schemeIdx !== -1) {
    const scheme = body.slice(0, schemeIdx).toLowerCase();
    if (['http', 'https', 'socks5', 'ssh'].includes(scheme)) {
      proxyType = scheme;
      body = body.slice(schemeIdx + 3);
    }
  }
  if (body.includes('@')) {
    const [auth, hp] = body.split('@');
    const [u, p] = auth.split(':');
    const lastColon = hp.lastIndexOf(':');
    if (lastColon === -1) return null;
    const port = Number(hp.slice(lastColon + 1));
    if (!port) return null;
    return { proxyType, host: hp.slice(0, lastColon), port, username: u || '', password: p || '' };
  }
  const parts = body.split(':');
  if (parts.length >= 2 && Number(parts[1]) > 0) {
    return {
      proxyType,
      host: parts[0],
      port: Number(parts[1]),
      username: parts[2] || '',
      password: parts[3] || '',
    };
  }
  return null;
}
