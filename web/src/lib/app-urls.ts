// Address of the customer Dashboard. A build for test domains (DEPLOY-TEST.md) sets
// NEXT_PUBLIC_DASH_URL=https://dash-test.kmerhosting.com, so sign-in, credit and account links go
// to the test copy of the Dashboard instead of production.
const PRODUCTION_DASH = "https://dash.kmerhosting.com";

/** The Dashboard origin, without a trailing slash. */
export function dashOrigin(configured: string | undefined = import.meta.env.NEXT_PUBLIC_DASH_URL): string {
  const value = configured?.trim().replace(/\/+$/, "");
  return value && /^https?:\/\//.test(value) ? value : PRODUCTION_DASH;
}

export const DASH_ORIGIN = dashOrigin();

/** An address on the Dashboard: `dash("/?view=credit")`. */
export function dash(path = "/"): string {
  return `${DASH_ORIGIN}${path}`;
}
