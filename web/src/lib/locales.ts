// Languages of the portal, as on the website. `@kmerhosting/i18n` (v0.4.0, repository archived) does
// not know Traditional Chinese, so this module adds `zh-Hant` for Taiwan, Hong Kong and Macau.
// Import from here, not from the package.
import * as base from '@kmerhosting/i18n'
import type { CommonMessages } from '@kmerhosting/i18n'

export type { CommonMessages }
export type KmerLocale = base.KmerLocale | 'zh-Hant'

export const SUPPORTED_LOCALES: readonly KmerLocale[] = base.SUPPORTED_LOCALES.flatMap((code) =>
  code === 'zh-Hans' ? ([code, 'zh-Hant'] as const) : ([code] as const),
)

export const DEFAULT_LOCALE: KmerLocale = base.DEFAULT_LOCALE
export const LOCALE_COOKIE = base.LOCALE_COOKIE
export const RTL_LOCALES: ReadonlySet<KmerLocale> = base.RTL_LOCALES

export const LOCALES: ReadonlyArray<{ code: KmerLocale; flag: string; label: string; nativeLabel: string }> = base.LOCALES.flatMap((entry) =>
  entry.code === 'zh-Hans'
    ? [entry, { code: 'zh-Hant' as const, flag: '🇹🇼', label: 'Chinese Traditional', nativeLabel: '繁體中文' }]
    : [entry],
)

export const COMMON_MESSAGES: Record<KmerLocale, CommonMessages> = {
  ...base.COMMON_MESSAGES,
  'zh-Hant': { language: '語言', open: '開啟', close: '關閉', save: '儲存', cancel: '取消', loading: '載入中', signIn: '登入', createAccount: '建立帳戶', support: '支援', help: '說明', liveChat: '線上聊天', home: '首頁', services: '服務', products: '產品', contact: '聯絡我們' },
}

const supported = new Set<string>(SUPPORTED_LOCALES)

/** Exact code, Chinese aliases, then the language part. */
export function normalizeLocale(value: unknown): KmerLocale | null {
  const raw = String(value || '').trim()
  if (supported.has(raw)) return raw as KmerLocale
  const lower = raw.toLowerCase()
  if (lower === 'zh-tw' || lower === 'zh-hk' || lower === 'zh-mo' || lower === 'zh-hant' || lower.startsWith('zh-hant-') || lower.startsWith('zh_hant')) return 'zh-Hant'
  if (lower === 'zh' || lower === 'zh-cn' || lower === 'zh-sg' || lower === 'zh-hans' || lower.startsWith('zh-hans-') || lower.startsWith('zh_hans')) return 'zh-Hans'
  const language = lower.split(/[-_]/)[0]
  return supported.has(language) ? (language as KmerLocale) : null
}

export function isRtl(locale: unknown) {
  const normalized = normalizeLocale(locale)
  return normalized ? RTL_LOCALES.has(normalized) : false
}

export function localeCookie(locale: KmerLocale, domain?: string) {
  const scope = domain ? `; Domain=${domain}` : ''
  return `${LOCALE_COOKIE}=${encodeURIComponent(locale)}; Path=/; Max-Age=31536000; SameSite=Lax; Secure${scope}`
}
