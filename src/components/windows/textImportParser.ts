import { parseProxyQuickString } from './profile/parseProxy';

export type ImportColumnField =
  | 'name'
  | 'username'
  | 'password'
  | 'faSecretKey'
  | 'proxy'
  | 'cookie'
  | 'url'
  | 'platform'
  | 'tags'
  | 'remark'
  | 'ignore';

export interface ColumnFieldMeta {
  value: ImportColumnField;
  label: string;
  sample: string;
}

export const IMPORT_COLUMN_FIELDS: ColumnFieldMeta[] = [
  { value: 'username', label: '账号 / 用户名', sample: 'user01@gmail.com' },
  { value: 'password', label: '登录密码', sample: 'Pass123456' },
  { value: 'faSecretKey', label: '2FA 秘钥', sample: 'JBSWY3DPEHPK3PXP' },
  { value: 'name', label: '窗口名称', sample: '美区账号01' },
  { value: 'remark', label: '备注', sample: 'backup@mail.com' },
  { value: 'proxy', label: '代理信息', sample: 'socks5://1.2.3.4:1080:u:p' },
  { value: 'cookie', label: 'Cookie', sample: '[{"name":"sid",...}]' },
  { value: 'url', label: '打开网址', sample: 'https://accounts.google.com/' },
  { value: 'platform', label: '平台', sample: 'Gmail邮箱' },
  { value: 'tags', label: '标签', sample: '新号,美区' },
  { value: 'ignore', label: '忽略此列', sample: '—' },
];

export interface TextFormatPreset {
  id: string;
  label: string;
  columns: ImportColumnField[];
}

export const TEXT_FORMAT_PRESETS: TextFormatPreset[] = [
  {
    id: 'user_pass_remark',
    label: '账号 / 密码 / 备注',
    columns: ['username', 'password', 'remark'],
  },
  {
    id: 'user_pass_2fa',
    label: '账号 / 密码 / 2FA',
    columns: ['username', 'password', 'faSecretKey'],
  },
  {
    id: 'name_user_pass',
    label: '窗口名称 / 账号 / 密码',
    columns: ['name', 'username', 'password'],
  },
  {
    id: 'user_pass_2fa_remark',
    label: '账号 / 密码 / 2FA / 备注',
    columns: ['username', 'password', 'faSecretKey', 'remark'],
  },
  {
    id: 'name_user_pass_2fa_remark',
    label: '名称 / 账号 / 密码 / 2FA / 备注',
    columns: ['name', 'username', 'password', 'faSecretKey', 'remark'],
  },
  {
    id: 'user_pass_proxy_remark',
    label: '账号 / 密码 / 代理 / 备注',
    columns: ['username', 'password', 'proxy', 'remark'],
  },
  {
    id: 'user_pass_cookie',
    label: '账号 / 密码 / Cookie',
    columns: ['username', 'password', 'cookie'],
  },
  {
    id: 'name_only',
    label: '仅窗口名称',
    columns: ['name'],
  },
];

export type DelimiterPresetKey = '---' | '----' | '|' | '\t' | ',' | ':' | 'custom';

export const DELIMITER_OPTIONS: { key: DelimiterPresetKey; label: string; display: string }[] = [
  { key: '---', label: '--- (三横杠)', display: '---' },
  { key: '----', label: '---- (四横杠)', display: '----' },
  { key: '|', label: '| (竖线)', display: '|' },
  { key: '\t', label: 'Tab (制表符)', display: 'Tab' },
  { key: ',', label: ', (逗号)', display: ',' },
  { key: ':', label: ': (冒号)', display: ':' },
  { key: 'custom', label: '自定义分隔符', display: '自定义' },
];

export interface ImportDefaults {
  platform: string;
  url: string;
  groupId: string;
  osName: string;
  namePrefix: string;
  tags: string;
  remark: string;
  defaultProxyProtocol?: string;
}

export interface ParsedImportRow {
  lineNo: number;
  name: string;
  groupId: string;
  platform: string;
  url: string;
  username: string;
  password: string;
  faSecretKey: string;
  tags: string;
  remark: string;
  cookie: string;
  osName: string;
  proxyType: string;
  host: string;
  port: number;
  proxyUserName: string;
  proxyPassword: string;
  hasInlineProxy: boolean;
}

/** Auto-detect common multi-character or structural delimiters from pasted lines. */
export function detectTextDelimiter(text: string): Exclude<DelimiterPresetKey, 'custom'> | null {
  const lines = text
    .replace(/^\uFEFF/, '')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean)
    .slice(0, 12);

  if (lines.length === 0) return null;

  // Check longer delimiters first (e.g. "----" before "---")
  const candidates: Exclude<DelimiterPresetKey, 'custom'>[] = ['----', '---', '\t', '|', ','];
  for (const sep of candidates) {
    const matched = lines.filter((line) => line.includes(sep)).length;
    if (matched >= Math.ceil(lines.length * 0.6)) {
      return sep;
    }
  }
  return null;
}

/** Split raw text into trimmed cell arrays (non-empty lines only). */
export function splitDelimitedLines(
  text: string,
  delimiter: string,
  skipFirstLine = false
): { lineNo: number; cells: string[] }[] {
  const rawLines = text.replace(/^\uFEFF/, '').split(/\r?\n/);
  const result: { lineNo: number; cells: string[] }[] = [];
  let skippedHeader = false;

  for (let i = 0; i < rawLines.length; i++) {
    const line = rawLines[i].trim();
    if (!line) continue;
    if (skipFirstLine && !skippedHeader) {
      skippedHeader = true;
      continue;
    }
    const cells = delimiter
      ? line.split(delimiter).map((c) => c.trim())
      : [line];
    result.push({ lineNo: i + 1, cells });
  }
  return result;
}

function mergeTags(baseTags: string, rowTags: string): string {
  const parts = `${baseTags},${rowTags}`
    .split(/[,，]/)
    .map((s) => s.trim())
    .filter(Boolean);
  return Array.from(new Set(parts)).join(',');
}

function mergeRemarks(baseRemark: string, rowParts: string[]): string {
  const cleaned = [baseRemark.trim(), ...rowParts.map((s) => s.trim())].filter(Boolean);
  return cleaned.join(' | ');
}

function resolveWindowName(
  explicitName: string,
  username: string,
  defaults: ImportDefaults,
  index: number
): string {
  if (explicitName.trim()) return explicitName.trim();
  const prefix = defaults.namePrefix.trim();
  if (prefix) return `${prefix}_${index + 1}`;
  if (username.trim()) return username.trim();
  if (defaults.platform.trim()) return `${defaults.platform.trim()}_${index + 1}`;
  return `导入窗口_${index + 1}`;
}

export function buildTextPlaceholder(columns: ImportColumnField[], delimiter: string): string {
  const sep = delimiter || '---';
  const fieldByKey = new Map(IMPORT_COLUMN_FIELDS.map((f) => [f.value, f]));
  const activeCols = columns.length ? columns : (['username', 'password', 'remark'] as ImportColumnField[]);

  const sample1 = activeCols
    .map((c) => fieldByKey.get(c)?.sample || 'xxx')
    .join(sep);
  const sample2 = activeCols
    .map((c) => {
      switch (c) {
        case 'username':
          return 'user02@gmail.com';
        case 'password':
          return 'Pass654321';
        case 'faSecretKey':
          return 'MZXW6YTBOI222222';
        case 'name':
          return '美区账号02';
        case 'remark':
          return 'recovery02@mail.com';
        case 'proxy':
          return 'http://5.6.7.8:8080:user:pass';
        case 'cookie':
          return '[{"name":"token","value":"xyz"}]';
        case 'url':
          return 'https://accounts.google.com/';
        case 'platform':
          return 'Gmail邮箱';
        case 'tags':
          return '主力';
        default:
          return '—';
      }
    })
    .join(sep);

  const sepLabel = sep === '\t' ? 'Tab' : sep;
  return `每行一条记录，按分隔符「${sepLabel}」拆分，可直接粘贴：\n${sample1}\n${sample2}`;
}

export function parseDelimitedText(
  text: string,
  delimiter: string,
  columnMapping: ImportColumnField[],
  defaults: ImportDefaults,
  skipFirstLine = false
): { rows: ParsedImportRow[]; maxCols: number; sampleCells: string[] } {
  const split = splitDelimitedLines(text, delimiter, skipFirstLine);
  let maxCols = 0;
  for (const item of split) {
    if (item.cells.length > maxCols) maxCols = item.cells.length;
  }
  const sampleCells = split[0]?.cells || [];

  const rows: ParsedImportRow[] = split.map((item, idx) => {
    let explicitName = '';
    let username = '';
    let password = '';
    let faSecretKey = '';
    let cookie = '';
    let rowUrl = '';
    let rowPlatform = '';
    let rowTags = '';
    let rawProxy = '';
    const remarkParts: string[] = [];

    for (let colIdx = 0; colIdx < item.cells.length; colIdx++) {
      const val = item.cells[colIdx] || '';
      if (!val) continue;
      // Extra columns beyond configured mapping default to remark so no account data is lost
      const field: ImportColumnField = columnMapping[colIdx] ?? 'remark';
      switch (field) {
        case 'name':
          explicitName = explicitName ? `${explicitName} ${val}` : val;
          break;
        case 'username':
          username = val;
          break;
        case 'password':
          password = val;
          break;
        case 'faSecretKey':
          faSecretKey = val;
          break;
        case 'proxy':
          rawProxy = val;
          break;
        case 'cookie':
          cookie = val;
          break;
        case 'url':
          rowUrl = val;
          break;
        case 'platform':
          rowPlatform = val;
          break;
        case 'tags':
          rowTags = rowTags ? `${rowTags},${val}` : val;
          break;
        case 'remark':
          remarkParts.push(val);
          break;
        case 'ignore':
          break;
      }
    }

    let proxyType = 'noproxy';
    let host = '';
    let port = 0;
    let proxyUserName = '';
    let proxyPassword = '';
    let hasInlineProxy = false;

    if (rawProxy) {
      const parsedPx = parseProxyQuickString(rawProxy);
      if (parsedPx && parsedPx.host && parsedPx.port && parsedPx.port > 0) {
        proxyType = parsedPx.proxyType || defaults.defaultProxyProtocol || 'socks5';
        host = parsedPx.host;
        port = parsedPx.port;
        proxyUserName = parsedPx.username || '';
        proxyPassword = parsedPx.password || '';
        hasInlineProxy = true;
      } else {
        // Keep unparsed proxy text in remark so user notices and doesn't lose it
        remarkParts.push(rawProxy);
      }
    }

    const platform = rowPlatform || defaults.platform.trim();
    const url = rowUrl || defaults.url.trim();
    const name = resolveWindowName(explicitName, username, defaults, idx);

    return {
      lineNo: item.lineNo,
      name,
      groupId: defaults.groupId,
      platform,
      url,
      username,
      password,
      faSecretKey,
      tags: mergeTags(defaults.tags, rowTags),
      remark: mergeRemarks(defaults.remark, remarkParts),
      cookie,
      osName: defaults.osName || 'Windows',
      proxyType,
      host,
      port,
      proxyUserName,
      proxyPassword,
      hasInlineProxy,
    };
  });

  return { rows, maxCols, sampleCells };
}
