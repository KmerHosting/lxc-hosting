import { expect, test } from "bun:test";
import { backupMonthlyPrice } from "../src/lib/backup-price";
import { renewalAmount } from "../src/components/dashboard/renewal-amount";

test("backups cost a fifth of the plan, at least a dollar", () => {
  // The same cases as the server and the database.
  for (const [plan, price] of [[0.99, 1], [1.99, 1], [5, 1], [5.01, 1], [5.99, 1.2], [6.49, 1.3], [12.99, 2.6], [39.99, 8]])
    expect(backupMonthlyPrice(plan!)).toBe(price!);
});

test("the amount shown before a renewal includes backups", () => {
  // The same server as server/tests/server_backups.rs: $10.39 is what is charged there.
  const server = { price: 7.19, billingMonths: 1, storageAddonBlocks: 2 };
  expect(renewalAmount(server)).toBe(9.19);
  expect(renewalAmount({ ...server, backupMonthlyPrice: 1.2 })).toBe(10.39);
  expect(renewalAmount({ ...server, billingMonths: 3, backupMonthlyPrice: 1.2 })).toBe(31.17);
});
