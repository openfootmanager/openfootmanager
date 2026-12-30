import { create } from "zustand";
import type { GameStateData, MessageData } from "./types";
import type { SessionState, UserCompetitionSummary, StandingRow } from "../services/sessionService";
import { isMessageVisible, isNewsArticleVisible } from "../utils/newsVisibility";
import { isSnapshotNotOlder } from "./gameSnapshot";

type FootballIdentityCarrier = {
  nationality: string;
  football_nation?: string | null;
};

function normalizeNationality<T extends FootballIdentityCarrier>(entity: T): T {
  const footballNation = entity.football_nation?.trim();
  if (!footballNation || footballNation === entity.nationality) {
    return entity;
  }

  return {
    ...entity,
    nationality: footballNation,
  };
}

function normalizeNationalityList<T extends FootballIdentityCarrier>(entities: T[]): T[] {
  let changed = false;
  const normalized = entities.map((entity) => {
    const next = normalizeNationality(entity);
    changed ||= next !== entity;
    return next;
  });

  return changed ? normalized : entities;
}

function normalizeGameStateNationalities(state: GameStateData): GameStateData {
  const manager = normalizeNationality(state.manager);
  const managers = state.managers ? normalizeNationalityList(state.managers) : state.managers;
  const players = normalizeNationalityList(state.players);
  const staff = normalizeNationalityList(state.staff);

  if (
    manager === state.manager &&
    managers === state.managers &&
    players === state.players &&
    staff === state.staff
  ) {
    return state;
  }

  return {
    ...state,
    manager,
    managers,
    players,
    staff,
  };
}

function deriveSessionState(state: GameStateData): SessionState {
  const teamId = state.manager.team_id;
  const team = teamId ? (state.teams.find((t) => t.id === teamId) ?? null) : null;

  const userComp = teamId
    ? (state.competitions ?? []).find((c) => (c.participant_ids ?? []).includes(teamId))
    : undefined;

  let user_competition: UserCompetitionSummary | null = null;
  if (userComp && teamId) {
    const teamNameMap = new Map(state.teams.map((t) => [t.id, t.name]));
    const standings: StandingRow[] = (userComp.standings ?? []).map((s) => ({
      ...s,
      team_name: teamNameMap.get(s.team_id) ?? "",
    }));
    const allFixtures = userComp.fixtures ?? [];
    const upcoming = allFixtures
      .filter(
        (f) => f.status === "Scheduled" && (f.home_team_id === teamId || f.away_team_id === teamId),
      )
      .sort((a, b) => a.date.localeCompare(b.date))
      .slice(0, 3);
    const recent = allFixtures
      .filter(
        (f) => f.status === "Completed" && (f.home_team_id === teamId || f.away_team_id === teamId),
      )
      .sort((a, b) => b.date.localeCompare(a.date))
      .slice(0, 2);

    user_competition = {
      competition_id: userComp.id,
      competition_name: userComp.name,
      name_key: userComp.name_key ?? null,
      standings,
      upcoming_fixtures: upcoming,
      recent_fixtures: recent,
    };
  }

  return {
    clock: state.clock,
    manager: state.manager,
    team,
    season_context: state.season_context,
    board_objectives: state.board_objectives ?? [],
    scouting_assignments: state.scouting_assignments ?? [],
    youth_scouting_assignments: state.youth_scouting_assignments ?? [],
    active_competition_ids: state.active_competition_ids ?? [],
    unread_news_count: (state.news ?? []).filter(
      (a) => !a.read && isNewsArticleVisible(a.date, state.clock?.current_date),
    ).length,
    unread_messages_count: (state.messages ?? []).filter(
      (m) => !m.read && isMessageVisible(m.date, state.clock?.current_date),
    ).length,
    user_competition,
  };
}

// Re-export all types so existing imports from gameStore keep working
export type {
  TeamMatchRolesData,
  TeamData,
  PlayerMovementEntry,
  PlayerData,
  GamePlayerData,
  TransferOfferData,
  LoanOfferData,
  ActiveLoanData,
  StaffData,
  MessageAction,
  MessageActionOption,
  PlayerSelectionOptions,
  ScoutReportData,
  MessageData,
  ManagerData,
  CompletedTransferData,
  TransferRumourData,
  FixtureData,
  StandingData,
  LeagueData,
  NationalTeamData,
  WorldRegionData,
  SeasonContextData,
  SeasonAwardEntryData,
  SeasonManagerAwardEntryData,
  SeasonAwardsData,
  NewsArticle,
  BoardObjective,
  ScoutedPlayerView,
  ScoutingAssignment,
  YouthScoutingAssignment,
  GameStateData,
} from "./types";

interface GameStore {
  hasActiveGame: boolean;
  /**
   * Counts the careers this window has opened (a game started or a save loaded, from a screen or
   * installed from outside one: a snapshot of another career token) and closed. Calls
   * that act on "the active game" carry no career with them, so anything slow that was asked in
   * one career compares this before it shows its answer in the next.
   */
  careerEpoch: number;
  managerName: string | null;
  gameState: GameStateData | null;
  sessionState: SessionState | null;
  isDirty: boolean;
  showFiredModal: boolean;
  setGameActive: (active: boolean, managerName?: string) => void;
  setGameState: (state: GameStateData) => void;
  setMessages: (messages: MessageData[]) => void;
  setSessionState: (state: SessionState) => void;
  markClean: () => void;
  setShowFiredModal: (show: boolean) => void;
  clearGame: () => void;
}

export const useGameStore = create<GameStore>((set, get) => ({
  hasActiveGame: false,
  careerEpoch: 0,
  managerName: null,
  gameState: null,
  sessionState: null,
  isDirty: false,
  showFiredModal: false,
  setGameActive: (active, managerName) =>
    set((state) => ({
      hasActiveGame: active,
      managerName: managerName || null,
      careerEpoch: active ? state.careerEpoch + 1 : state.careerEpoch,
    })),
  setGameState: (state) => {
    // An older snapshot (a slow refetch resolving after a newer game was shown) is dropped.
    const held = get().gameState;
    if (!isSnapshotNotOlder(held, state)) return;
    const normalized = normalizeGameStateNationalities(state);
    // A snapshot of another career than the one held (the backend hands out a new career token for
    // every game it installs) is a new career, however it got here: a save loaded by the MCP tool
    // reaches this store as a refetch, never through setGameActive. What was asked in the old career
    // must not show its answer in this one.
    const installsAnotherCareer =
      held !== null && (state.career_token ?? 0) !== (held.career_token ?? 0);
    set((current) => ({
      gameState: normalized,
      sessionState: deriveSessionState(normalized),
      isDirty: true,
      careerEpoch: installsAnotherCareer ? current.careerEpoch + 1 : current.careerEpoch,
    }));
  },
  // Lightweight patch for inbox-only mutations that return just the message
  // slice (not the whole game). Patching messages here re-derives sessionState
  // so the sidebar unread badge updates immediately, without round-tripping the
  // entire world on every read/delete.
  setMessages: (messages) => {
    const { gameState } = get();
    if (!gameState) return;
    const next = { ...gameState, messages };
    set({ gameState: next, sessionState: deriveSessionState(next), isDirty: true });
  },
  setSessionState: (state) => set({ sessionState: state }),
  markClean: () => set({ isDirty: false }),
  setShowFiredModal: (show) => set({ showFiredModal: show }),
  clearGame: () =>
    set((state) => ({
      careerEpoch: state.careerEpoch + 1,
      hasActiveGame: false,
      managerName: null,
      gameState: null,
      sessionState: null,
      isDirty: false,
      showFiredModal: false,
    })),
}));
