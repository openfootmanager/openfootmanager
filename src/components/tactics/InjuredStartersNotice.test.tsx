import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import InjuredStartersNotice from "./InjuredStartersNotice";
import type { InjuredStartersCover } from "./TacticsTab.helpers";
import { i18nReady } from "../../i18n";
import { knownPlayers } from "../../lib/playerKnowledge";
import { makeGameState } from "../../test-utils/tacticsTabFixtures";

describe("InjuredStartersNotice", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  /**
   * Given a manager who kept the lineup shown and was told it is saved
   * When another starter is injured, and the notice goes without the manager pressing its button
   * Then the earlier "Saved" is not said again.
   */
  it("does not repeat an earlier Saved when a later notice goes", async () => {
    const [first, second, third] = knownPlayers(makeGameState().players);
    const handleKeepLineup = vi.fn().mockResolvedValue(true);
    const notice = (injuredCover: InjuredStartersCover | null) => (
      <InjuredStartersNotice state={{ injuredCover, handleKeepLineup }} />
    );
    const { rerender } = render(notice({ injured: [first], replacements: [second] }));
    await userEvent.click(screen.getByRole("button", { name: "Keep this lineup" }));
    rerender(notice(null));
    expect(screen.getByRole("status")).toHaveTextContent("Saved");

    rerender(notice({ injured: [second], replacements: [third] }));
    rerender(notice(null));

    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });
});
