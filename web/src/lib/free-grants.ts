import { createSignal } from "solid-js";

// Free LXC offers waiting on the signed-in account (GET /api/promo).
export type FreeGrant = {
  planCode: string;
  freeMonths: number;
  claimDeadline: string;
  campaignTitle: string;
};

/** null while loading or when the offers could not be read. */
export function freeGrants() {
  const [grants, setGrants] = createSignal<FreeGrant[] | null>(null);
  fetch("/api/promo")
    .then((response) => (response.ok ? response.json() : null))
    .then((payload) => {
      if (Array.isArray(payload?.freeGrants)) setGrants(payload.freeGrants);
    })
    .catch(() => undefined);
  return grants;
}
