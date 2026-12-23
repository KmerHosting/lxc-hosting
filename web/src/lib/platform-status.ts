// Platform status published by the administrator console (maintenance switch).
// Public endpoint, no credentials: it only carries what the maintenance screen shows.

export type PlatformTarget = "website" | "dash" | "lxc";

export type PlatformState = {
  maintenance: boolean;
  reason: string | null;
  expectedEnd: string | null;
};

// Served by the website, which keeps one copy for every platform: asking the Edge Function from
// each open tab filled the Supabase log quota.
export const PLATFORM_STATUS_URL = "https://kmerhosting.com/api/platform-status";

const open: PlatformState = { maintenance: false, reason: null, expectedEnd: null };

// Fails open: if the status cannot be read, the platform is shown as usual.
export async function fetchPlatformState(
  target: PlatformTarget,
  init?: RequestInit,
): Promise<PlatformState> {
  try {
    const response = await fetch(PLATFORM_STATUS_URL, {
      ...init,
      signal: init?.signal ?? AbortSignal.timeout(2500),
    });
    if (!response.ok) return open;
    const payload = (await response.json()) as { targets?: Record<string, Partial<PlatformState>> };
    const state = payload.targets?.[target];
    if (!state?.maintenance) return open;
    return {
      maintenance: true,
      reason: typeof state.reason === "string" && state.reason.trim() ? state.reason.trim() : null,
      expectedEnd: typeof state.expectedEnd === "string" ? state.expectedEnd : null,
    };
  } catch {
    return open;
  }
}

// The expected end in the visitor's language, or null when there is none or it has already
// passed (the screen then says "back soon"). In the browser it uses the visitor's time zone;
// pass a time zone (for example 'UTC' on the server) to print it with its name.
export function formatExpectedEnd(
  expectedEnd: string | null,
  locale: string,
  timeZone?: string,
): string | null {
  if (!expectedEnd) return null;
  const date = new Date(expectedEnd);
  if (Number.isNaN(date.getTime()) || date.getTime() <= Date.now()) return null;
  const options: Intl.DateTimeFormatOptions = timeZone
    ? { dateStyle: "medium", timeStyle: "long", timeZone }
    : { dateStyle: "medium", timeStyle: "short" };
  try {
    return new Intl.DateTimeFormat(locale, options).format(date);
  } catch {
    return new Intl.DateTimeFormat("en", options).format(date);
  }
}
