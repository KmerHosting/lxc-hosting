import { currentHostsCopy } from "../lxc-hosts-i18n";
import { locale } from "../locale";

// The place shown to customers is the one of their server's host (country and continent codes from
// the API), in the page language: "France, Europe". The stored region code (e.g. "DE-FRA") is only an
// identifier; it is used when the API gives no place.
const REGION_PLACES: Record<string, { country: string; continent: string }> = { "DE-FRA": { country: "FR", continent: "EU" } };
// Continent codes as the numbers Intl.DisplayNames translates.
const CONTINENTS: Record<string, string> = { AF: "002", AS: "142", EU: "150", NA: "003", OC: "009", SA: "005" };

// Countries with a flag file in public/flags.
const FLAGS = new Set(["FR"]);

/** Path of the country's flag; null when there is no file for it. */
export function flagUrl(country?: string | null): string | null {
  const code = String(country ?? "").trim().toUpperCase();
  return FLAGS.has(code) ? `/flags/${code.toLowerCase()}.svg` : null;
}

function displayName(code: string) {
  try {
    return new Intl.DisplayNames([locale()], { type: "region" }).of(code) ?? code;
  } catch {
    return code; // Unknown locale or code: keep the code.
  }
}

/** "France, Europe" in the page language; null when the country is unknown. */
export function placeLabel(country?: string | null, continent?: string | null, separator = ", "): string | null {
  if (!country) return null;
  const parts = [displayName(country)];
  if (continent === "EU") parts.push(currentHostsCopy().continentEurope);
  else if (continent && CONTINENTS[continent]) parts.push(displayName(CONTINENTS[continent]));
  return parts.join(separator);
}

export function regionLabel(code: string | null | undefined, country?: string | null, continent?: string | null): string {
  const place = placeLabel(country, continent);
  if (place) return place;
  const value = String(code ?? "").trim();
  const known = REGION_PLACES[value.toUpperCase()];
  return known ? placeLabel(known.country, known.continent)! : value;
}
