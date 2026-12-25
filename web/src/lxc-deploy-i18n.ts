import { locale } from "./locale";
import { normalizeLocale, type KmerLocale } from "./lib/locales";

export const DEPLOY_INSTANCE_LABELS: Record<KmerLocale, string> = {
  en: "Deploy an instance",
  fr: "Déployer une instance",
  es: "Desplegar una instancia",
  pt: "Implementar uma instância",
  de: "Eine Instanz bereitstellen",
  "zh-Hans": "部署实例",
  "zh-Hant": "部署執行個體",
  ar: "نشر مثيل",
  hi: "इंस्टेंस तैनात करें", pa: "ਇੰਸਟੈਂਸ ਡਿਪਲੌਇ ਕਰੋ", gu: "ઇન્સ્ટન્સ ડિપ્લોય કરો", mr: "इन्स्टन्स तैनात करा", te: "ఇన్‌స్టాన్స్‌ను డిప్లాయ్ చేయండి", ta: "நிகழ்வை நிறுவு",
  bn: "ইনস্ট্যান্স ডিপ্লয় করুন",
  id: "Deploy instans",
  ja: "インスタンスをデプロイ",
  ru: "Развернуть экземпляр",
  it: "Distribuisci un'istanza",
  ko: "인스턴스 배포",
  tr: "Bir örnek dağıt",
  vi: "Triển khai một phiên bản",
  ur: "انسٹنس تعینات کریں",
  nl: "Een instantie implementeren",
  pl: "Wdróż instancję",
  fa: "استقرار یک نمونه",
};

export function deployInstanceLabel(locale: string) {
  return DEPLOY_INSTANCE_LABELS[normalizeLocale(locale) || "en"];
}

export function currentDeployInstanceLabel() {
  return deployInstanceLabel(locale());
}
