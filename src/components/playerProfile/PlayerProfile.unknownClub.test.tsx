import { render, screen } from "@testing-library/react";
import { createInstance } from "i18next";
import { describe, expect, it, vi } from "vitest";

import ru from "../../i18n/locales/ru.json";
import type { ActiveLoanData } from "../../store/gameStore";
import { createPlayer, createTeam } from "../../test-utils/factories";
import { createGameState } from "../../test-utils/staffFixtures";
import { moveSummary } from "./careerParts";
import PlayerProfile from "./PlayerProfile";
import PlayerProfileLoanStatusBanner from "./PlayerProfileLoanStatusBanner";

/**
 * A club the game cannot name, on the player's profile, in Russian: its general "unknown"
 * ("Неизвестно") says that something is not known and is not a word a club can be called.
 */

const translations = createInstance();
await translations.init({
  lng: "ru",
  resources: { ru: { translation: ru } },
  interpolation: { escapeValue: false },
});
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: translations.t.bind(translations), i18n: translations }),
}));
vi.mock("../../hooks/useContractWarningStages", () => ({
  useContractRiskLevels: () => () => "stable",
}));
vi.mock("../../hooks/usePlayerKnowledge", () => ({
  usePlayerKnowledge: () => () => ({ kind: "own" }),
}));
vi.mock("../../hooks/useVisibleWage", () => ({
  useVisibleWage: () => ({ status: "answered", value: { kind: "exact", weekly: 12_000 } }),
}));
vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (command: string) => (command === "get_player_match_history" ? [] : null)),
}));

const t = translations.t.bind(translations);

describe("a club the game cannot name on the player's profile", () => {
  /**
   * Given a player whose club id no club has
   * When his profile opens
   * Then his name card calls the club an unknown club.
   */
  it("calls the player's club an unknown club on his name card", () => {
    const player = createPlayer({ team_id: "gone" });
    render(
      <PlayerProfile
        player={player}
        gameState={{ ...createGameState([]), players: [player] }}
        isOwnClub={false}
      />,
    );

    expect(screen.getByText("Неизвестный клуб")).toBeInTheDocument();
  });

  /**
   * Given a player on loan from a club no longer in the world
   * When the loan banner says where he came from
   * Then the sentence names an unknown club.
   */
  it("calls the lending club an unknown club on the loan banner", () => {
    render(
      <PlayerProfileLoanStatusBanner
        loan={
          {
            parent_team_id: "gone",
            loan_team_id: "team-1",
            start_date: "2026-08-01",
            end_date: "2027-06-30",
            wage_contribution_pct: 50,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
          } as ActiveLoanData
        }
        teams={[createTeam()]}
        managerTeamId="team-1"
        language="ru"
        t={t}
      />,
    );

    expect(screen.getByText("В аренде из Неизвестный клуб")).toBeInTheDocument();
  });

  /**
   * Given a release whose club the career did not record
   * When the career table words it
   * Then the sentence names an unknown club.
   */
  it("calls an unrecorded club an unknown club in the career table", () => {
    const words = moveSummary(
      {
        key: "m-1",
        date: "2026-08-01",
        movement: "released",
        from_club_name: null,
        to_club_name: null,
        fee: null,
        loan_end: null,
      },
      "ru",
      t,
    );

    expect(words).toContain("Отпущен из Неизвестный клуб");
  });

  /**
   * Given a player who retired while he was at no club
   * When the career table words it
   * Then it only says that he retired, because there was no club to name.
   */
  it("names no club for a player who retired without one", () => {
    const words = moveSummary(
      {
        key: "m-1",
        date: "2026-08-01",
        movement: "retired",
        from_club_name: null,
        to_club_name: null,
        fee: null,
        loan_end: null,
      },
      "ru",
      t,
    );

    expect(words).toMatch(/ · Завершил карьеру$/);
  });
});
