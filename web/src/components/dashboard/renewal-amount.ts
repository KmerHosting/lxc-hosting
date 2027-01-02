type Renewing = { price: number | string; billingMonths: number; storageAddonBlocks?: number | null; backupMonthlyPrice?: number | null };

/** Same charge as the renewal job: monthly price (managed included) times months, plus storage add-ons and backups. */
export function renewalAmount(instance: Renewing) {
  const months = Math.max(1, Number(instance.billingMonths || 1));
  const monthly = Number(instance.price || 0) + Number(instance.storageAddonBlocks || 0) + Number(instance.backupMonthlyPrice || 0);
  return Math.round(monthly * months * 100) / 100;
}
