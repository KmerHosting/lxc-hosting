// Plans built for one customer in the admin console (dash repo, lxc_custom_offers). Each one is an
// inactive yts_plans row with its own size and price; the public catalogue never lists them.
export const CUSTOM_PLAN_CODE = /^custom-[0-9a-f]{8}$/;

/** Extra public ports of a custom plan: a full port slot. */
export const CUSTOM_PLAN_PORTS = 30;

export function isCustomPlan(planCode: string | null | undefined) {
  return CUSTOM_PLAN_CODE.test(planCode || "");
}
