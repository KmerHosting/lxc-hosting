// How far ahead a renewal may be warned about. Same rule as the renewal emails of the customer
// Dashboard (KmerHosting/dash#954): the first stage cannot be longer than the billing period allows,
// so a server bought for one month never warns about its renewal a month ahead.
export const RENEWAL_DAY_MS = 24 * 60 * 60 * 1000;

/** Days before the renewal date from which a server warns: 7 for a monthly server, 30 for 3 months or more. */
export function renewalWarningDays(billingMonths: number | null | undefined) {
  return Number(billingMonths || 1) >= 3 ? 30 : 7;
}
