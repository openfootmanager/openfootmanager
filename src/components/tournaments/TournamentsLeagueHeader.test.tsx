import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import TournamentsLeagueHeader from "./TournamentsLeagueHeader";
import type { CompetitionProgress } from "./TournamentsTab.helpers";
import type { LeagueData } from "../../store/gameStore";

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (path: string) => `asset://localhost/${path}`,
}));

vi.mock("@tauri-apps/api/path", () => ({
  appDataDir: vi.fn(async () => "/home/u/.local/share/ofm"),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string>) =>
      key === "tournaments.competitionLogoAlt" ? `${params?.competition} badge` : key,
  }),
}));

const progress = {
  sortedMatchdays: [],
  completedMatchdays: 0,
  totalMatchdays: 0,
  totalGoals: 0,
  completedMatches: 0,
} satisfies CompetitionProgress;

function league(overrides: Partial<LeagueData> = {}): LeagueData {
  return {
    id: "eng-cup",
    name: "English Cup",
    season: 2026,
    fixtures: [],
    standings: [],
    ...overrides,
  } as LeagueData;
}

function renderHeader(overrides: Partial<LeagueData> = {}) {
  return render(
    <TournamentsLeagueHeader
      league={league(overrides)}
      selectedCompetitionId="eng-cup"
      selectableCompetitions={[]}
      onSelectCompetition={() => undefined}
      participantCount={2}
      progress={progress}
      worldCupChampion={null}
    />,
  );
}

describe("TournamentsLeagueHeader", () => {
  /** Given a competition with an authored badge, when the header renders, then the badge is shown with a named image. */
  it("shows an authored competition badge", async () => {
    renderHeader({ logo: "eng-pack/assets/images/cup.png" });

    const badge = await screen.findByRole("img", { name: "English Cup badge" });
    expect(badge).toHaveAttribute(
      "src",
      "asset://localhost//home/u/.local/share/ofm/package-assets/eng-pack/assets/images/cup.png",
    );
  });

  /** Given a generated competition with no badge, when the header renders, then the trophy stands in and nothing claims to be a badge. */
  it("keeps the trophy when the competition has no badge", () => {
    const { container } = renderHeader();

    expect(container.querySelector(".lucide-trophy")).not.toBeNull();
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
  });

  /** Given a badge that fails to load, when the image errors, then the trophy stands in. */
  it("falls back to the trophy when the badge fails to load", async () => {
    const { container } = renderHeader({ logo: "eng-pack/assets/images/broken.png" });

    const badge = await screen.findByRole("img", { name: "English Cup badge" });
    fireEvent.error(badge);

    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(container.querySelector(".lucide-trophy")).not.toBeNull();
  });
});
