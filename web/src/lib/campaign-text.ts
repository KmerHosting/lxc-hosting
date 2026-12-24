// Texts of the promotional banner in every language of the KmerHosting sites. The same file is in
// the website, the dashboard and the VPS portal. A campaign keeps its message per language; one
// that has no text in the visitor's language is shown in English.
export type CampaignTexts = {
  message: { en: string; fr: string }
  actionLabel: { en: string | null; fr: string | null }
  translations?: Record<string, { message?: string; action?: string }> | null
  percent: number | null
  minTopupMicros: number | null
  promoCode: string | null
  endsAt: string
}

/** Fixed words: copy the code, copied, default button, close. */
const WORDS: Record<string, readonly [string, string, string, string]> = {
  en: ["Copy code", "Copied", "Get the offer", "Close"],
  fr: ["Copier le code", "Copié", "Profiter de l’offre", "Fermer"],
  es: ["Copiar código", "Copiado", "Aprovechar la oferta", "Cerrar"],
  pt: ["Copiar código", "Copiado", "Aproveitar a oferta", "Fechar"],
  de: ["Code kopieren", "Kopiert", "Angebot nutzen", "Schließen"],
  it: ["Copia codice", "Copiato", "Approfitta dell’offerta", "Chiudi"],
  nl: ["Code kopiëren", "Gekopieerd", "Aanbieding bekijken", "Sluiten"],
  pl: ["Kopiuj kod", "Skopiowano", "Skorzystaj z oferty", "Zamknij"],
  ru: ["Копировать код", "Скопировано", "Получить предложение", "Закрыть"],
  tr: ["Kodu kopyala", "Kopyalandı", "Tekliften yararlan", "Kapat"],
  ar: ["نسخ الرمز", "تم النسخ", "استفد من العرض", "إغلاق"],
  fa: ["کپی کد", "کپی شد", "استفاده از پیشنهاد", "بستن"],
  ur: ["کوڈ کاپی کریں", "کاپی ہو گیا", "پیشکش حاصل کریں", "بند کریں"],
  hi: ["कोड कॉपी करें", "कॉपी हो गया", "ऑफ़र पाएं", "बंद करें"],
  bn: ["কোড কপি করুন", "কপি হয়েছে", "অফারটি নিন", "বন্ধ করুন"],
  mr: ["कोड कॉपी करा", "कॉपी झाला", "ऑफर मिळवा", "बंद करा"],
  gu: ["કોડ કૉપિ કરો", "કૉપિ થયું", "ઑફર મેળવો", "બંધ કરો"],
  pa: ["ਕੋਡ ਕਾਪੀ ਕਰੋ", "ਕਾਪੀ ਹੋ ਗਿਆ", "ਪੇਸ਼ਕਸ਼ ਲਵੋ", "ਬੰਦ ਕਰੋ"],
  ta: ["குறியீட்டை நகலெடு", "நகலெடுக்கப்பட்டது", "சலுகையைப் பெறுங்கள்", "மூடு"],
  te: ["కోడ్ కాపీ చేయండి", "కాపీ అయింది", "ఆఫర్ పొందండి", "మూసివేయండి"],
  id: ["Salin kode", "Tersalin", "Ambil penawaran", "Tutup"],
  vi: ["Sao chép mã", "Đã sao chép", "Nhận ưu đãi", "Đóng"],
  ja: ["コードをコピー", "コピーしました", "特典を利用する", "閉じる"],
  ko: ["코드 복사", "복사됨", "혜택 받기", "닫기"],
  "zh-Hans": ["复制代码", "已复制", "领取优惠", "关闭"],
  "zh-Hant": ["複製代碼", "已複製", "領取優惠", "關閉"],
}

/** The value of a language, then of its base ("pt" for "pt-BR"). */
function pick<T>(values: Record<string, T>, locale: string): T | undefined {
  return values[locale] ?? values[locale.split('-')[0]]
}

export function bannerWords(locale: string) {
  const [copy, copied, action, close] = pick(WORDS, locale) ?? WORDS.en
  return { copy, copied, action, close }
}

/** The language of the message: the visitor's when the campaign has it, else English. */
function messageOf(campaign: CampaignTexts, locale: string) {
  if (locale.startsWith('fr') && campaign.message.fr) return { text: campaign.message.fr, locale: 'fr' }
  const own = locale.startsWith('en') ? undefined : pick(campaign.translations ?? {}, locale)?.message
  return own ? { text: own, locale } : { text: campaign.message.en, locale: 'en' }
}

export function campaignAction(campaign: CampaignTexts, locale: string) {
  // The button follows the language of the message, so the banner never mixes two languages.
  const used = messageOf(campaign, locale).locale
  const own = used === 'en' ? campaign.actionLabel.en : used === 'fr' ? campaign.actionLabel.fr : pick(campaign.translations ?? {}, used)?.action
  return own || bannerWords(used).action
}

function dayText(value: Date, locale: string) {
  if (locale === 'en') return value.toLocaleDateString('en-US', { month: 'short', day: 'numeric', timeZone: 'Africa/Douala' })
  // "1er décembre" in French. Western calendar and digits everywhere, as in the prices.
  const text = value.toLocaleDateString(`${locale}-u-ca-gregory-nu-latn`, { month: 'long', day: 'numeric', timeZone: 'Africa/Douala' })
  return locale === 'fr' ? text.replace(/^1 /, '1er ') : text
}

/** Fills {percent}, {min}, {code} and {end} so the text follows the campaign settings. */
export function campaignText(campaign: CampaignTexts, visitor: string) {
  const { text, locale } = messageOf(campaign, String(visitor || 'en'))
  const minimum = campaign.minTopupMicros ? Number((campaign.minTopupMicros / 1_000_000).toFixed(2)) : 0
  // The end date is exclusive (00:00 the next day), so show the last full day.
  const end = dayText(new Date(Date.parse(campaign.endsAt) - 1000), locale)
  // Function replacers, so a "$" in a value is never read as a replacement pattern.
  return text
    .replaceAll('{percent}', () => String(campaign.percent ?? ''))
    .replaceAll('{min}', () => (minimum ? (locale === 'fr' ? `${minimum} $` : `$${minimum}`) : ''))
    .replaceAll('{code}', () => campaign.promoCode || '')
    .replaceAll('{end}', () => end)
}
