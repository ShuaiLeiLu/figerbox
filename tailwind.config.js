// 设计变量的唯一来源：docs/design/apple/DESIGN.md，取舍说明见 docs/design/README.md。
// 这里是“替换”而不是“扩展”默认主题：没列出的颜色、字号、圆角、阴影都不会生成。
const fontSans = [
  'SF Pro Text',
  'SF Pro Display',
  '-apple-system',
  'BlinkMacSystemFont',
  'Inter',
  'Segoe UI',
  'PingFang SC',
  'Microsoft YaHei UI',
  'Microsoft YaHei',
  'Source Han Sans CN',
  'Noto Sans CJK SC',
  'system-ui',
  'sans-serif',
];

export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    colors: {
      transparent: 'transparent',
      current: 'currentColor',
      white: '#ffffff',
      black: '#000000',
      primary: { DEFAULT: '#0066cc', focus: '#0071e3', dark: '#2997ff' },
      ink: { DEFAULT: '#1d1d1f', 80: '#333333', 60: '#6e6e73', 48: '#7a7a7a' },
      canvas: '#ffffff',
      parchment: '#f5f5f7',
      pearl: '#fafafc',
      chip: '#d2d2d7',
      hairline: '#e0e0e0',
      divider: '#f0f0f0',
      tile: { 1: '#272729', 2: '#2a2a2c', 3: '#252527' },
      'on-dark-muted': '#cccccc',
      // 原准则没有状态色，以下三组只用来表示状态和危险操作
      success: { DEFAULT: '#008009', soft: '#f0f7f0', dark: '#30d158' },
      warning: { DEFAULT: '#b64400', soft: '#fdf4ec', dark: '#ff9f0a' },
      danger: { DEFAULT: '#d70015', soft: '#fdf1f2' },
    },
    fontFamily: {
      sans: fontSans,
      mono: ['SF Mono', 'Cascadia Mono', 'Consolas', 'ui-monospace', 'monospace'],
    },
    fontSize: {
      micro: ['10px', { lineHeight: '1.3' }],
      fine: ['12px', { lineHeight: '1.43' }],
      caption: ['14px', { lineHeight: '1.43' }],
      body: ['17px', { lineHeight: '1.47' }],
      tagline: ['21px', { lineHeight: '1.19' }],
      lead: ['28px', { lineHeight: '1.14' }],
      'display-md': ['34px', { lineHeight: '1.24' }],
      'display-lg': ['40px', { lineHeight: '1.1' }],
      hero: ['56px', { lineHeight: '1.07', letterSpacing: '-0.28px' }],
    },
    fontWeight: { light: '300', normal: '400', semibold: '600', bold: '700' },
    borderRadius: { none: '0', xs: '5px', sm: '8px', md: '11px', lg: '18px', full: '9999px' },
    boxShadow: { none: 'none' },
    dropShadow: { product: '3px 5px 15px rgba(0, 0, 0, 0.22)' },
  },
  plugins: [],
};
