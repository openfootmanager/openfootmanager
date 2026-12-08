import type { GameStateData, StaffData, TeamData } from "../store/gameStore";
import type { RatingTier } from "../services/squadService";
import { useSettingsStore } from "../store/settingsStore";
import { createSeasonContext } from "./factories";

/** TEST-ONLY: the Staff page's fixtures, shared by its suites (`StaffTab*.test.tsx`). */

export function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "Alpha FC",
    short_name: "ALP",
    country: "GB",
    city: "London",
    stadium_name: "Alpha Ground",
    stadium_capacity: 30000,
    finance: 500000,
    manager_id: "manager-1",
    reputation: 50,
    wage_budget: 50000,
    transfer_budget: 250000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-4-2",
    play_style: "Balanced",
    training_focus: "General",
    training_intensity: "Balanced",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: { primary: "#000000", secondary: "#ffffff" },
    starting_xi_ids: [],
    form: [],
    history: [],
    ...overrides,
  };
}

export function createStaff(overrides: Partial<StaffData> = {}): StaffData {
  return {
    id: "staff-1",
    first_name: "Alex",
    last_name: "Coach",
    display_name: "Alex Coach",
    date_of_birth: "1980-01-01",
    nationality: "GB",
    role: "Coach",
    attributes: {
      coaching: 70,
      judgingAbility: 50,
      judgingPotential: 55,
      physiotherapy: 30,
    },
    team_id: "team-1",
    specialization: "Youth",
    wage: 1200,
    contract_end: "2027-06-30",
    ...overrides,
  };
}

export function createGameState(staff: StaffData[]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-10T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [
      createTeam(),
      createTeam({ id: "team-2", name: "Beta FC", short_name: "BET", manager_id: "manager-2" }),
    ],
    players: [],
    staff,
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

/**
 * The backend's staff slice: each row is the member with the rating the game computes for his
 * role (ofm_core's staff_rating), 50 unless a test names one.
 */
export function makeStaffSlice(
  staff: StaffData[],
  overrides: Partial<{
    scouting_assignments: unknown[];
    youth_scouting_assignments: unknown[];
    ratings: Record<string, number>;
    tiers: Record<string, RatingTier>;
    /** The translation key the backend gives for a candidate the club's reputation puts out of reach. */
    refusals: Record<string, string>;
  }> = {},
) {
  const row = (member: StaffData) => ({
    ...member,
    rating: overrides.ratings?.[member.id] ?? 50,
    tier: overrides.tiers?.[member.id] ?? "Rest",
    refusal: overrides.refusals?.[member.id] ?? null,
  });
  return {
    team_staff: staff.filter((s) => s.team_id).map(row),
    available_staff: staff.filter((s) => !s.team_id).map(row),
    scouting_assignments: overrides.scouting_assignments ?? [],
    youth_scouting_assignments: overrides.youth_scouting_assignments ?? [],
  };
}

export function setListView(view: "table" | "cards") {
  useSettingsStore.setState({
    settings: { ...useSettingsStore.getState().settings, list_view: view },
  });
}
