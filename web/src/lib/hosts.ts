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

/** What the card of a host says for a plan. When every recommended host is full, the first one with
 * room is the recommended one. */
export function hostBadge(hosts: HostInfo[], host: HostInfo, plan: string): "recommended" | "high_demand" | "maintenance" | "full" {
  if (host.status === "maintenance") return "maintenance";
  if (!hostFits(host, plan)) return "full";
  if (hosts.some((h) => h.status === "recommended" && hostFits(h, plan))) return host.status;
  return pickHost(hosts, plan)?.id === host.id ? "recommended" : host.status;
}

/** Host to pre-select: the default when it fits, else the next one (in list order) that fits. */
export function pickHost(hosts: HostInfo[], plan: string, preferred?: string): HostInfo | null {
  const first = hosts.find((h) => h.id === preferred) ?? hosts.find((h) => h.isDefault) ?? hosts[0];
  if (!first) return null;
  if (hostFits(first, plan)) return first;
  return hosts.find((h) => hostFits(h, plan)) ?? null;
}

let cached: Promise<HostInfo[] | null> | null = null;
/** Systems whose image is missing for now: the server refuses them, so they are not shown. */
const [unavailableSystems, setUnavailableSystems] = createSignal<string[]>([]);
/** The order form can offer extra storage: only once the server accepts it. */
const [storageAtCheckout, setStorageAtCheckout] = createSignal(false);
/** The same for backups. */
const [backupsAtCheckout, setBackupsAtCheckout] = createSignal(false);

export function loadHosts(): Promise<HostInfo[] | null> {
  cached ??= fetch("/api/hosts")
    .then((r) => (r.ok ? r.json() : null))
    .then((p) => {
      if (Array.isArray(p?.unavailableSystems)) setUnavailableSystems(p.unavailableSystems);
      setStorageAtCheckout(p?.storageAtCheckout === true);
      setBackupsAtCheckout(p?.backupsAtCheckout === true);
      return p;
    })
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

/** Whether extra storage can be ordered with the server. */
export function useStorageAtCheckout() {
  void loadHosts();
  return storageAtCheckout;
}

/** Whether backups can be ordered with the server. */
export function useBackupsAtCheckout() {
  void loadHosts();
  return backupsAtCheckout;
}

/** Keeps the systems that can be installed now. */
export function useInstallable() {
  void loadHosts();
  return <T extends { name: string }>(systems: T[]) => systems.filter((system) => !unavailableSystems().includes(system.name));
}
