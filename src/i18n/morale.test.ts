import { expect, it } from "vitest";
import { LOCALE_FILES, localeValue } from "./i18nTestHelpers";

/** Given the substitution table, when hearing a score, then its name agrees with the column and tooltip. */
it.each(Object.entries(LOCALE_FILES))(
  "uses one morale term for substitutions in %s",
  (_code, locale) => {
    const label = localeValue(locale, "common.morale");
    expect(localeValue(locale, "substitutions.moraleColumn")).toBe(label);
    expect(localeValue(locale, "substitutions.moraleValue")).toContain(label);
  },
);
