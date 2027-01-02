import { describe, expect, it } from "vitest";

import { foldForSearch } from "./searchText";

const holds = (text: string, typed: string) => foldForSearch(text).includes(foldForSearch(typed));

/** The same scenarios as the backend's rule, `ofm_core/src/slices/search_text.rs`. */
describe("foldForSearch", () => {
  it("ignores accents only when a picker requests it", () => {
    expect(foldForSearch("Türkiye", { ignoreAccents: true })).toBe("turkiye");
    expect(foldForSearch("Türkiye")).toBe("türkiye");
  });

  /**
   * Given text in either case and letters beyond ASCII
   * When it is searched for folded
   * Then it is found whichever case either side was typed in, and accents still count.
   */
  it("ignores case for every letter and keeps accents", () => {
    expect(holds("Julián Álvarez", "ÁLVAREZ")).toBe(true);
    expect(holds("Martin Ødegaard", "ødeg")).toBe(true);
    expect(holds("Иван Петров", "ПЕТР")).toBe(true);
    expect(holds("Julián Álvarez", "alvarez")).toBe(false);
  });

  /**
   * Given Turkish names with a dotted capital İ or a dotless ı
   * When they are searched for with plain Latin letters
   * Then they are found.
   */
  it("reads the Turkish İ and ı as i", () => {
    expect(holds("İlkay Gündoğan", "ilkay")).toBe(true);
    expect(holds("İlkay Gündoğan", "İLKAY")).toBe(true);
    expect(holds("Kılıç", "KILIÇ")).toBe(true);
  });

  /**
   * Given a Greek name in capitals
   * When it is searched for in lowercase, and the reverse
   * Then the final sigma and the ordinary one are one letter.
   */
  it("reads the final sigma as a sigma", () => {
    expect(holds("Γιάννης", "ΓΙΆΝΝΗΣ")).toBe(true);
    expect(holds("ΓΙΆΝΝΗΣ", "γιάννης")).toBe(true);
  });

  /**
   * Given a German name spelled with ß
   * When it is searched for with ss, or the reverse, even from inside what ß folds to
   * Then it is found.
   */
  it("reads ß as ss", () => {
    expect(holds("Strauß", "strauss")).toBe(true);
    expect(holds("Strauss", "STRAUß")).toBe(true);
    expect(holds("ßa", "sa")).toBe(true);
  });
});
