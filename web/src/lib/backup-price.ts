/** Backups of a server for a month: 20% of the plan, at least $1. Same rule as server/src/server_backups.rs. */
export const backupMonthlyPrice = (planPrice: number) => Math.max(1, Math.round(planPrice * 0.2 * 100) / 100);

/** The field for POST /api/orders. An order without backups sends nothing. */
export const backupsField = (on: boolean): { backups?: true } => (on ? { backups: true } : {});
