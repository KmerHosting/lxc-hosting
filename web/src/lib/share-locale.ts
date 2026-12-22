// Free VPS share link: the text and the website page in the sharer's language.
// Country order: what the server knows (billing profile, account, earlier requests, request IP), the form's country,
// then the browser languages and time zone; English last.

export const SHARE_SITE = "https://kmerhosting.com";
export const SHARE_PATH = "/services/lxc-vps-hosting";

// Worded as a personal post; the link follows it. "$1" and "KmerHosting" stay unchanged in every language.
export const SHARE_TEXTS: Record<string, string> = {
  en: "Just found KmerHosting, VPS with root access from $1 a month",
  ar: "اكتشفت للتو KmerHosting، خادم VPS بصلاحيات root بدءًا من $1 شهريًا",
  bn: "এইমাত্র KmerHosting খুঁজে পেলাম, মাসে $1 থেকে root অ্যাক্সেসসহ VPS",
  de: "Gerade KmerHosting entdeckt, VPS mit Root-Zugriff ab $1 im Monat",
  es: "Acabo de descubrir KmerHosting, VPS con acceso root desde $1 al mes",
  fa: "تازه KmerHosting را پیدا کردم، VPS با دسترسی root از ماهی $1",
  fr: "Je viens de découvrir KmerHosting, des VPS avec accès root à partir de $1 par mois",
  gu: "હમણાં જ KmerHosting મળ્યું, મહિને $1 થી root એક્સેસ સાથે VPS",
  hi: "अभी-अभी KmerHosting मिला, $1 प्रति माह से root एक्सेस वाला VPS",
  id: "Baru nemu KmerHosting, VPS dengan akses root mulai $1 per bulan",
  it: "Ho appena scoperto KmerHosting, VPS con accesso root da $1 al mese",
  ja: "KmerHosting を見つけました。root アクセス付きの VPS が月額 $1 から",
  ko: "방금 KmerHosting을 발견했어요. root 권한이 있는 VPS가 월 $1부터",
  mr: "आत्ताच KmerHosting सापडले, दरमहा $1 पासून root अ‍ॅक्सेससह VPS",
  nl: "Net KmerHosting ontdekt, VPS met root-toegang vanaf $1 per maand",
  pa: "ਹੁਣੇ KmerHosting ਮਿਲਿਆ, $1 ਪ੍ਰਤੀ ਮਹੀਨਾ ਤੋਂ root ਪਹੁੰਚ ਵਾਲਾ VPS",
  pl: "Nowe odkrycie, KmerHosting, VPS z dostępem root od $1 miesięcznie",
  pt: "Acabei de descobrir a KmerHosting, VPS com acesso root a partir de $1 por mês",
  ru: "Моя находка, KmerHosting, VPS с root-доступом от $1 в месяц",
  ta: "இப்போதுதான் KmerHosting-ஐக் கண்டேன், மாதம் $1 முதல் root அணுகலுடன் VPS",
  te: "ఇప్పుడే KmerHosting కనుగొన్నాను, నెలకు $1 నుండి root యాక్సెస్‌తో VPS",
  tr: "KmerHosting'i yeni keşfettim, ayda $1'dan başlayan root erişimli VPS",
  ur: "ابھی KmerHosting ملا، $1 ماہانہ سے root رسائی کے ساتھ VPS",
  vi: "Mình vừa tìm thấy KmerHosting, VPS có quyền root từ $1 mỗi tháng",
  "zh-Hans": "刚发现 KmerHosting，带 root 权限的 VPS，每月 $1 起",
};

export const SHARE_LOCALES = Object.keys(SHARE_TEXTS);

// Native names for the language selector.
export const SHARE_LOCALE_NAMES: Record<string, string> = {
  en: "English", ar: "العربية", bn: "বাংলা", de: "Deutsch", es: "Español", fa: "فارسی", fr: "Français", gu: "ગુજરાતી", hi: "हिन्दी",
  id: "Bahasa Indonesia", it: "Italiano", ja: "日本語", ko: "한국어", mr: "मराठी", nl: "Nederlands", pa: "ਪੰਜਾਬੀ", pl: "Polski", pt: "Português",
  ru: "Русский", ta: "தமிழ்", te: "తెలుగు", tr: "Türkçe", ur: "اردو", vi: "Tiếng Việt", "zh-Hans": "简体中文",
};

export function shareUrl(locale: string) {
  return locale !== "en" && SHARE_TEXTS[locale] ? `${SHARE_SITE}/${locale}${SHARE_PATH}` : `${SHARE_SITE}${SHARE_PATH}`;
}

export function shareText(locale: string) {
  return SHARE_TEXTS[locale] ?? SHARE_TEXTS.en;
}

// Any localized version of the share link, English included.
export function isShareUrl(url: string) {
  return SHARE_LOCALES.some((l) => shareUrl(l) === url);
}

const GROUPS: Record<string, string> = {
  "zh-Hans": "CN TW HK MO SG",
  pt: "BR PT AO MZ CV GW ST TL",
  fr: "FR CM SN CI BE LU MC BJ BF ML NE TG GA CG CD CF TD GN MG DJ KM HT RE GP MQ GF YT PF NC BI RW SC",
  fa: "IR AF TJ",
  bn: "BD",
  ur: "PK",
  hi: "IN NP",
  id: "ID",
  tr: "TR",
  ru: "RU KZ BY KG UZ",
  de: "DE AT CH LI",
  es: "ES MX AR CO PE VE CL EC GT CU BO DO HN PY SV NI CR PA UY PR GQ",
  it: "IT SM VA",
  nl: "NL SR AW CW SX",
  pl: "PL",
  ja: "JP",
  ko: "KR",
  vi: "VN",
  ar: "SA AE EG DZ MA TN LY IQ SY JO LB PS KW QA BH OM YE SD MR SO",
};
const COUNTRY_LOCALE: Record<string, string> = {};
for (const [l, codes] of Object.entries(GROUPS)) for (const c of codes.split(" ")) COUNTRY_LOCALE[c] = l;

export function localeForCountry(country: string) {
  return COUNTRY_LOCALE[country.toUpperCase()] ?? "en";
}

// Website locale for a browser language tag ("zh-CN" → zh-Hans, "pt-BR" → pt).
export function localeForTag(tag: string): string | null {
  const lang = tag.toLowerCase().split(/[-_]/)[0];
  if (lang === "zh") return "zh-Hans";
  if (lang === "en") return "en";
  return SHARE_TEXTS[lang] ? lang : null;
}

const ZONE_COUNTRY: Record<string, string> = {
  "Africa/Douala": "CM", "Africa/Lagos": "NG", "Asia/Shanghai": "CN", "Asia/Hong_Kong": "HK", "Asia/Taipei": "TW", "Asia/Singapore": "SG",
  "Asia/Dhaka": "BD", "Asia/Karachi": "PK", "Asia/Kolkata": "IN", "Asia/Calcutta": "IN", "Asia/Jakarta": "ID", "Europe/Istanbul": "TR",
  "Asia/Tehran": "IR", "Asia/Kabul": "AF", "Europe/Moscow": "RU", "Asia/Almaty": "KZ", "Europe/Minsk": "BY", "Europe/Paris": "FR",
  "Europe/Berlin": "DE", "Europe/Amsterdam": "NL", "Europe/Madrid": "ES", "Europe/Rome": "IT", "Europe/Warsaw": "PL", "Europe/Lisbon": "PT",
  "America/Sao_Paulo": "BR", "Asia/Tokyo": "JP", "Asia/Seoul": "KR", "Asia/Ho_Chi_Minh": "VN", "Asia/Riyadh": "SA", "Africa/Cairo": "EG",
  "Africa/Dakar": "SN", "Africa/Abidjan": "CI", "Europe/London": "GB", "America/New_York": "US", "America/Chicago": "US", "America/Los_Angeles": "US",
};

export type ShareSuggestion = { country: string | null; locale: string; source: string };

// Picks the share locale: the language chosen on the site, then the browser's, then the main language of the first
// country found, then English.
export function pickShareLocale(input: { siteLocale?: string | null; serverCountry?: string | null; formCountry?: string | null; languages?: readonly string[]; timeZone?: string | null }): ShareSuggestion {
  const languages = input.languages ?? [];
  const fromBrowser = (() => {
    for (const tag of languages) {
      const region = tag.split(/[-_]/)[1];
      if (region && /^[A-Za-z]{2}$/.test(region)) return region.toUpperCase();
    }
    return input.timeZone ? (ZONE_COUNTRY[input.timeZone] ?? null) : null;
  })();
  const country = [input.serverCountry, input.formCountry, fromBrowser].find((c) => c && /^[A-Za-z]{2}$/.test(c))?.toUpperCase() ?? null;

  const site = input.siteLocale ? localeForTag(input.siteLocale) : null;
  if (site) return { country, locale: site, source: "site" };
  const browser = languages.map(localeForTag).find((l): l is string => Boolean(l));
  if (browser) return { country, locale: browser, source: "browser" };
  if (country) return { country, locale: localeForCountry(country), source: "country" };
  return { country: null, locale: "en", source: "default" };
}
