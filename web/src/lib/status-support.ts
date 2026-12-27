// Words of the status screens' support pop-up and theme switch, in the languages of
// lib/status-copy.ts. The same file is used by the website, the Dashboard and the LXC project.
export type StatusSupportCopy = {
  liveChat: string;
  liveChatFailed: string;
  close: string;
  lightTheme: string;
  darkTheme: string;
  status: string;
};

export const STATUS_PAGE_URL = "https://status.kmerhosting.com/";
export const STATUS_HOME_URL = "https://kmerhosting.com/";
export const STATUS_SUPPORT_EMAIL = "support@kmerhosting.com";
export const STATUS_WHATSAPP_NUMBER = "+237 694 19 34 93";
export const STATUS_WHATSAPP_URL = "https://wa.me/237694193493";

const copy: Record<string, StatusSupportCopy> = {
  "en": {
    liveChat: "Live chat",
    liveChatFailed: "Live chat could not be loaded. Please try again.",
    close: "Close",
    lightTheme: "Use light theme",
    darkTheme: "Use dark theme",
    status: "System status",
  },
  "fr": {
    liveChat: "Chat en direct",
    liveChatFailed: "Le chat n’a pas pu se charger. Réessayez.",
    close: "Fermer",
    lightTheme: "Utiliser le thème clair",
    darkTheme: "Utiliser le thème sombre",
    status: "État des services",
  },
  "es": {
    liveChat: "Chat en vivo",
    liveChatFailed: "No se pudo cargar el chat. Inténtalo de nuevo.",
    close: "Cerrar",
    lightTheme: "Usar tema claro",
    darkTheme: "Usar tema oscuro",
    status: "Estado de los servicios",
  },
  "pt": {
    liveChat: "Chat em direto",
    liveChatFailed: "Não foi possível carregar o chat. Tente novamente.",
    close: "Fechar",
    lightTheme: "Usar tema claro",
    darkTheme: "Usar tema escuro",
    status: "Estado dos serviços",
  },
  "de": {
    liveChat: "Live-Chat",
    liveChatFailed: "Der Chat konnte nicht geladen werden. Bitte erneut versuchen.",
    close: "Schließen",
    lightTheme: "Helles Design verwenden",
    darkTheme: "Dunkles Design verwenden",
    status: "Systemstatus",
  },
  "zh-Hans": {
    liveChat: "在线聊天",
    liveChatFailed: "无法加载聊天，请重试。",
    close: "关闭",
    lightTheme: "使用浅色主题",
    darkTheme: "使用深色主题",
    status: "服务状态",
  },
  "zh-Hant": {
    liveChat: "線上聊天",
    liveChatFailed: "無法載入聊天，請重試。",
    close: "關閉",
    lightTheme: "使用淺色主題",
    darkTheme: "使用深色主題",
    status: "服務狀態",
  },
  "ar": {
    liveChat: "الدردشة المباشرة",
    liveChatFailed: "تعذر تحميل الدردشة. حاول مرة أخرى.",
    close: "إغلاق",
    lightTheme: "استخدام المظهر الفاتح",
    darkTheme: "استخدام المظهر الداكن",
    status: "حالة الخدمات",
  },
  "hi": {
    liveChat: "लाइव चैट",
    liveChatFailed: "चैट लोड नहीं हो सकी। फिर से प्रयास करें।",
    close: "बंद करें",
    lightTheme: "हल्की थीम उपयोग करें",
    darkTheme: "गहरी थीम उपयोग करें",
    status: "सेवाओं की स्थिति",
  },
  "bn": {
    liveChat: "লাইভ চ্যাট",
    liveChatFailed: "চ্যাট লোড করা যায়নি। আবার চেষ্টা করুন।",
    close: "বন্ধ করুন",
    lightTheme: "হালকা থিম ব্যবহার করুন",
    darkTheme: "গাঢ় থিম ব্যবহার করুন",
    status: "পরিষেবার অবস্থা",
  },
  "id": {
    liveChat: "Chat langsung",
    liveChatFailed: "Chat tidak dapat dimuat. Coba lagi.",
    close: "Tutup",
    lightTheme: "Gunakan tema terang",
    darkTheme: "Gunakan tema gelap",
    status: "Status layanan",
  },
  "ja": {
    liveChat: "ライブチャット",
    liveChatFailed: "チャットを読み込めませんでした。もう一度お試しください。",
    close: "閉じる",
    lightTheme: "ライトテーマを使用",
    darkTheme: "ダークテーマを使用",
    status: "サービスの稼働状況",
  },
  "ru": {
    liveChat: "Онлайн-чат",
    liveChatFailed: "Не удалось загрузить чат. Попробуйте ещё раз.",
    close: "Закрыть",
    lightTheme: "Светлая тема",
    darkTheme: "Тёмная тема",
    status: "Состояние сервисов",
  },
  "it": {
    liveChat: "Chat dal vivo",
    liveChatFailed: "Impossibile caricare la chat. Riprova.",
    close: "Chiudi",
    lightTheme: "Usa il tema chiaro",
    darkTheme: "Usa il tema scuro",
    status: "Stato dei servizi",
  },
  "ko": {
    liveChat: "실시간 채팅",
    liveChatFailed: "채팅을 불러오지 못했습니다. 다시 시도해 주세요.",
    close: "닫기",
    lightTheme: "밝은 테마 사용",
    darkTheme: "어두운 테마 사용",
    status: "서비스 상태",
  },
  "tr": {
    liveChat: "Canlı sohbet",
    liveChatFailed: "Sohbet yüklenemedi. Lütfen tekrar deneyin.",
    close: "Kapat",
    lightTheme: "Açık temayı kullan",
    darkTheme: "Koyu temayı kullan",
    status: "Hizmet durumu",
  },
  "vi": {
    liveChat: "Trò chuyện trực tiếp",
    liveChatFailed: "Không thể tải trò chuyện. Vui lòng thử lại.",
    close: "Đóng",
    lightTheme: "Dùng giao diện sáng",
    darkTheme: "Dùng giao diện tối",
    status: "Trạng thái dịch vụ",
  },
  "ur": {
    liveChat: "لائیو چیٹ",
    liveChatFailed: "چیٹ لوڈ نہیں ہو سکی۔ دوبارہ کوشش کریں۔",
    close: "بند کریں",
    lightTheme: "ہلکی تھیم استعمال کریں",
    darkTheme: "گہری تھیم استعمال کریں",
    status: "سروسز کی حالت",
  },
  "nl": {
    liveChat: "Livechat",
    liveChatFailed: "De chat kon niet worden geladen. Probeer het opnieuw.",
    close: "Sluiten",
    lightTheme: "Licht thema gebruiken",
    darkTheme: "Donker thema gebruiken",
    status: "Servicestatus",
  },
  "pl": {
    liveChat: "Czat na żywo",
    liveChatFailed: "Nie udało się wczytać czatu. Spróbuj ponownie.",
    close: "Zamknij",
    lightTheme: "Użyj jasnego motywu",
    darkTheme: "Użyj ciemnego motywu",
    status: "Stan usług",
  },
  "fa": {
    liveChat: "گفتگوی زنده",
    liveChatFailed: "بارگذاری گفتگو ممکن نشد. دوباره تلاش کنید.",
    close: "بستن",
    lightTheme: "استفاده از پوسته روشن",
    darkTheme: "استفاده از پوسته تیره",
    status: "وضعیت سرویس‌ها",
  },
  gu: {
    liveChat: "લાઇવ ચેટ",
    liveChatFailed: "લાઇવ ચેટ લોડ થઈ શકી નથી. ફરી પ્રયાસ કરો.",
    close: "બંધ કરો",
    lightTheme: "લાઇટ થીમ વાપરો",
    darkTheme: "ડાર્ક થીમ વાપરો",
    status: "સિસ્ટમની સ્થિતિ",
  },
  mr: {
    liveChat: "लाइव्ह चॅट",
    liveChatFailed: "लाइव्ह चॅट लोड होऊ शकले नाही. पुन्हा प्रयत्न करा.",
    close: "बंद करा",
    lightTheme: "लाइट थीम वापरा",
    darkTheme: "डार्क थीम वापरा",
    status: "सिस्टमची स्थिती",
  },
  pa: {
    liveChat: "ਲਾਈਵ ਚੈਟ",
    liveChatFailed: "ਲਾਈਵ ਚੈਟ ਲੋਡ ਨਹੀਂ ਹੋ ਸਕੀ। ਦੁਬਾਰਾ ਕੋਸ਼ਿਸ਼ ਕਰੋ।",
    close: "ਬੰਦ ਕਰੋ",
    lightTheme: "ਲਾਈਟ ਥੀਮ ਵਰਤੋ",
    darkTheme: "ਡਾਰਕ ਥੀਮ ਵਰਤੋ",
    status: "ਸਿਸਟਮ ਦੀ ਸਥਿਤੀ",
  },
  ta: {
    liveChat: "நேரடி அரட்டை",
    liveChatFailed: "நேரடி அரட்டையை ஏற்ற முடியவில்லை. மீண்டும் முயலவும்.",
    close: "மூடு",
    lightTheme: "ஒளித் தீமைப் பயன்படுத்தவும்",
    darkTheme: "இருள் தீமைப் பயன்படுத்தவும்",
    status: "கணினி நிலை",
  },
  te: {
    liveChat: "లైవ్ చాట్",
    liveChatFailed: "లైవ్ చాట్‌ను లోడ్ చేయలేకపోయాము. మళ్లీ ప్రయత్నించండి.",
    close: "మూసివేయండి",
    lightTheme: "లైట్ థీమ్ ఉపయోగించండి",
    darkTheme: "డార్క్ థీమ్ ఉపయోగించండి",
    status: "సిస్టమ్ స్థితి",
  },
};

export function statusSupportCopy(locale: string | null | undefined): StatusSupportCopy {
  return copy[locale ?? "en"] ?? copy.en;
}
