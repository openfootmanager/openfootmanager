import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createRef } from "react";
import { afterAll, beforeAll, beforeEach, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import { NOTHING_VISIBLE } from "../lib/playerKnowledge";
import type { FixtureData, LoanOfferData, TransferOfferData } from "../store/gameStore";
import { createPlayer, createTeam } from "../test-utils/factories";
import { createStaff, setListView } from "../test-utils/staffFixtures";
import DashboardMatchConfirmModal from "./dashboard/DashboardMatchConfirmModal";
import DashboardSearch from "./dashboard/DashboardSearch";
import HomeLatestNewsCard from "./home/HomeLatestNewsCard";
import HomeRecentResultsCard from "./home/HomeRecentResultsCard";
import JobOpportunitiesCard from "./home/JobOpportunitiesCard";
import NextMatchDisplay from "./NextMatchDisplay";
import ScheduleTab from "./schedule/ScheduleTab";
import ScoutingAssignmentsList from "./scouting/ScoutingAssignmentsList";
import ScoutingPlayerSearchCard from "./scouting/ScoutingPlayerSearchCard";
import FreeAgentContractModal from "./transfers/FreeAgentContractModal";
import LoanOfferModal from "./transfers/LoanOfferModal";
import { DealWorkspaceHeader } from "./transfers/PlayerDealWorkspace.layout";
import PlayerOfferHistory from "./transfers/PlayerOfferHistory";
import TransferBidModal from "./transfers/TransferBidModal";
import TransferCounterOfferModal from "./transfers/TransferCounterOfferModal";
import { LoanOfferRecord, TransferOfferRecord } from "./transfers/TransfersPlayerOffers";
import { TransferPlayerRow } from "./transfers/TransfersPlayerRow";
import { createGameState } from "./transfers/TransfersTab.testFixtures";
import type { TransfersTabController } from "./transfers/useTransfersTabController";

/**
 * Every page that names a club by its id, drawn with the game's own Russian texts. Russian, because
 * the English texts are the very words the pages once hard-coded, and because its general "unknown"
 * ("Неизвестно") is not a word a club can be called.
 */

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => null) }));
vi.mock("../services/positionService", () => ({ getPositionGroups: vi.fn(async () => []) }));
vi.mock("../services/scheduleService", () => ({ fetchSchedule: vi.fn(async () => null) }));
vi.mock("../services/jobService", () => ({
  applyForJob: vi.fn(),
  getAvailableJobs: vi.fn(async () => [
    {
      team_id: "team-2",
      team_name: "Buyer FC",
      city: "London",
      reputation: 600,
      last_league_position: 1,
    },
  ]),
}));
vi.mock("../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

const FREE_AGENT = "Свободный агент";
const UNKNOWN_CLUB = "Неизвестный клуб";

/** The id of a club that is in no list the page is given. */
const GONE = "gone";
const teams = [createTeam()];
const strayPlayer = createPlayer({ full_name: "Stray Player", team_id: GONE });

const fixture: FixtureData = {
  competitive: true,
  advancing_team_id: null,
  id: "fixture-1",
  matchday: 1,
  date: "2026-08-10",
  home_team_id: GONE,
  away_team_id: "also-gone",
  competition: "League",
  status: "Scheduled",
  result: null,
};

const transferOffer: TransferOfferData = {
  id: "offer-1",
  from_team_id: GONE,
  fee: 700_000,
  wage_offered: 0,
  last_manager_fee: null,
  negotiation_round: 1,
  suggested_counter_fee: null,
  status: "Rejected",
  date: "2026-08-01",
};

const loanOffer: LoanOfferData = {
  id: "loan-1",
  from_team_id: GONE,
  parent_team_id: "team-1",
  start_date: "2026-09-01",
  end_date: "2027-06-30",
  wage_contribution_pct: 75,
  status: "Rejected",
  date: "2026-08-01",
};

/** The transfer page's controller, with what a row of it reads. */
const transfersState = {
  view: "transfers",
  t: i18n.t,
  i18n,
  gameState: { teams },
  userTeamId: "team-1",
  isScoutingView: false,
  alreadyScoutingIds: new Set<string>(),
  availableScouts: [],
  visibleOf: () => NOTHING_VISIBLE,
} as unknown as TransfersTabController;

let languageBefore: string;

beforeAll(async () => {
  await i18nReady;
  languageBefore = i18n.language;
  await i18n.changeLanguage("ru");
});

afterAll(async () => {
  await i18n.changeLanguage(languageBefore);
});

beforeEach(() => {
  setListView("table");
});

function searchFor(player: ReturnType<typeof createPlayer>) {
  render(
    <DashboardSearch
      players={[player]}
      teams={teams}
      expanded
      onCollapse={vi.fn()}
      inputRef={createRef()}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
    />,
  );
  const field = screen.getByRole("textbox");
  fireEvent.focus(field);
  fireEvent.change(field, { target: { value: player.full_name } });
}

/**
 * Given the game in Russian and a player at no club
 * When the manager finds him in the dashboard's search
 * Then his result says "free agent" in Russian.
 */
it("calls a player without a club a free agent in the game's language in the dashboard search", () => {
  searchFor(createPlayer({ full_name: "Free Man", team_id: null }));

  const result = screen.getByRole("button", { name: /Free Man/ });
  expect(result).toHaveTextContent(FREE_AGENT);
  expect(result).not.toHaveTextContent("Free Agent");
});

interface Page {
  page: string;
  show: () => void | Promise<void>;
  /** How many clubs the page names; one unless it draws both sides of a match. */
  clubs?: number;
}

const PAGES: Page[] = [
  { page: "the dashboard search", show: () => searchFor(strayPlayer) },
  {
    page: "the next match",
    clubs: 2,
    show: () => {
      const game = createGameState();
      game.manager.team_id = GONE;
      game.competitions = [
        { id: "league-1", name: "League", season: 1, fixtures: [fixture], standings: [] },
      ];
      render(<NextMatchDisplay gameState={game} />);
    },
  },
  {
    page: "the match day confirmation",
    clubs: 2,
    show: () => {
      render(
        <DashboardMatchConfirmModal
          matchMode="live"
          modeMeta={{ desc: "", icon: null, label: "" }}
          onCancel={vi.fn()}
          onConfirm={vi.fn()}
          teams={teams}
          todayMatchFixture={fixture}
        />,
      );
    },
  },
  {
    page: "the score under a news headline",
    clubs: 2,
    show: () => {
      render(
        <HomeLatestNewsCard
          articles={[
            {
              id: "news-1",
              headline: "Headline",
              body: "",
              source: "Source",
              date: "2026-08-01",
              category: "MatchReport",
              team_ids: [],
              player_ids: [],
              match_score: {
                home_team_id: GONE,
                away_team_id: "also-gone",
                home_goals: 2,
                away_goals: 1,
              },
              read: false,
            },
          ]}
          teams={teams}
          lang="ru"
        />,
      );
    },
  },
  {
    page: "the recent results",
    show: () => {
      render(
        <HomeRecentResultsCard
          recentResults={[
            {
              fixture: {
                ...fixture,
                status: "Completed",
                result: { home_goals: 2, away_goals: 1, home_scorers: [], away_scorers: [] },
              },
              isHome: true,
              myGoals: 2,
              opponentGoals: 1,
              opponentId: GONE,
              resultCode: "W",
            },
          ]}
          teams={teams}
        />,
      );
    },
  },
  {
    page: "the question before a change of club",
    show: async () => {
      const game = createGameState();
      game.manager.team_id = GONE;
      render(<JobOpportunitiesCard gameState={game} onGameUpdate={vi.fn()} />);
      fireEvent.click(await screen.findByRole("button", { name: i18n.t("jobs.applyButton") }));
    },
  },
  {
    page: "the league table",
    show: () => {
      const game = createGameState();
      const row = { played: 1, won: 1, drawn: 0, lost: 0, goals_for: 2, goals_against: 1 };
      game.competitions = [
        {
          id: "league-1",
          name: "League",
          season: 1,
          fixtures: [],
          standings: [{ team_id: GONE, points: 3, ...row }],
        },
      ];
      render(<ScheduleTab gameState={game} onSelectTeam={vi.fn()} />);
      fireEvent.click(screen.getByRole("button", { name: i18n.t("schedule.standings") }));
    },
  },
  {
    page: "the scouting search",
    show: () => {
      render(
        <ScoutingPlayerSearchCard
          players={[strayPlayer]}
          teams={teams}
          query={{
            search: null,
            position: null,
            positions: [],
            age_min: null,
            age_max: null,
            ovr_min: null,
            ovr_max: null,
            value_min: null,
            value_max: null,
            in_budget: false,
            scope: "scoutable",
            team_id: null,
            status: "all",
            sort_key: "ovr",
            sort_asc: false,
            page: 1,
            page_size: 20,
          }}
          alreadyScoutingIds={new Set<string>()}
          availableScoutCount={1}
          sendingPlayerId={null}
          safePage={0}
          totalPages={1}
          totalPlayers={1}
          pageSize={20}
          onFilterChange={vi.fn()}
          onSendScout={vi.fn()}
          onPreviousPage={vi.fn()}
          onNextPage={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the scouting assignments",
    show: () => {
      render(
        <ScoutingAssignmentsList
          assignments={[
            { id: "a-1", scout_id: "scout-1", player_id: strayPlayer.id, days_remaining: 3 },
          ]}
          scouts={[createStaff({ id: "scout-1", role: "Scout" })]}
          players={[strayPlayer]}
          teams={teams}
        />,
      );
    },
  },
  {
    page: "the contract offer",
    show: () => {
      render(
        <FreeAgentContractModal
          player={strayPlayer}
          teams={teams}
          wage="1000"
          onWageChange={vi.fn()}
          expectedWage={null}
          contractLength="2"
          onContractLengthChange={vi.fn()}
          projection={null}
          feedback={null}
          statusMessage={null}
          statusClassName=""
          submitting={false}
          submitDisabled={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the loan offer",
    show: () => {
      render(
        <LoanOfferModal
          loanTarget={strayPlayer}
          visibleWage={{ kind: "hidden" }}
          teams={teams}
          periodId=""
          periodOptions={[]}
          selectedEndDate="2027-01-01"
          onPeriodChange={vi.fn()}
          wageContributionPct={50}
          onWageContributionChange={vi.fn()}
          buyOptionEnabled={false}
          buyOptionFee=""
          onBuyOptionEnabledChange={vi.fn()}
          onBuyOptionFeeChange={vi.fn()}
          result={null}
          error={null}
          loading={false}
          submitDisabled={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the transfer bid",
    show: () => {
      render(
        <TransferBidModal
          bidTarget={strayPlayer}
          teams={teams}
          bidAmount="1"
          onBidAmountChange={vi.fn()}
          myTeam={teams[0]}
          bidFee={1_000_000}
          bidProjection={null}
          bidFeedback={null}
          activeBidOffer={null}
          hasExistingOffer={false}
          bidResult={null}
          bidLoading={false}
          bidSubmitDisabled={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the counter offer",
    show: () => {
      render(
        <TransferCounterOfferModal
          counterTarget={{
            player: createPlayer(),
            offerId: transferOffer.id,
            fromTeamId: GONE,
            fee: transferOffer.fee,
          }}
          teams={teams}
          counterAmount="800000"
          counterFee={800_000}
          onCounterAmountChange={vi.fn()}
          counterFeedback={null}
          activeCounterOffer={null}
          counterResult={null}
          counterError={null}
          counterLoading={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the deal workspace",
    show: () => {
      render(
        <DealWorkspaceHeader
          player={strayPlayer}
          teams={teams}
          transferWindowSummary=""
          onClose={vi.fn()}
        />,
      );
    },
  },
  {
    page: "the transfer market's table",
    show: () => {
      render(
        <table>
          <tbody>
            <TransferPlayerRow state={transfersState} player={strayPlayer} />
          </tbody>
        </table>,
      );
    },
  },
  {
    page: "a transfer offer in the offers list",
    show: () => {
      render(
        <TransferOfferRecord
          state={transfersState}
          offer={transferOffer}
          player={createPlayer({ team_id: "team-1" })}
        />,
      );
    },
  },
  {
    page: "a loan offer in the offers list",
    show: () => {
      render(
        <LoanOfferRecord
          state={transfersState}
          offer={loanOffer}
          player={createPlayer({ team_id: "team-1" })}
        />,
      );
    },
  },
  {
    page: "a player's offer history",
    show: () => {
      render(
        <PlayerOfferHistory
          player={createPlayer({ team_id: "team-1", transfer_offers: [transferOffer] })}
          userTeamId="team-1"
          teams={teams}
        />,
      );
    },
  },
];

/**
 * Given the game in Russian and a club id that no club has
 * When a page has to name that club
 * Then it says "unknown club" in Russian, as often as it names one, and never in English.
 */
it.each(PAGES)(
  "names a club that cannot be found in the game's language in $page",
  async (page) => {
    await page.show();

    await waitFor(() =>
      expect(document.body.textContent?.split(UNKNOWN_CLUB)).toHaveLength((page.clubs ?? 1) + 1),
    );
    expect(document.body).not.toHaveTextContent("Unknown");
  },
);
