// Free VPS share link: the text and the website page in the sharer's language.
// Country order: what the server knows (billing profile, account, earlier requests, request IP), the form's country,
// then the browser languages and time zone; English last.

export const SHARE_SITE = "https://kmerhosting.com";
export const SHARE_PATH = "/services/lxc-vps-hosting";

// "$1" and "KmerHosting" stay unchanged in every language.
export const SHARE_TEXTS: Record<string, string> = {
  en: "Get your own VPS with full root access from $1 per month at KmerHosting.",
  ar: "احصل على خادم VPS خاص بك بصلاحيات root كاملة بدءًا من $1 شهريًا لدى KmerHosting.",
  bn: "KmerHosting-এ মাসে $1 থেকে পূর্ণ root অ্যাক্সেসসহ নিজের VPS নিন।",
  de: "Hol dir deinen eigenen VPS mit vollem Root-Zugriff ab $1 pro Monat bei KmerHosting.",
  es: "Consigue tu propio VPS con acceso root completo desde $1 al mes en KmerHosting.",
  fa: "VPS اختصاصی خود را با دسترسی کامل root از ماهانه $1 در KmerHosting دریافت کنید.",
  fr: "Obtenez votre propre VPS avec accès root complet à partir de $1 par mois chez KmerHosting.",
  gu: "KmerHosting પર દર મહિને $1 થી સંપૂર્ણ root એક્સેસ સાથે તમારું પોતાનું VPS મેળવો.",
  hi: "KmerHosting पर $1 प्रति माह से पूर्ण root एक्सेस वाला अपना VPS पाएँ।",
  id: "Dapatkan VPS Anda sendiri dengan akses root penuh mulai $1 per bulan di KmerHosting.",
  it: "Ottieni il tuo VPS con accesso root completo da $1 al mese su KmerHosting.",
  ja: "KmerHosting で、フル root アクセス付きの自分だけの VPS を月額 $1 から。",
  ko: "KmerHosting에서 전체 root 권한이 있는 나만의 VPS를 월 $1부터 시작하세요.",
  mr: "KmerHosting वर दरमहा $1 पासून पूर्ण root अ‍ॅक्सेससह तुमचा स्वतःचा VPS मिळवा.",
  nl: "Krijg je eigen VPS met volledige root-toegang vanaf $1 per maand bij KmerHosting.",
  pa: "KmerHosting 'ਤੇ ਪ੍ਰਤੀ ਮਹੀਨਾ $1 ਤੋਂ ਪੂਰੀ root ਪਹੁੰਚ ਵਾਲਾ ਆਪਣਾ VPS ਲਓ।",
  pl: "Zdobądź własny VPS z pełnym dostępem root już od $1 miesięcznie w KmerHosting.",
  pt: "Tenha seu próprio VPS com acesso root completo a partir de $1 por mês na KmerHosting.",
  ru: "Получите собственный VPS с полным root-доступом от $1 в месяц в KmerHosting.",
  ta: "KmerHosting-இல் மாதம் $1 முதல் முழு root அணுகலுடன் உங்கள் சொந்த VPS-ஐப் பெறுங்கள்.",
  te: "KmerHosting లో నెలకు $1 నుండి పూర్తి root యాక్సెస్‌తో మీ సొంత VPS పొందండి.",
  tr: "KmerHosting'de ayda $1'dan başlayan fiyatlarla tam root erişimli kendi VPS'inizi edinin.",
  ur: "KmerHosting پر $1 ماہانہ سے مکمل root رسائی کے ساتھ اپنا VPS حاصل کریں۔",
  vi: "Sở hữu VPS riêng với toàn quyền root chỉ từ $1 mỗi tháng tại KmerHosting.",
  "zh-Hans": "在 KmerHosting 获取拥有完整 root 权限的专属 VPS，每月 $1 起。",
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

// Languages that fit a country besides its main one (browser language wins when it is one of these).
const ALSO_FITS: Record<string, string[]> = {
  IN: ["hi", "bn", "gu", "mr", "pa", "ta", "te", "ur", "en"],
  PK: ["ur", "pa", "en"],
  BD: ["bn", "en"],
  CM: ["fr", "en"],
  CA: ["en", "fr"],
  BE: ["fr", "nl", "de"],
  CH: ["de", "fr", "it"],
  LU: ["fr", "de"],
  SG: ["zh-Hans", "en"],
  NG: ["en"],
  MA: ["ar", "fr"],
  DZ: ["ar", "fr"],
  TN: ["ar", "fr"],
  LK: ["ta", "en"],
};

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

// Picks the share locale: the first country found, then the browser language when it fits that country.
export function pickShareLocale(input: { serverCountry?: string | null; formCountry?: string | null; languages?: readonly string[]; timeZone?: string | null }): ShareSuggestion {
  const langs = (input.languages ?? []).map(localeForTag).filter((l): l is string => Boolean(l));
  const fromBrowser = (() => {
    for (const tag of input.languages ?? []) {
      const region = tag.split(/[-_]/)[1];
      if (region && /^[A-Za-z]{2}$/.test(region)) return region.toUpperCase();
    }
    return input.timeZone ? (ZONE_COUNTRY[input.timeZone] ?? null) : null;
  })();
  const found: [string | null | undefined, string][] = [
    [input.serverCountry, "server"],
    [input.formCountry, "form"],
    [fromBrowser, "browser"],
  ];
  for (const [raw, source] of found) {
    if (!raw || !/^[A-Za-z]{2}$/.test(raw)) continue;
    const country = raw.toUpperCase();
    const main = localeForCountry(country);
    const fits = new Set([main, ...(ALSO_FITS[country] ?? [])]);
    const preferred = langs.find((l) => fits.has(l));
    return { country, locale: preferred ?? main, source };
  }
  // No country: the first supported browser language, else English.
  return { country: null, locale: langs[0] ?? "en", source: langs[0] ? "browser" : "default" };
}
