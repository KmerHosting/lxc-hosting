import { currentOrderCopy } from "./lxc-order-i18n";
import { normalizeLocale } from "@kmerhosting/i18n";

const labels: Record<string, (count: number) => string> = {
  en: (count) => `${count} extra ports (TCP/UDP)`,
  fr: (count) => `${count} ports supplémentaires (TCP/UDP)`,
  "zh-Hans": (count) => `${count} 个额外端口（TCP/UDP）`,
};

/** "20 extra ports (TCP/UDP)" in the page language, English when there is no translation. */
export function extraPortsLabel(locale: string | null | undefined, count: number) {
  const code = normalizeLocale(locale || "en") || "en";
  return (labels[code] || labels.en)(count);
}

export function currentExtraPortsLabel() {
  const text = currentOrderCopy().extraPorts;
  return (count: number) => text.replace("{{n}}", String(count));
}
