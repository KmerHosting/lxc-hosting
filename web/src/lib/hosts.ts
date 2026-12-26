import { createSignal } from "solid-js";

// Hosts from GET /api/hosts (public). Shared by every order screen.
export type HostInfo = {
  id: string;
  name: string;
  status: "recommended" | "high_demand" | "maintenance";
  isDefault: boolean;
  sortOrder: number;
  region?: string;
  countryCode?: string | null;
  continentCode?: string | null;
  plans: Record<string, { fits: boolean }>;
};

export const hostFits = (host: HostInfo, plan: string) => host.status !== "maintenance" && host.plans?.[plan]?.fits !== false;

/** Host to pre-select: the default when it fits, else the next one (in list order) that fits. */
export function pickHost(hosts: HostInfo[], plan: string, preferred?: string): HostInfo | null {
  const first = hosts.find((h) => h.id === preferred) ?? hosts.find((h) => h.isDefault) ?? hosts[0];
  if (!first) return null;
  if (hostFits(first, plan)) return first;
  return hosts.find((h) => hostFits(h, plan)) ?? null;
}

/** The list with the `preferred` host first; unchanged without one. */
export function hostsFor(hosts: HostInfo[] | null, preferred?: string): HostInfo[] | null {
  if (!hosts || !preferred || !hosts.some((h) => h.id === preferred)) return hosts;
  return [...hosts.filter((h) => h.id === preferred), ...hosts.filter((h) => h.id !== preferred)];
}

let cached: Promise<HostInfo[] | null> | null = null;

export function loadHosts(): Promise<HostInfo[] | null> {
  cached ??= fetch("/api/hosts")
    .then((r) => (r.ok ? r.json() : null))
    .then((p) => (Array.isArray(p?.hosts) ? (p.hosts as HostInfo[]).slice().sort((a, b) => a.sortOrder - b.sortOrder) : null))
    .catch(() => null)
    .then((list) => {
      if (!list) cached = null;
      return list;
    });
  return cached;
}

/** null while loading; [] when the list is unavailable. */
export function useHosts() {
  const [hosts, setHosts] = createSignal<HostInfo[] | null>(null);
  void loadHosts().then((list) => setHosts(list ?? []));
  return hosts;
}
