import type { FreeVpsCopy } from "@/lxc-free-vps-i18n";
import type { HostsCopy } from "@/lxc-hosts-i18n";

/** The server Free VPS requests go to first (Host173). */
export const FREE_VPS_HOST_ID = "kmerhosting-server-1";

export const FREE_VPS_STEPS = { server: 0, system: 1, app: 2, key: 3, share: 4 } as const;

type Problem = { text: (free: FreeVpsCopy, hosts: HostsCopy) => string; step?: number; invitationEnded?: boolean };

const { server, app, key } = FREE_VPS_STEPS;

/** What the customer reads for each refusal of POST /api/free-vps/requests, and the step that solves it. */
export const FREE_VPS_PROBLEMS: Record<string, Problem> = {
  free_vps_already_used: { text: (_, h) => h.errUsed },
  free_vps_request_pending: { text: (_, h) => h.errPending },
  free_vps_rate_limited: { text: (_, h) => h.errRate },
  free_vps_closed: { text: (_, h) => h.errClosed, invitationEnded: true },
  free_vps_sold_out: { text: (_, h) => h.errClosed },
  host_unavailable: { text: (_, h) => h.errHost, step: server },
  host_full: { text: (_, h) => h.errHost, step: server },
  acceptable_use_required: { text: (_, h) => h.errAcceptUse },
  invitation_required: { text: (f) => f.errInvitationRequired, invitationEnded: true },
  invitation_expired: { text: (f) => f.errInvitationExpired, invitationEnded: true },
  screenshots_required: { text: (f) => f.errShotsRequired },
  screenshot_invalid: { text: (f) => f.errShotInvalid },
  screenshots_identical: { text: (f) => f.errShotsIdentical },
  screenshot_upload_failed: { text: (f) => f.errUpload },
  // The page itself fills in the other fields this code covers.
  invalid_request: { text: (f) => f.errSshKey, step: key },
  app_not_available: { text: (f) => f.errApp, step: app },
  app_domain_required: { text: (f) => f.errAppDomain, step: app },
  app_domain_not_ready: { text: (f) => f.errAppDomain, step: app },
};

/** One key on one line, as the server accepts it. An empty field is fine: a password is made instead. */
export const validSshKey = (value: string) => value.trim().length <= 2000 && !/[\r\n]/.test(value.trim());

const GENERIC: Problem = { text: (_, h) => h.errGeneric };

/** `status` 0 means that nobody answered. */
export function freeVpsProblem(code: string, status: number): Problem {
  if (Object.hasOwn(FREE_VPS_PROBLEMS, code)) return FREE_VPS_PROBLEMS[code];
  // No answer, or a web server that refused the size of the upload.
  return status === 0 || status === 413 ? FREE_VPS_PROBLEMS.screenshot_upload_failed : GENERIC;
}
