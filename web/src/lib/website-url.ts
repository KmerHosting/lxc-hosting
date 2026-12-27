
// The website prefixes its pages with the language, except English and the documentation.
export function websiteUrl(path: string, locale: string) {
  const unprefixed = locale === "en" || path === "/docs" || path.startsWith("/docs/");
  const prefix = unprefixed ? "" : `/${locale}`;
  return `https://kmerhosting.com${prefix}${path}`;
}
