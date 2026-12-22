import { currentHostsCopy } from "../lxc-hosts-i18n";
import { locale } from "../locale";

// Customer-facing name of a region, in the page language ("France, Europe"). The stored code
// (e.g. "DE-FRA") stays the identifier used by orders, provisioning and the database, so existing
// instances show the right place without touching their records.
const REGION_COUNTRIES: Record<string, string> = { "DE-FRA": "FR" };

export function countryName(code: string) {
  try {
    return new Intl.DisplayNames([locale()], { type: "region" }).of(code) ?? code;
  } catch {
    return code; // Unknown locale: keep the country code.
  }
}

export function regionLabel(code: string | null | undefined): string {
  const value = String(code ?? "").trim();
  if (!value) return "";
  const country = REGION_COUNTRIES[value.toUpperCase()];
  return country ? `${countryName(country)}, ${currentHostsCopy().continentEurope}` : value;
}
