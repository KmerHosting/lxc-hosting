import { describe, expect, test } from "bun:test";
import { checkoutPath, parseCheckoutSearch, searchObject, stringifySearch } from "../src/lib/deploy-search";
import { storageBlocks, storageField, withStorage } from "../src/lib/order-storage";

describe("extra storage in the order form", () => {
  test("an order without it sends and links exactly what it did before", () => {
    expect(storageField(0)).toEqual({});
    expect(JSON.stringify({ plan: "t2g", ...storageField(0) })).toBe('{"plan":"t2g"}');
    const search = parseCheckoutSearch(searchObject("?plan=t2g&months=3"));
    expect(search.storage).toBeUndefined();
    expect(checkoutPath(search)).not.toContain("storage");
    expect(withStorage(10.76, 0, 3)).toBe(10.76);
  });
  test("the choice survives the link, a sign-in and a reload", () => {
    const search = parseCheckoutSearch(searchObject(stringifySearch({ plan: "t2g", storage: 2 })));
    expect(search.storage).toBe(2);
    expect(parseCheckoutSearch(searchObject(checkoutPath(search, true).split("?")[1])).storage).toBe(2);
    expect(storageField(2)).toEqual({ storageBlocks: 2 });
  });
  test("only 1 to 10 whole blocks", () => {
    for (const none of [undefined, 0, "0"]) expect(storageBlocks(none)).toBeUndefined();
    for (const wrong of [-1, 11, 1.5, "two", "", null, true]) expect(storageBlocks(wrong)).toBeNull();
    expect(() => parseCheckoutSearch({ storage: 11 })).toThrow("Invalid storage");
  });
  test("the storage is added for every month, after the discount", () => {
    expect(withStorage(5.38, 2, 3)).toBe(11.38);
    expect(withStorage(10.76, 2, 3)).toBe(16.76);
    expect(withStorage(1.99, 1)).toBe(2.99);
  });
});
