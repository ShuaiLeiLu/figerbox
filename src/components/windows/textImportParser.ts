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
    id: 'card_user_pass_recovery_2fa_remark',
    label: '卡密 (账号 / 密码 / 辅邮 / 2FA / 备注)',
    columns: ['username', 'password', 'remark', 'faSecretKey', 'remark', 'remark'],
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

/** Detect decorative header / divider lines commonly found in card-key exports (e.g. `=== 卡密内容 ===`). */
export function isDecorativeHeaderLine(line: string): boolean {
  const s = line.trim();
  if (!s) return true;
  if (/^[=\-*#~_─━═·•\s]{3,}$/.test(s)) return true;
  if (/^([=\-*#~─━═])\1+\s*.+?\s*\1{2,}$/.test(s)) return true;
  if (
    /^(?:[【\[]\s*)?(?:卡密内容|卡密信息|卡密列表|账号列表|账号信息|提取结果|发货内容|商品卡密)(?:\s*[】\]])?\s*[:：]?$/.test(
      s
    )
  ) {
    return true;
  }
  return false;
}

/** Auto-detect common multi-character or structural delimiters from pasted lines. */
export function detectTextDelimiter(text: string): Exclude<DelimiterPresetKey, 'custom'> | null {
  const lines = text
    .replace(/^\uFEFF/, '')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => Boolean(l) && !isDecorativeHeaderLine(l))
    .slice(0, 20);

  if (lines.length === 0) return null;

  // Check longer / structural delimiters first (e.g. "----" before "---")
  const candidates: Exclude<DelimiterPresetKey, 'custom'>[] = ['----', '---', '\t', '|', ','];
  for (const sep of candidates) {
    const matched = lines.filter((line) => line.includes(sep)).length;
    if (matched >= Math.ceil(lines.length * 0.6)) {
      return sep;
    }
  }
  const colonMatched = lines.filter(
    (line) => !line.includes('://') && line.split(':').length >= 3
  ).length;
  if (colonMatched >= Math.ceil(lines.length * 0.6)) {
    return ':';
  }
  return null;
}

function splitDelimitedLinesInternal(
  text: string,
  delimiter: string,
  skipFirstLine = false
): { items: { lineNo: number; cells: string[] }[]; skippedDecorativeCount: number } {
  const rawLines = text.replace(/^\uFEFF/, '').split(/\r?\n/);
  const items: { lineNo: number; cells: string[] }[] = [];
  let skippedHeader = false;
  let skippedDecorativeCount = 0;

  for (let i = 0; i < rawLines.length; i++) {
    const line = rawLines[i].trim();
    if (!line) continue;
    if (isDecorativeHeaderLine(line)) {
      skippedDecorativeCount++;
      continue;
    }
    if (skipFirstLine && !skippedHeader) {
      skippedHeader = true;
      continue;
    }
    const cells = delimiter
      ? line.split(delimiter).map((c) => c.trim())
      : [line];
    items.push({ lineNo: i + 1, cells });
  }
  return { items, skippedDecorativeCount };
}

/** Split raw text into trimmed cell arrays (non-empty, non-decorative lines only). */
export function splitDelimitedLines(
  text: string,
  delimiter: string,
  skipFirstLine = false
): { lineNo: number; cells: string[] }[] {
  return splitDelimitedLinesInternal(text, delimiter, skipFirstLine).items;
}

function isEmailCell(val: string): boolean {
  return /^[^\s@:]+@[^\s@]+\.[a-zA-Z]{2,}$/.test(val.trim());
}

function isCookieJsonCell(val: string): boolean {
  const s = val.trim();
  return (
    (s.startsWith('[') && s.endsWith(']') && s.includes('"name"')) ||
    (s.startsWith('{') && s.endsWith('}') && s.includes('"cookies"'))
  );
}

function isProxyCell(val: string): boolean {
  const s = val.trim();
  if (!s || isEmailCell(s)) return false;
  const px = parseProxyQuickString(s);
  return Boolean(px && px.host && px.port && px.port > 0);
}

function isUrlCell(val: string): boolean {
  const s = val.trim();
  return /^https?:\/\/[^\s]+$/i.test(s) && !isProxyCell(s);
}

function isTotpSecretCell(val: string): boolean {
  const s = val.trim();
  if (!s) return false;
  if (/^otpauth:\/\/totp\//i.test(s)) return true;
  const hasSpaces = /\s/.test(s);
  if (hasSpaces && !/^[A-Za-z2-7]{4}(?:[\s-]+[A-Za-z2-7]{4}){3,15}=*$/.test(s)) {
    return false;
  }
  const compact = s.replace(/[\s-]+/g, '').replace(/=+$/, '');
  if (compact.length < 16 || compact.length > 64) return false;
  const isAllUpper = /^[A-Z2-7]+$/.test(compact);
  const isAllLower = /^[a-z2-7]+$/.test(compact);
  if (!isAllUpper && !isAllLower) return false;
  if (!/[A-Za-z]/.test(compact)) return false;
  if (isAllLower && !/[2-7]/.test(compact)) return false;
  return true;
}

/** Infer column fields from pasted/imported lines (supports card-key formats with 2FA, recovery email, proxy, cookie, etc.). */
export function detectColumnMapping(
  text: string,
  delimiter: string,
  skipFirstLine = false
): ImportColumnField[] | null {
  const sampleItems = splitDelimitedLines(text, delimiter, skipFirstLine).slice(0, 20);
  if (sampleItems.length === 0) return null;

  let maxCols = 0;
  for (const item of sampleItems) {
    if (item.cells.length > maxCols) maxCols = item.cells.length;
  }
  if (maxCols === 0) return null;

  const colCount = Math.min(10, maxCols);
  const colMatches = (colIdx: number, pred: (val: string) => boolean): boolean => {
    const vals = sampleItems
      .map((item) => item.cells[colIdx]?.trim() || '')
      .filter(Boolean);
    if (vals.length === 0) return false;
    const matched = vals.filter(pred).length;
    return matched >= Math.ceil(vals.length * 0.6);
  };

  if (colCount === 1) {
    return [colMatches(0, isEmailCell) ? 'username' : 'name'];
  }

  const mapping: ImportColumnField[] = new Array(colCount).fill('remark');
  const assigned = new Set<number>();

  // 1. Identify unambiguous structured fields (cookie, proxy, url)
  for (let c = 0; c < colCount; c++) {
    if (colMatches(c, isCookieJsonCell)) {
      mapping[c] = 'cookie';
      assigned.add(c);
    } else if (colMatches(c, isProxyCell)) {
      mapping[c] = 'proxy';
      assigned.add(c);
    } else if (colMatches(c, isUrlCell)) {
      mapping[c] = 'url';
      assigned.add(c);
    }
  }

  // 2. Identify username / password / optional leading window name
  const col0Email = !assigned.has(0) && colMatches(0, isEmailCell);
  const col1Email = !assigned.has(1) && colMatches(1, isEmailCell);

  if (col0Email) {
    mapping[0] = 'username';
    assigned.add(0);
    if (colCount > 1 && !assigned.has(1)) {
      mapping[1] = 'password';
      assigned.add(1);
    }
  } else if (col1Email && !assigned.has(0)) {
    mapping[0] = 'name';
    assigned.add(0);
    mapping[1] = 'username';
    assigned.add(1);
    if (colCount > 2 && !assigned.has(2)) {
      mapping[2] = 'password';
      assigned.add(2);
    }
  } else {
    if (!assigned.has(0)) {
      mapping[0] = 'username';
      assigned.add(0);
    }
    if (colCount > 1 && !assigned.has(1)) {
      mapping[1] = 'password';
      assigned.add(1);
    }
  }

  // 3. Identify 2FA secret key column (Base32 / otpauth)
  for (let c = 2; c < colCount; c++) {
    if (!assigned.has(c) && colMatches(c, isTotpSecretCell)) {
      mapping[c] = 'faSecretKey';
      assigned.add(c);
      break;
    }
  }

  return mapping;
}

const KNOWN_BROWSER_CSV_HEADERS = new Set([
  'id',
  'seq',
  'name',
  'groupid',
  'groupname',
  'platform',
  'url',
  'username',
  'password',
  'fasecretkey',
  'tags',
  'remark',
  'proxymethod',
  'proxyid',
  'proxytype',
  'host',
  'port',
  'proxyusername',
  'proxypassword',
  'enablesocks5udp',
  'cookie',
  'osname',
]);

/** Check whether a text file starts with a standard BrowserProfile CSV/TSV header row. */
export function isStandardBrowserCsv(text: string): boolean {
  const firstLine = text
    .replace(/^\uFEFF/, '')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .find(Boolean);
  if (!firstLine || isDecorativeHeaderLine(firstLine)) return false;
  const sep = firstLine.includes(',') ? ',' : firstLine.includes('\t') ? '\t' : '';
  if (!sep) return false;
  const cols = firstLine
    .split(sep)
    .map((c) => c.trim().replace(/^"|"$/g, '').toLowerCase())
    .filter(Boolean);
  if (cols.length < 2) return false;
  const matched = cols.filter((c) => KNOWN_BROWSER_CSV_HEADERS.has(c)).length;
  return matched >= 2;
}

const EMPTY_IMPORT_DEFAULTS: ImportDefaults = {
  platform: '',
  url: '',
  groupId: '',
  osName: 'Windows',
  namePrefix: '',
  tags: '',
  remark: '',
  defaultProxyProtocol: 'socks5',
};

/** One-shot auto-parse for delimited account / card-key text files. */
export function parseAutoDelimitedText(
  text: string,
  defaults: Partial<ImportDefaults> = {}
): {
  rows: ParsedImportRow[];
  delimiter: string;
  columnMapping: ImportColumnField[];
  skippedDecorativeCount: number;
} {
  const delimiter = detectTextDelimiter(text) ?? '';
  const columnMapping = detectColumnMapping(text, delimiter) ?? ['username', 'password', 'remark'];
  const mergedDefaults: ImportDefaults = { ...EMPTY_IMPORT_DEFAULTS, ...defaults };
  const parsed = parseDelimitedText(text, delimiter, columnMapping, mergedDefaults, false);
  return {
    rows: parsed.rows,
    delimiter,
    columnMapping,
    skippedDecorativeCount: parsed.skippedDecorativeCount,
  };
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
): {
  rows: ParsedImportRow[];
  maxCols: number;
  sampleCells: string[];
  skippedDecorativeCount: number;
} {
  const { items: split, skippedDecorativeCount } = splitDelimitedLinesInternal(
    text,
    delimiter,
    skipFirstLine
  );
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

  return { rows, maxCols, sampleCells, skippedDecorativeCount };
}
