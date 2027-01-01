import { describe, expect, test } from "bun:test";
import { promoRefusal } from "../src/lib/promo-quote";

describe("promo code on the order pages", () => {
  test("a period that is too short says to choose a longer one", () => {
    for (const reason of ["promo_code_yearly_only", "promo_code_period_too_short"]) expect(promoRefusal(reason, "SAVE50", "x")).toContain("SAVE50 does not apply to this period");
  });
  test("an ended or unknown code is named", () => expect(promoRefusal("promo_code_expired", "SAVE50", "x")).toBe("Code SAVE50 has ended."));
  test("a code for another product says so", () => expect(promoRefusal("promo_code_wrong_product", "SAVE50", "x")).toBe("Code SAVE50 is not for this product."));
  test("another refusal keeps the server's text", () => expect(promoRefusal("promo_code_already_used", "SAVE50", "Used")).toBe("Used"));
});
