import { describe, expect, it } from "vitest";
import { insertAt, leastMinutes, needsOauth, placeholder, processed, providerOf, total } from "./logic";
import { en, zh } from "./messages";

describe("texts", () => {
  it("exist in both languages with the same values to fill in", () => {
    const names = (text: string) => [...text.matchAll(/(?<!\{)\{(\w+)\}(?!\})/g)].map((m) => m[1]).sort();
    expect(Object.keys(en).sort()).toEqual(Object.keys(zh).sort());
    for (const key of Object.keys(zh) as (keyof typeof zh)[]) {
      expect(names(en[key]), key).toEqual(names(zh[key]));
      expect(en[key].trim(), key).not.toBe("");
      expect(zh[key].trim(), key).not.toBe("");
    }
  });
});

describe("logic", () => {
  it("counts", () => {
    const c = { pending: 1, sending: 1, sent: 5, failed: 2, unknown: 1, skipped: 1 };
    expect([total(c), processed(c)]).toEqual([11, 9]);
  });
  it("estimates from the pauses between messages", () => {
    expect(leastMinutes(1, 60_000)).toBe(0);
    expect(leastMinutes(61, 1000)).toBe(1);
    expect(leastMinutes(601, 1000)).toBe(10);
  });
  it("inserts placeholders at the cursor", () => {
    expect(insertAt("Hi XX!", 3, 5, placeholder("公司"))).toEqual(["Hi {{公司}}!", 9]);
  });
  it("recognises mail services", () => {
    expect(providerOf("me@QQ.com ")?.id).toBe("qq");
    expect(providerOf("me@example.com")).toBeUndefined();
    expect([needsOauth("a@outlook.com"), needsOauth("a@hotmail.co.uk"), needsOauth("a@outlook.example.com")]).toEqual([true, true, false]);
    expect(needsOauth("a@gmail.com")).toBe(false);
  });
});
