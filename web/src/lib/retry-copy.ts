// Shown while an action waits for the connection or the server to come back.
const copy: Record<string, string> = {
  en: "Connection lost. We will try again automatically.",
  fr: "Connexion perdue. Nous réessaierons automatiquement.",
  es: "Conexión perdida. Lo intentaremos de nuevo automáticamente.",
  pt: "Ligação perdida. Tentaremos novamente automaticamente.",
  de: "Verbindung unterbrochen. Wir versuchen es automatisch erneut.",
  "zh-Hans": "连接已断开。我们会自动重试。",
  "zh-Hant": "連線已中斷。我們會自動重試。",
  ar: "انقطع الاتصال. سنحاول مرة أخرى تلقائيًا.",
  hi: "कनेक्शन टूट गया। हम अपने आप फिर से कोशिश करेंगे।",
  bn: "সংযোগ বিচ্ছিন্ন হয়েছে। আমরা স্বয়ংক্রিয়ভাবে আবার চেষ্টা করব।",
  id: "Koneksi terputus. Kami akan mencoba lagi secara otomatis.",
  ja: "接続が切れました。自動的に再試行します。",
  ru: "Соединение потеряно. Мы автоматически повторим попытку.",
  it: "Connessione persa. Riproveremo automaticamente.",
  ko: "연결이 끊어졌습니다. 자동으로 다시 시도합니다.",
  tr: "Bağlantı kesildi. Otomatik olarak yeniden deneyeceğiz.",
  vi: "Mất kết nối. Chúng tôi sẽ tự động thử lại.",
  ur: "رابطہ منقطع ہو گیا۔ ہم خود بخود دوبارہ کوشش کریں گے۔",
  nl: "Verbinding verbroken. We proberen het automatisch opnieuw.",
  pl: "Utracono połączenie. Spróbujemy ponownie automatycznie.",
  fa: "اتصال قطع شد. به‌طور خودکار دوباره تلاش می‌کنیم.",
};

export const retryCopy = (locale: string | null | undefined) => copy[locale ?? "en"] ?? copy.en;
