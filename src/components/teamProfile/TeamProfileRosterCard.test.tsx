import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import i18n from "../../i18n";
import { createPlayer } from "../../test-utils/factories";
import TeamProfileRosterCard from "./TeamProfileRosterCard";

vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});
vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

describe("TeamProfileRosterCard", () => {
  /**
   * Given the manager's own squad, with players at 72% and 30%: tiring and exhausted to the backend
   * When the roster is listed
   * Then each condition bar is filled in its band's tone.
   */
  it("fills each player's condition bar in the backend's band", () => {
    render(
      <TeamProfileRosterCard
        roster={[
          createPlayer({ id: "tiring", condition: 72 }),
          createPlayer({ id: "spent", condition: 30 }),
        ]}
        knowledgeOf={() => ({ kind: "own" })}
        isOwnTeam
        locale="en"
        t={i18n.t}
      />,
    );

    const fillOf = (id: string, width: number) =>
      screen.getByTestId(`team-profile-roster-${id}`).querySelector(`[style*="width: ${width}%"]`);
    expect(fillOf("tiring", 72)).toHaveClass("bg-tone-fair-solid");
    expect(fillOf("spent", 30)).toHaveClass("bg-tone-low-solid");
  });

  /** Given a player of 31 to the backend, when the roster is listed, then his row shows 31. */
  it("shows the age the backend sends", () => {
    render(
      <TeamProfileRosterCard
        roster={[createPlayer({ age: 31, date_of_birth: "2008-01-01" })]}
        knowledgeOf={() => ({ kind: "own" })}
        isOwnTeam
        locale="en"
        t={i18n.t}
      />,
    );

    expect(screen.getByRole("cell", { name: "31" })).toBeInTheDocument();
  });
});
