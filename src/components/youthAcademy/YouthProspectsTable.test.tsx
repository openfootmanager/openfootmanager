import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { cannedConditionStatus } from "../../test-utils/conditionBands";
import type { YouthProspect } from "./YouthProspects";
import YouthProspectsTable from "./YouthProspectsTable";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const prospect = (id: string, condition: number) =>
  ({
    id,
    match_name: id,
    full_name: id,
    nationality: "BR",
    position: "Striker",
    natural_position: "Striker",
    date_of_birth: "2009-01-01",
    traits: [],
    ovr: 50,
    condition,
    condition_status: cannedConditionStatus(condition),
  }) as unknown as YouthProspect;

describe("YouthProspectsTable condition", () => {
  /**
   * Given prospects at 72 and 30 with the backend's bands
   * When the table lists them
   * Then each figure takes its band's tone.
   */
  it("paints each prospect's condition in the band the backend sent", () => {
    render(
      <YouthProspectsTable
        players={[prospect("Ana", 72), prospect("Bo", 30)]}
        menuItemsFor={() => []}
      />,
    );

    expect(screen.getByText("72%")).toHaveClass("text-tone-fair");
    expect(screen.getByText("30%")).toHaveClass("text-tone-low");
  });
});
