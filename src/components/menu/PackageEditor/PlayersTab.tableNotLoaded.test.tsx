import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { PlayersTab } from "./PlayersTab";
import { emptyPlayer } from "./helpers";

// The backend's position table has not arrived: the stand-in is empty, so `loaded` is false.
vi.mock("../../../hooks/usePositionGroups", async () => {
  const { createPositionTable } = await import("../../../lib/positionTable");
  const table = createPositionTable([]);
  return {
    usePositionGroups: () => () => null,
    usePositionTable: () => table,
    resetPositionGroupsCache: () => {},
  };
});
vi.mock("../../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../../hooks/useAssetDataUrl", () => ({
  useAssetDataUrl: () => null,
  evictAssetDataUrl: vi.fn(),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: string | Record<string, string | number>) =>
      typeof opts === "string" ? opts : key,
    i18n: { language: "en" },
  }),
}));

describe("PlayersTab position filter before the position table loads", () => {
  /**
   * Given a package's players and a position table that has not arrived
   * When the list is read
   * Then the player is listed, and no line chip is offered: a line would match no one.
   */
  it("lists the players and offers no line chips", () => {
    render(
      <PlayersTab
        players={[{ ...emptyPlayer(), id: "cb", name: "Ben", position: "CenterBack" }]}
        onAdd={() => {}}
        onEdit={() => {}}
        onDelete={() => {}}
      />,
    );

    expect(screen.getByRole("button", { name: "transfers.allPositions" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: /common\.positionGroups/ })).toBeNull();
    expect(screen.getByTitle("worldEditor.editPlayer")).toBeInTheDocument();
  });
});
