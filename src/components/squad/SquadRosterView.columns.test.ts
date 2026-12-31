import { describe, expect, it } from "vitest";

import i18n, { i18nReady, SUPPORTED_LANGUAGES } from "../../i18n";
import { ATTRIBUTE_GROUPS } from "../../lib/playerAttributes";
import { squadRosterColumns } from "./SquadRosterView.columns";

const attributes = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);

describe("squad roster headers", () => {
  /** Given every attribute, when the table builds its headers, then none duplicates a fixed or chosen name. */
  it.each(SUPPORTED_LANGUAGES.map(({ code }) => code))(
    "gives every roster column a distinct heading in %s",
    async (language) => {
      await i18nReady;
      await i18n.loadLanguages(language);
      const t = i18n.getFixedT(language);
      const columns = squadRosterColumns({
        t,
        language,
        attributes,
        tierOf: () => "A",
        riskLevelOf: () => "stable",
        renderPositions: () => null,
      });

      expect(attributes).toHaveLength(19);
      expect(columns).toHaveLength(9 + attributes.length);
      expect(columns.map(({ key }) => key)).toEqual(expect.arrayContaining(attributes));
      const names = columns.map(({ header }) => header.toLowerCase());
      expect(new Set(names).size).toBe(names.length);
    },
  );
});
