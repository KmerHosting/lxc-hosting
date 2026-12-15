// Customer-facing name of a region. The stored code (e.g. "DE-FRA") stays the identifier used
// by orders, provisioning and the database; only what customers read changes, so existing
// instances and invoices show the new name without touching their records.
const REGION_LABELS: Record<string, string> = {
  "DE-FRA": "EU (Frankfurt)",
};

export function regionLabel(code: string | null | undefined): string {
  const value = String(code ?? "").trim();
  if (!value) return "";
  return REGION_LABELS[value.toUpperCase()] ?? value;
}
