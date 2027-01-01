import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { GoalkeeperPicker } from "./GoalkeeperPicker";
import type { EnginePlayerData } from "./types";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && !("defaultValue" in options) ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

const player = (id: string, name: string) =>
  ({
    id,
    name,
    position: "Defender",
    handling: 12,
    reflexes: 21,
    positioning: 43,
  }) as EnginePlayerData;

/**
 * Given a player chosen for the empty goal by keyboard, with the focus on the button that confirms
 * When the engine refuses him, once and then again
 * Then the focus is on the chosen player each time, not lost with the button that was disabled.
 */
it("gives the focus back to the chosen player after a refusal", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  render(
    <GoalkeeperPicker
      players={[player("d1", "Stopper"), player("d2", "Sweeper")]}
      numberOf={() => undefined}
      onConfirm={() => Promise.reject("be.error.liveMatch.playerNotOnPitch")}
      onBack={() => undefined}
    />,
  );
  const sweeper = screen.getByRole("radio", { name: /Sweeper/ });
  fireEvent.click(sweeper);

  for (let attempt = 0; attempt < 2; attempt += 1) {
    const confirm = screen.getByRole("button", { name: /confirmInGoal/ });
    confirm.focus();
    await act(async () => fireEvent.click(confirm));

    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(sweeper).toBeEnabled();
    expect(sweeper).toHaveFocus();
  }
});
