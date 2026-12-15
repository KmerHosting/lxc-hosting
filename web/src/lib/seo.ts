// Central SEO helper. Public routes call publicSeo(); private routes call privateSeo().
// Keeps titles/descriptions/canonical/OG/Twitter tags consistent across the app.

export const SITE_URL = "https://yourtinyserver.kmerhosting.com";
export const SITE_NAME = "YourTinyServer";
export const DEFAULT_SOCIAL_IMAGE = "https://lxc.kmerhosting.com/og-kmerhosting-2026.png";

export interface PublicSeoOptions {
  title: string;
  description: string;
  path: string; // e.g. "/pricing" — used to build canonical + og:url
  image?: string; // optional absolute URL for og:image (leaf routes only)
}

export function publicSeo(opts: PublicSeoOptions) {
  const url = `${SITE_URL}${opts.path === "/" ? "" : opts.path}`;
  const meta: Array<Record<string, string>> = [
    { title: opts.title },
    { name: "description", content: opts.description },
    { name: "robots", content: "index,follow" },
    { property: "og:title", content: opts.title },
    { property: "og:description", content: opts.description },
    { property: "og:type", content: "website" },
    { property: "og:site_name", content: SITE_NAME },
    { property: "og:url", content: url },
    { name: "twitter:card", content: "summary_large_image" },
    { name: "twitter:title", content: opts.title },
    { name: "twitter:description", content: opts.description },
  ];
  const image = opts.image || DEFAULT_SOCIAL_IMAGE;
  meta.push({ property: "og:image", content: image });
  meta.push({ name: "twitter:image", content: image });
  return {
    meta,
    links: [{ rel: "canonical", href: url }],
  };
}

export function privateSeo(title: string) {
  return {
    meta: [
      { title: `${title} — ${SITE_NAME}` },
      { name: "robots", content: "noindex,nofollow" },
    ],
  };
}
