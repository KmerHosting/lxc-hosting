// Extra storage ordered with a server: blocks of 30 GB at $1/month each, as the storage added later.
// Only for the plans of the catalog, never part of a discount. An order without it sends nothing.
export const STORAGE_BLOCK_GB = 30;
export const MAX_STORAGE_BLOCKS = 10;
const STORAGE_BLOCK_PRICE = 1;

/** What the blocks cost over a period. */
export const storagePrice = (blocks: number, months = 1) => blocks * STORAGE_BLOCK_PRICE * months;

/** The price of the plan with its storage, rounded to cents. */
export const withStorage = (planAmount: number, blocks: number, months = 1) => Math.round((planAmount + storagePrice(blocks, months)) * 100) / 100;

/** The number of blocks of a link, or undefined for none; null when it cannot be one. */
export function storageBlocks(value: unknown): number | undefined | null {
  if (value === undefined || value === 0 || value === "0") return undefined;
  const blocks = typeof value === "number" || (typeof value === "string" && value.trim()) ? Number(value) : NaN;
  return Number.isInteger(blocks) && blocks > 0 && blocks <= MAX_STORAGE_BLOCKS ? blocks : null;
}

/** The field for POST /api/orders. */
export const storageField = (blocks: number): { storageBlocks?: number } => (blocks > 0 ? { storageBlocks: blocks } : {});
