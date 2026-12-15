import { CUSTOM_PLAN_PORTS, isCustomPlan } from "./custom-plans";
import { plans } from "./plans";

/** Extra public ports start here on each host; every SSH port slot owns EXTRA_PORT_SLOT of them. */
export const EXTRA_PORT_BASE = 20000;
export const EXTRA_PORT_SLOT = 30;
export const EXTRA_PORT_LAST = 24999;

export type ExtraPortRange = { start: number; end: number; count: number };

/** Number of extra ports a plan includes. The Free VPS and unknown plans have none. */
export function extraPortCount(planCode: string | null | undefined) {
  if (isCustomPlan(planCode)) return CUSTOM_PLAN_PORTS;
  return plans.find((plan) => plan.code === planCode)?.ports ?? 0;
}

/**
 * The extra ports of a server follow from its SSH port: slot n (SSH port start + n) owns
 * EXTRA_PORT_BASE + n * EXTRA_PORT_SLOT and the next EXTRA_PORT_SLOT - 1 ports. SSH ports are unique
 * per host, so two servers never share a port, and nothing has to be stored.
 */
export function extraPortRange(
  planCode: string | null | undefined,
  sshPort: number | null | undefined,
  sshPortStart: number | null | undefined,
): ExtraPortRange | null {
  const count = extraPortCount(planCode);
  if (count <= 0 || !Number.isInteger(sshPort) || !Number.isInteger(sshPortStart)) return null;
  const slot = Number(sshPort) - Number(sshPortStart);
  if (slot < 0) return null;
  const start = EXTRA_PORT_BASE + slot * EXTRA_PORT_SLOT;
  const end = start + Math.min(count, EXTRA_PORT_SLOT) - 1;
  if (end > EXTRA_PORT_LAST) return null;
  return { start, end, count: end - start + 1 };
}
