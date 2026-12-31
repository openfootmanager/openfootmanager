import { renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import i18n, { i18nReady, SUPPORTED_LANGUAGES } from "../../i18n";
import { ATTRIBUTE_GROUPS } from "../../lib/playerAttributes";
import { useSquadRosterColumns } from "./SquadRosterView.columns";

const attributes = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);

function columnContext(language: string) {
  return {
    t: i18n.getFixedT(language),
    language,
    attributes,
    tierOf: () => "A" as const,
    riskLevelOf: () => "stable" as const,
    renderPositions: () => null,
  };
}

describe("squad roster headers", () => {
  /** Given every attribute, when the table builds its headers, then none duplicates a fixed or chosen name. */
  it.each(SUPPORTED_LANGUAGES.map(({ code }) => code))(
    "gives every roster column a distinct heading in %s",
    async (language) => {
      await i18nReady;
      await i18n.loadLanguages(language);
      const { result } = renderHook(() => useSquadRosterColumns(columnContext(language)));
      const columns = result.current;

      expect(attributes).toHaveLength(19);
      expect(columns).toHaveLength(9 + attributes.length);
      expect(columns.map(({ key }) => key)).toEqual(expect.arrayContaining(attributes));
      const names = columns.map(({ header }) => header.toLowerCase());
      expect(new Set(names).size).toBe(names.length);
    },
  );

  /** Given a translated roster, when the chosen columns change, then each name is looked up once. */
  it("reuses translated headings as the selection changes", async () => {
    await i18nReady;
    const context = columnContext("en");
    const translate = vi.spyOn(context, "t");
    const { rerender, result } = renderHook(useSquadRosterColumns, { initialProps: context });
    rerender({ ...context, attributes: [] });
    rerender({ ...context, attributes: ["pace"] });

    expect(result.current.find(({ key }) => key === "pace")?.headerLabel).toBe("Pace");
    const keys = translate.mock.calls.map(([key]) => key);
    for (const attribute of attributes) {
      expect(keys.filter((key) => key === `common.attributes.${attribute}`)).toHaveLength(1);
    }
    expect(keys.filter((key) => key === "squad.pos")).toHaveLength(1);
  });

  /** Given English headers, when the language changes, then both names follow the new language. */
  it("refreshes full and abbreviated headings on a language change", async () => {
    await i18nReady;
    await i18n.loadLanguages("it");
    const { result, rerender } = renderHook(useSquadRosterColumns, {
      initialProps: columnContext("en"),
    });
    const teamwork = () => result.current.find(({ key }) => key === "teamwork");
    expect(teamwork()).toMatchObject({ header: "Tea", headerLabel: "Teamwork" });

    rerender(columnContext("it"));

    expect(teamwork()).toMatchObject({ header: "Squ", headerLabel: "Gioco di squadra" });
  });
});
