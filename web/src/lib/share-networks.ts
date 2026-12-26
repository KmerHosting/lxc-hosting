// Share shortcuts of the Free VPS page, picked for where the customer is. The browser time zone
// says it best (it stays right behind a VPN); the page language is the fallback. A network
// without a web share link (WeChat, KakaoTalk, Zalo) copies the text and the link instead.

/** What every customer shares. Never translated. */
export const SHARE_TEXT = "$1 VPS for small personal projects such as testing sandboxes, learning Linux, and more.";
export const SHARE_URL = "https://kmerhosting.com/vps-hosting";

export type ShareNetwork = { name: string; href?: (url: string, text: string) => string };

export type ShareRegion = "cn" | "tw" | "ru" | "ir" | "jp" | "kr" | "th" | "vn" | "west" | "global";

const e = encodeURIComponent;

const WHATSAPP: ShareNetwork = { name: "WhatsApp", href: (u, t) => `https://wa.me/?text=${e(`${t} ${u}`)}` };
const TELEGRAM: ShareNetwork = { name: "Telegram", href: (u, t) => `https://t.me/share/url?url=${e(u)}&text=${e(t)}` };
const FACEBOOK: ShareNetwork = { name: "Facebook", href: (u) => `https://www.facebook.com/sharer/sharer.php?u=${e(u)}` };
const X: ShareNetwork = { name: "X", href: (u, t) => `https://twitter.com/intent/tweet?text=${e(t)}&url=${e(u)}` };
const LINKEDIN: ShareNetwork = { name: "LinkedIn", href: (u) => `https://www.linkedin.com/sharing/share-offsite/?url=${e(u)}` };
const REDDIT: ShareNetwork = { name: "Reddit", href: (u, t) => `https://www.reddit.com/submit?url=${e(u)}&title=${e(t)}` };
const VK: ShareNetwork = { name: "VK", href: (u, t) => `https://vk.com/share.php?url=${e(u)}&title=${e(t)}` };
const OK: ShareNetwork = { name: "OK", href: (u, t) => `https://connect.ok.ru/offer?url=${e(u)}&title=${e(t)}` };
const LINE: ShareNetwork = { name: "LINE", href: (u) => `https://social-plugins.line.me/lineit/share?url=${e(u)}` };
const WEIBO: ShareNetwork = { name: "Weibo", href: (u, t) => `https://service.weibo.com/share/share.php?url=${e(u)}&title=${e(t)}` };
const QQ: ShareNetwork = { name: "QQ", href: (u, t) => `https://connect.qq.com/widget/shareqq/index.html?url=${e(u)}&title=${e(t)}` };
const WECHAT: ShareNetwork = { name: "WeChat" };
const KAKAOTALK: ShareNetwork = { name: "KakaoTalk" };
const ZALO: ShareNetwork = { name: "Zalo" };

export const SHARE_NETWORKS: Record<ShareRegion, ShareNetwork[]> = {
  cn: [WECHAT, QQ, WEIBO],
  tw: [LINE, FACEBOOK, WHATSAPP, TELEGRAM],
  ru: [TELEGRAM, VK, WHATSAPP, OK],
  ir: [TELEGRAM, WHATSAPP],
  jp: [LINE, X, FACEBOOK],
  kr: [KAKAOTALK, X, FACEBOOK],
  th: [LINE, FACEBOOK, X],
  vn: [ZALO, FACEBOOK, TELEGRAM],
  west: [WHATSAPP, FACEBOOK, X, LINKEDIN, REDDIT, TELEGRAM],
  global: [WHATSAPP, FACEBOOK, TELEGRAM, X],
};

const ZONES: [ShareRegion, RegExp][] = [
  ["cn", /^Asia\/(Shanghai|Chongqing|Chungking|Harbin|Urumqi|Kashgar)$/],
  ["tw", /^Asia\/(Hong_Kong|Macau|Taipei)$/],
  ["ir", /^Asia\/Tehran$/],
  ["jp", /^Asia\/Tokyo$/],
  ["kr", /^Asia\/Seoul$/],
  ["vn", /^Asia\/(Ho_Chi_Minh|Saigon)$/],
  ["th", /^Asia\/Bangkok$/],
  [
    "ru",
    /^(Europe\/(Moscow|Kaliningrad|Samara|Volgograd|Saratov|Ulyanovsk|Astrakhan|Kirov|Minsk)|Asia\/(Yekaterinburg|Omsk|Novosibirsk|Barnaul|Tomsk|Novokuznetsk|Krasnoyarsk|Irkutsk|Chita|Yakutsk|Khandyga|Vladivostok|Ust-Nera|Magadan|Sakhalin|Srednekolymsk|Kamchatka|Anadyr|Almaty|Tashkent|Bishkek|Dushanbe))$/,
  ],
  ["global", /^(Europe|Asia)\/Istanbul$/],
  ["west", /^(Europe|America|Australia|Pacific\/Auckland|Atlantic)\b/],
];

const LOCALES: Record<string, ShareRegion> = { "zh-Hans": "cn", ru: "ru", fa: "ir", ja: "jp", ko: "kr", vi: "vn" };

export function shareRegion(timeZone: string | undefined, locale: string): ShareRegion {
  if (timeZone) {
    for (const [region, pattern] of ZONES) if (pattern.test(timeZone)) return region;
    if (/^(Africa|Asia|Indian)\//.test(timeZone)) return "global";
  }
  return LOCALES[locale] ?? "global";
}

export function browserTimeZone(): string | undefined {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone;
  } catch {
    return undefined;
  }
}

export function shareNetworks(locale: string, timeZone = browserTimeZone()): ShareNetwork[] {
  return SHARE_NETWORKS[shareRegion(timeZone, locale)];
}
