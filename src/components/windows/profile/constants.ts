import type { BrowserFingerPrint } from '../../../types';

export const DEFAULT_FP: BrowserFingerPrint = {
  coreProduct: 'chrome',
  coreVersion: '148',
  ostype: 'PC',
  os: 'Win32',
  osName: 'Windows',
  osVersion: '11',
  platformVersion: '15.0.0',
  brand: 'Chrome',
  brandVersion: '148.0.7778.215',
  architecture: 'x86',
  bitness: 64,
  userAgent:
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
  seed: Math.floor(100_000_000 + Math.random() * 899_999_999),
  isIpCreateTimeZone: true,
  timeZone: '',
  webRTC: '3',
  ignoreHttpsErrors: false,
  position: '1',
  isIpCreatePosition: true,
  lat: '',
  lng: '',
  precisionData: '100',
  isIpCreateLanguage: true,
  languages: 'en-US,en',
  isIpCreateDisplayLanguage: false,
  displayLanguages: 'zh-CN',
  openWidth: 1920,
  openHeight: 1080,
  resolutionType: '0',
  resolution: '1920x1080',
  devicePixelRatio: 1.0,
  fontType: '0',
  canvas: '0',
  webGl: '0',
  audioContext: '0',
  clientRectNoiseEnabled: true,
  hardwareConcurrency: '8',
  deviceMemory: '8',
  doNotTrack: '0',
  colorDepth: '24',
  disableGpu: false,
  muteAudio: false,
  disableNotifications: false,
  launchArgs: '',
};

export const ORDINARY_WINDOW_FP: BrowserFingerPrint = {
  ...DEFAULT_FP,
  canvas: '1',
  webGl: '1',
  audioContext: '1',
  fontType: '1',
  mediaDevice: '1',
  speechVoices: '1',
  clientRectNoiseEnabled: false,
  randomFingerprintOnLaunch: false,
};

export type PlatformCategory =
  | '全部'
  | '跨境电商'
  | '社交媒体'
  | '邮箱服务'
  | '支付金融'
  | '国内平台'
  | '广告投放'
  | 'AI 与开发'
  | '问卷网赚';

export interface PlatformPreset {
  label: string;
  value: string;
  url: string;
  category: Exclude<PlatformCategory, '全部'>;
  keywords: string;
  color: string;
}

export const PLATFORM_CATEGORIES: PlatformCategory[] = [
  '全部',
  '跨境电商',
  '社交媒体',
  '邮箱服务',
  '支付金融',
  '国内平台',
  '广告投放',
  'AI 与开发',
  '问卷网赚',
];

export const PLATFORM_PRESETS: PlatformPreset[] = [
  // ---- 邮箱服务 ----
  { label: 'Gmail邮箱', value: 'Gmail邮箱', url: 'https://accounts.google.com/', category: '邮箱服务', keywords: 'gmail google mail guge youxiang 谷歌邮箱 accounts.google.com', color: '#EA4335' },
  { label: 'Outlook / Hotmail', value: 'Outlook邮箱', url: 'https://login.live.com/login.srf', category: '邮箱服务', keywords: 'outlook hotmail live microsoft 微软邮箱 msn', color: '#0078D4' },
  { label: 'Yahoo 邮箱', value: 'Yahoo邮箱', url: 'https://login.yahoo.com/', category: '邮箱服务', keywords: 'yahoo mail 雅虎邮箱', color: '#6001D2' },
  { label: 'Proton Mail', value: 'Proton Mail', url: 'https://account.proton.me/login', category: '邮箱服务', keywords: 'proton protonmail 质子邮箱', color: '#6D4AFF' },
  { label: 'iCloud 邮箱', value: 'iCloud', url: 'https://www.icloud.com/', category: '邮箱服务', keywords: 'icloud apple 苹果邮箱', color: '#007AFF' },
  { label: 'Zoho 邮箱', value: 'Zoho邮箱', url: 'https://accounts.zoho.com/signin', category: '邮箱服务', keywords: 'zoho mail 邮箱', color: '#C8202F' },
  { label: '网易邮箱 (163/126)', value: '网易邮箱', url: 'https://mail.163.com/', category: '邮箱服务', keywords: '163 126 wangyi netease 网易邮箱', color: '#D43C33' },
  { label: 'QQ 邮箱', value: 'QQ邮箱', url: 'https://mail.qq.com/', category: '邮箱服务', keywords: 'qq mail tencent 腾讯邮箱', color: '#12B7F5' },
  { label: '新浪邮箱', value: '新浪邮箱', url: 'https://mail.sina.com.cn/', category: '邮箱服务', keywords: 'sina xinlang 新浪邮箱', color: '#E6162D' },
  { label: '139 邮箱', value: '139邮箱', url: 'https://mail.10086.cn/', category: '邮箱服务', keywords: '139 10086 移动邮箱', color: '#0085D0' },
  { label: '189 邮箱', value: '189邮箱', url: 'https://mail.189.cn/', category: '邮箱服务', keywords: '189 电信邮箱', color: '#1A73E8' },

  // ---- 跨境电商 ----
  { label: 'Amazon 买家端', value: 'Amazon', url: 'https://www.amazon.com/', category: '跨境电商', keywords: 'amazon amz 亚马逊 买家', color: '#FF9900' },
  { label: 'Amazon 卖家中心 (北美)', value: 'Amazon北美卖家', url: 'https://sellercentral.amazon.com/', category: '跨境电商', keywords: 'amazon sellercentral 亚马逊北美 卖家后台 us ca mx', color: '#FF9900' },
  { label: 'Amazon 卖家中心 (欧洲)', value: 'Amazon欧洲卖家', url: 'https://sellercentral-europe.amazon.com/', category: '跨境电商', keywords: 'amazon sellercentral europe 亚马逊欧洲 uk de fr it es', color: '#FF9900' },
  { label: 'Amazon 卖家中心 (日本)', value: 'Amazon日本卖家', url: 'https://sellercentral.amazon.co.jp/', category: '跨境电商', keywords: 'amazon sellercentral jp 亚马逊日本', color: '#FF9900' },
  { label: 'TikTok Shop (美国)', value: 'TikTok Shop美国', url: 'https://seller-us.tiktok.com/account/login', category: '跨境电商', keywords: 'tiktok shop tk us 美区小店 抖店海外', color: '#111827' },
  { label: 'TikTok Shop (跨境全球)', value: 'TikTok Shop跨境', url: 'https://seller.tiktokshopglobalselling.com/account/login', category: '跨境电商', keywords: 'tiktok shop global 跨境小店', color: '#111827' },
  { label: 'TikTok Shop (东南亚)', value: 'TikTok Shop东南亚', url: 'https://seller-my.tiktok.com/account/login', category: '跨境电商', keywords: 'tiktok shop sea my th sg vn ph id 东南亚小店', color: '#111827' },
  { label: 'Shopee 虾皮', value: 'Shopee', url: 'https://seller.shopee.cn/', category: '跨境电商', keywords: 'shopee xiapi 虾皮 东南亚', color: '#EE4D2D' },
  { label: 'Lazada', value: 'Lazada', url: 'https://sellercenter.lazada.com.my/', category: '跨境电商', keywords: 'lazada 来赞达 东南亚', color: '#0F146D' },
  { label: 'Temu 卖家中心', value: 'Temu', url: 'https://seller.kuajingmaihuo.com/', category: '跨境电商', keywords: 'temu kuajingmaihuo 拼多多跨境', color: '#FB7701' },
  { label: 'SHEIN 商家后台', value: 'SHEIN', url: 'https://sellerhub.shein.com/', category: '跨境电商', keywords: 'shein 希音', color: '#18181B' },
  { label: 'eBay', value: 'eBay', url: 'https://www.ebay.com/', category: '跨境电商', keywords: 'ebay 易贝', color: '#E53238' },
  { label: 'Etsy', value: 'Etsy', url: 'https://www.etsy.com/signin', category: '跨境电商', keywords: 'etsy 手工 跨境', color: '#F1641E' },
  { label: 'Walmart 沃尔玛', value: 'Walmart', url: 'https://seller.walmart.com/', category: '跨境电商', keywords: 'walmart 沃尔玛', color: '#0071DC' },
  { label: 'Shopify 独立站', value: 'Shopify', url: 'https://admin.shopify.com/', category: '跨境电商', keywords: 'shopify 独立站', color: '#95BF47' },
  { label: 'AliExpress 速卖通', value: 'AliExpress', url: 'https://login.aliexpress.com/', category: '跨境电商', keywords: 'aliexpress sumaitong 速卖通', color: '#E62E04' },
  { label: 'Ozon 俄罗斯', value: 'Ozon', url: 'https://seller.ozon.ru/', category: '跨境电商', keywords: 'ozon 俄罗斯 俄区', color: '#005BFF' },
  { label: 'Wildberries 野莓', value: 'Wildberries', url: 'https://seller-auth.wildberries.ru/', category: '跨境电商', keywords: 'wildberries wb 野莓 俄罗斯', color: '#CB11AB' },
  { label: 'MercadoLibre 美客多', value: 'MercadoLibre', url: 'https://www.mercadolibre.com/', category: '跨境电商', keywords: 'mercadolibre meikeduo 美客多 拉美', color: '#FFE600' },
  { label: 'Wayfair', value: 'Wayfair', url: 'https://partners.wayfair.com/', category: '跨境电商', keywords: 'wayfair 家居', color: '#7F187F' },
  { label: 'Coupang 酷澎', value: 'Coupang', url: 'https://wing.coupang.com/', category: '跨境电商', keywords: 'coupang 韩国 酷澎', color: '#E60023' },
  { label: 'Rakuten 乐天', value: 'Rakuten', url: 'https://www.rakuten.co.jp/', category: '跨境电商', keywords: 'rakuten 乐天 日本', color: '#BF0000' },
  { label: 'Mercari 煤炉', value: 'Mercari', url: 'https://jp.mercari.com/', category: '跨境电商', keywords: 'mercari 煤炉 日本', color: '#FF0211' },
  { label: 'Qoo10 趣天', value: 'Qoo10', url: 'https://qsm.qoo10.jp/', category: '跨境电商', keywords: 'qoo10 趣天 日本', color: '#E5004F' },
  { label: 'Wish', value: 'Wish', url: 'https://merchant.wish.com/', category: '跨境电商', keywords: 'wish', color: '#2FB7EC' },
  { label: 'OnBuy', value: 'OnBuy', url: 'https://www.onbuy.com/', category: '跨境电商', keywords: 'onbuy 英国', color: '#0066CC' },
  { label: 'DHgate 敦煌网', value: 'DHgate', url: 'https://seller.dhgate.com/', category: '跨境电商', keywords: 'dhgate dunhuang 敦煌网', color: '#FF6A00' },
  { label: 'Hepsiburada', value: 'Hepsiburada', url: 'https://merchant.hepsiburada.com/', category: '跨境电商', keywords: 'hepsiburada 土耳其', color: '#FF6000' },
  { label: 'Allegro', value: 'Allegro', url: 'https://allegro.pl/', category: '跨境电商', keywords: 'allegro 波兰', color: '#FF5A00' },
  { label: 'Zalando', value: 'Zalando', url: 'https://www.zalando.de/', category: '跨境电商', keywords: 'zalando 德国 欧洲', color: '#FF6900' },
  { label: 'Tokopedia', value: 'Tokopedia', url: 'https://seller-id.tokopedia.com/account/login', category: '跨境电商', keywords: 'tokopedia 印尼', color: '#42B549' },

  // ---- 社交媒体 ----
  { label: 'Google', value: 'Google', url: 'https://www.google.com/', category: '社交媒体', keywords: 'google guge 谷歌', color: '#4285F4' },
  { label: 'Facebook', value: 'Facebook', url: 'https://www.facebook.com/', category: '社交媒体', keywords: 'facebook fb meta 脸书', color: '#1877F2' },
  { label: 'Instagram', value: 'Instagram', url: 'https://www.instagram.com/', category: '社交媒体', keywords: 'instagram ins ig', color: '#E4405F' },
  { label: 'TikTok', value: 'TikTok', url: 'https://www.tiktok.com/', category: '社交媒体', keywords: 'tiktok tk 国际抖音', color: '#111827' },
  { label: 'X / Twitter', value: 'X / Twitter', url: 'https://x.com/i/flow/login', category: '社交媒体', keywords: 'x twitter tuite 推特', color: '#0F1419' },
  { label: 'YouTube', value: 'YouTube', url: 'https://www.youtube.com/', category: '社交媒体', keywords: 'youtube ytb 油管', color: '#FF0000' },
  { label: 'LinkedIn 领英', value: 'LinkedIn', url: 'https://www.linkedin.com/login', category: '社交媒体', keywords: 'linkedin lingying 领英', color: '#0A66C2' },
  { label: 'Reddit', value: 'Reddit', url: 'https://www.reddit.com/login', category: '社交媒体', keywords: 'reddit 红迪', color: '#FF4500' },
  { label: 'Discord', value: 'Discord', url: 'https://discord.com/login', category: '社交媒体', keywords: 'discord dc', color: '#5865F2' },
  { label: 'Telegram', value: 'Telegram', url: 'https://web.telegram.org/', category: '社交媒体', keywords: 'telegram tg 电报 纸飞机', color: '#26A5E4' },
  { label: 'WhatsApp', value: 'WhatsApp', url: 'https://web.whatsapp.com/', category: '社交媒体', keywords: 'whatsapp ws wa', color: '#25D366' },
  { label: 'Pinterest', value: 'Pinterest', url: 'https://www.pinterest.com/', category: '社交媒体', keywords: 'pinterest pin', color: '#E60023' },
  { label: 'Snapchat', value: 'Snapchat', url: 'https://accounts.snapchat.com/', category: '社交媒体', keywords: 'snapchat snap', color: '#D9A700' },

  // ---- 国内平台 ----
  { label: '抖音 (douyin.com)', value: 'https://www.douyin.com', url: 'https://www.douyin.com/', category: '国内平台', keywords: 'douyin dy 抖音', color: '#111827' },
  { label: '抖店商家后台', value: '抖店', url: 'https://fxg.jinritemai.com/', category: '国内平台', keywords: 'doudian fxg jinritemai 抖店 飞鸽', color: '#FE2C55' },
  { label: '小红书', value: '小红书', url: 'https://www.xiaohongshu.com/', category: '国内平台', keywords: 'xiaohongshu xhs rednote 小红书', color: '#FF2442' },
  { label: '快手', value: '快手', url: 'https://www.kuaishou.com/', category: '国内平台', keywords: 'kuaishou ks 快手', color: '#FF4906' },
  { label: '淘宝 / 天猫', value: '淘宝/天猫', url: 'https://login.taobao.com/', category: '国内平台', keywords: 'taobao tmall tb 淘宝 天猫 千牛', color: '#FF5000' },
  { label: '拼多多商家后台', value: '拼多多', url: 'https://mms.pinduoduo.com/', category: '国内平台', keywords: 'pinduoduo pdd mms 拼多多', color: '#E02E24' },
  { label: '微博', value: '微博', url: 'https://passport.weibo.com/', category: '国内平台', keywords: 'weibo wb 微博', color: '#E6162D' },
  { label: '知乎', value: '知乎', url: 'https://www.zhihu.com/', category: '国内平台', keywords: 'zhihu zh 知乎', color: '#0066FF' },
  { label: '哔哩哔哩 B站', value: '哔哩哔哩', url: 'https://www.bilibili.com/', category: '国内平台', keywords: 'bilibili b站 哔哩哔哩', color: '#FB7299' },

  // ---- 支付金融 ----
  { label: 'PayPal', value: 'PayPal', url: 'https://www.paypal.com/signin', category: '支付金融', keywords: 'paypal pp 贝宝 支付', color: '#003087' },
  { label: 'Stripe', value: 'Stripe', url: 'https://dashboard.stripe.com/login', category: '支付金融', keywords: 'stripe 收款 支付', color: '#635BFF' },
  { label: 'Payoneer 派安盈', value: 'Payoneer', url: 'https://myaccount.payoneer.com/', category: '支付金融', keywords: 'payoneer p卡 派安盈', color: '#FF4800' },
  { label: 'PingPong', value: 'PingPong', url: 'https://us.pingpongx.com/entrance/signin', category: '支付金融', keywords: 'pingpong 跨境收款', color: '#2563EB' },
  { label: 'Airwallex 空中云汇', value: 'Airwallex', url: 'https://www.airwallex.com/login', category: '支付金融', keywords: 'airwallex 空中云汇', color: '#612FFF' },
  { label: 'Wise', value: 'Wise', url: 'https://wise.com/login', category: '支付金融', keywords: 'wise transferwise 跨境汇款', color: '#00B9FF' },
  { label: 'Coinbase', value: 'Coinbase', url: 'https://login.coinbase.com/', category: '支付金融', keywords: 'coinbase crypto 加密货币', color: '#0052FF' },
  { label: 'Binance 币安', value: 'Binance', url: 'https://accounts.binance.com/', category: '支付金融', keywords: 'binance bnb 币安', color: '#F0B90B' },
  { label: 'OKX 欧易', value: 'OKX', url: 'https://www.okx.com/account/login', category: '支付金融', keywords: 'okx ouyi 欧易', color: '#111827' },
  { label: '支付宝', value: '支付宝', url: 'https://auth.alipay.com/login', category: '支付金融', keywords: 'alipay zhifubao 支付宝', color: '#1677FF' },

  // ---- 广告投放 ----
  { label: 'Google Ads', value: 'Google Ads', url: 'https://ads.google.com/', category: '广告投放', keywords: 'google ads gg 谷歌广告', color: '#4285F4' },
  { label: 'Meta / Facebook Ads', value: 'Meta Ads', url: 'https://business.facebook.com/', category: '广告投放', keywords: 'meta facebook bm ads 广告', color: '#1877F2' },
  { label: 'TikTok Ads', value: 'TikTok Ads', url: 'https://ads.tiktok.com/i18n/login', category: '广告投放', keywords: 'tiktok ads tk 广告投放', color: '#111827' },

  // ---- AI 与开发 ----
  { label: 'ChatGPT / OpenAI', value: 'OpenAI', url: 'https://chatgpt.com/', category: 'AI 与开发', keywords: 'chatgpt openai gpt ai', color: '#10A37F' },
  { label: 'Claude', value: 'Claude', url: 'https://claude.ai/', category: 'AI 与开发', keywords: 'claude anthropic ai', color: '#D97757' },
  { label: 'Google Gemini', value: 'Gemini', url: 'https://gemini.google.com/', category: 'AI 与开发', keywords: 'gemini google ai', color: '#4285F4' },
  { label: 'Google Cloud Console', value: 'Google Cloud', url: 'https://console.cloud.google.com/', category: 'AI 与开发', keywords: 'gcp google cloud console 谷歌云', color: '#4285F4' },
  { label: 'GitHub', value: 'GitHub', url: 'https://github.com/login', category: 'AI 与开发', keywords: 'github git 代码', color: '#24292F' },
  { label: 'AWS 亚马逊云', value: 'AWS', url: 'https://console.aws.amazon.com/', category: 'AI 与开发', keywords: 'aws amazon cloud 亚马逊云', color: '#FF9900' },
  { label: 'Cloudflare', value: 'Cloudflare', url: 'https://dash.cloudflare.com/login', category: 'AI 与开发', keywords: 'cloudflare cf', color: '#F38020' },
  { label: '阿里云', value: '阿里云', url: 'https://signin.aliyun.com/login.htm', category: 'AI 与开发', keywords: 'aliyun alibaba 阿里云', color: '#FF6A00' },

  // ---- 问卷网赚 ----
  { label: 'YouGov', value: 'YouGov', url: 'https://account.yougov.com/', category: '问卷网赚', keywords: 'yougov 问卷', color: '#5D2D91' },
  { label: 'Freecash', value: 'Freecash', url: 'https://freecash.com/', category: '问卷网赚', keywords: 'freecash 网赚 问卷', color: '#00D67D' },
  { label: 'PrimeOpinion', value: 'PrimeOpinion', url: 'https://www.primeopinion.com/', category: '问卷网赚', keywords: 'primeopinion 问卷', color: '#2563EB' },
  { label: 'Surveyon', value: 'Surveyon', url: 'https://www.surveyon.com/', category: '问卷网赚', keywords: 'surveyon 问卷', color: '#0EA5E9' },
  { label: 'TimeBucks', value: 'TimeBucks', url: 'https://timebucks.com/', category: '问卷网赚', keywords: 'timebucks 网赚', color: '#10B981' },
];

export function matchPlatformPreset(raw?: string): PlatformPreset | undefined {
  const s = String(raw || '').trim();
  if (!s) return undefined;
  const lower = s.toLowerCase();
  const cleanUrl = lower.replace(/^https?:\/\//, '').replace(/^www\./, '').replace(/\/+$/, '');
  return PLATFORM_PRESETS.find((p) => {
    if (p.value.toLowerCase() === lower || p.label.toLowerCase() === lower) return true;
    const pClean = p.url.toLowerCase().replace(/^https?:\/\//, '').replace(/^www\./, '').replace(/\/+$/, '');
    return Boolean(cleanUrl && pClean && (cleanUrl === pClean || cleanUrl === pClean.split('/')[0]));
  });
}

export const TIMEZONE_OPTIONS = [
  'Asia/Shanghai',
  'Asia/Hong_Kong',
  'Asia/Tokyo',
  'Asia/Singapore',
  'Asia/Seoul',
  'America/New_York',
  'America/Los_Angeles',
  'America/Chicago',
  'Europe/London',
  'Europe/Berlin',
  'Europe/Paris',
  'Australia/Sydney',
];

export const LANGUAGE_OPTIONS = [
  { label: '英语 (美国) en-US', value: 'en-US,en' },
  { label: '中文 (简体) zh-CN', value: 'zh-CN,zh' },
  { label: '中文 (繁体) zh-TW', value: 'zh-TW,zh' },
  { label: '日语 ja-JP', value: 'ja-JP,ja' },
  { label: '韩语 ko-KR', value: 'ko-KR,ko' },
  { label: '英语 (英国) en-GB', value: 'en-GB,en' },
  { label: '德语 de-DE', value: 'de-DE,de' },
  { label: '法语 fr-FR', value: 'fr-FR,fr' },
  { label: '西班牙语 es-ES', value: 'es-ES,es' },
];

export const RESOLUTION_OPTIONS = ['1920x1080', '2560x1440', '1600x900', '1536x864', '1440x900', '1366x768'];
