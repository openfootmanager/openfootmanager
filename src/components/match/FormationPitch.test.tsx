import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { FormationPitch } from "./FormationPitch";
import type { EnginePlayerData } from "./types";

vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});

const player = (id: string, name: string, condition: number) =>
  ({ id, name, condition, position: "Forward" }) as unknown as EnginePlayerData;

describe("FormationPitch tired players", () => {
  /**
   * Given players at 45, 39 and 20 condition
   * When the pitch is drawn
   * Then only the two the backend calls exhausted or critical are ringed, each in its band's tone.
   */
  it("rings the players the backend calls exhausted, and no others", () => {
    render(
      <FormationPitch
        formation="4-4-2"
        players={[
          player("a", "Ana Ames", 45),
          player("b", "Bo Birk", 39),
          player("c", "Cyd Cole", 20),
        ]}
      />,
    );

    expect(screen.getByText("AA")).toHaveClass("border-white/30");
    expect(screen.getByText("BB")).toHaveClass("border-tone-low-solid");
    expect(screen.getByText("CC")).toHaveClass("border-tone-bad-solid");
  });
});
