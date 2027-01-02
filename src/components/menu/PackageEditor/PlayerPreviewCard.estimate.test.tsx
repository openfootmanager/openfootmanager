import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { emptyPlayer } from "./helpers";
import { PlayerPreviewCard } from "./PlayerPreviewCard";

vi.mock("../../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

// A table that differs from the game's: only a card that asks it can put a winger in defence.
vi.mock("../../../hooks/usePositionGroups", async () => {
  const { createPositionTable } = await import("../../../lib/positionTable");
  const table = createPositionTable([
    { position: "LeftWinger", group: "Defender", rank: 20 },
    { position: "RightWinger", group: "Forward", rank: 40 },
  ]);
  return { usePositionTable: () => table };
});

/** Given a position table that puts the left winger in defence and the right winger in attack
 * When a player rated 70 is previewed in each
 * Then the first is estimated to defend at 73 and the second to tackle at 55: the card asks the
 *      table which line a position is in. */
it("estimates attributes by the line the position table gives", () => {
  const player = { ...emptyPlayer(), name: "Player A", overall: 70 };
  const { rerender } = render(
    <PlayerPreviewCard editing={{ ...player, position: "LeftWinger" }} photoDataUrl={null} />,
  );
  expect(screen.getByText("73")).toBeInTheDocument();
  expect(screen.queryByText("55")).not.toBeInTheDocument();

  rerender(
    <PlayerPreviewCard editing={{ ...player, position: "RightWinger" }} photoDataUrl={null} />,
  );
  expect(screen.getByText("55")).toBeInTheDocument();
  expect(screen.queryByText("73")).not.toBeInTheDocument();
});
