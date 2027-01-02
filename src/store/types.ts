import type { TrainingFocus } from "./generated/TrainingFocus";
import type { TrainingGroup } from "./generated/TrainingGroup";
import type { TrainingIntensity } from "./generated/TrainingIntensity";
import type { TrainingSchedule } from "./generated/TrainingSchedule";
import type { ContractRenewalStateData, PlayerMovementEntry } from "./contractTypes";
import type { EditionStatus } from "./generated/EditionStatus";
import type { KnockoutStage } from "./generated/KnockoutStage";
import type { TableZones } from "./generated/TableZones";

export type {
  ContractSource,
  PlayerMovementEntry,
  ReleaseReason,
} from "./contractTypes";

/** Attribute keys a training focus can improve, by natural position group. */
export interface TrainingFocusAttributesData {
  focus: TrainingFocus;
  outfield: string[];
  goalkeeper: string[];
}

/** One training group as the backend stores it. */
export type TrainingGroupData = TrainingGroup;

export interface TeamColors {
  primary: string;
  secondary: string;
}

export type KitPattern = "Solid" | "Stripes" | "Hoops" | "HalfAndHalf" | "Diagonal";

export interface FacilitiesData {
  training: number;
  medical: number;
  scouting: number;
}

export interface SponsorshipData {
  sponsor_name: string;
  base_value: number;
  remaining_weeks: number;
  bonus_criteria: unknown[];
}

export type TransactionKind =
  | "PrizeMoney"
  | "ContractTermination"
  | "BoardSupport"
  | "CommercialCampaign";

export interface FinancialTransactionData {
  date: string;
  description: string;
  amount: number;
  kind: TransactionKind;
}

export interface TeamSeasonRecord {
  season: number;
  league_position: number;
  played: number;
  won: number;
  drawn: number;
  lost: number;
  goals_for: number;
  goals_against: number;
  /** The league the table was in; blank on a record saved before it was kept. */
  competition_id: string;
}

/** A league title in the world's past, as the backend names it. */
export interface PastChampionData {
  season: number;
  team_id: string;
  record: TeamSeasonRecord;
}

export type PlayerRole =
  // Goalkeeper
  | "Standard"
  | "BallPlayingKeeper"
  | "SweeperKeeper"
  // Center Back
  | "Stopper"
  | "CoverCB"
  | "BallPlayingCB"
  // Full Back / Wing Back
  | "AttackingFB"
  | "DefensiveFB"
  | "InvertedFB"
  | "WingBack"
  // Defensive Midfielder
  | "AnchorMan"
  | "BallWinner"
  | "DeepLyingPlaymaker"
  // Central Midfielder
  | "BoxToBox"
  | "Carrilero"
  | "Mezzala"
  // Attacking Midfielder
  | "AdvancedPlaymaker"
  | "ShadowStriker"
  // Wide
  | "WideForward"
  | "InsideForward"
  | "InvertedWinger"
  // Striker
  | "Poacher"
  | "TargetMan"
  | "DeepLyingForward"
  | "False9"
  | "PressingForward"
  | "CompleteForward";

export type BuildUpStyle = "Short" | "Mixed" | "Long";
export type PitchWidth = "Narrow" | "Normal" | "Wide";
export type Tempo = "Patient" | "Direct";
export type DefensiveLine = "VeryLow" | "Low" | "Medium" | "High";
export type PressingIntensity = "Passive" | "Medium" | "Aggressive";
export type DefensiveShape = "Stretched" | "Normal" | "Compact";
export type MarkingStyle = "Zonal" | "Mixed" | "ManToMan";
export type CounterPressDuration = "None" | "Short" | "Long";
export type BreakSpeed = "Slow" | "Medium" | "Fast";

export interface TacticsPhaseSettings {
  build_up_style: BuildUpStyle;
  width: PitchWidth;
  tempo: Tempo;
  defensive_line: DefensiveLine;
  pressing_intensity: PressingIntensity;
  defensive_shape: DefensiveShape;
  marking_style: MarkingStyle;
  counter_press_duration: CounterPressDuration;
  break_speed: BreakSpeed;
}

export interface TeamMatchRolesData {
  captain: string | null;
  vice_captain: string | null;
  penalty_taker: string | null;
  free_kick_taker: string | null;
  corner_taker: string | null;
}

/** Optional media paths for team branding. resolveLocalMediaPath accepts local paths only. */
export interface TeamMediaData {
  /** Local path to a team logo image; remote URLs and data URIs are ignored. */
  logo?: string;
}

export interface TeamData {
  id: string;
  name: string;
  short_name: string;
  country: string;
  football_nation?: string;
  city: string;
  stadium_name: string;
  stadium_capacity: number;
  finance: number;
  manager_id: string | null;
  reputation: number;
  wage_budget: number;
  transfer_budget: number;
  season_income: number;
  season_expenses: number;
  financial_ledger?: FinancialTransactionData[];
  formation: string;
  play_style: string;
  training_focus: TrainingFocus;
  training_intensity: TrainingIntensity;
  training_schedule: TrainingSchedule;
  /**
   * Optional because a team saved before migration v002 has none. The backend has persisted this
   * since that migration; the frontend type simply never declared it, so every read went through
   * `as any` and TypeScript could not have noticed a rename or a shape change on either side.
   */
  training_groups?: TrainingGroupData[];
  founded_year: number;
  colors: TeamColors;
  kit_pattern?: KitPattern;
  media?: TeamMediaData;
  facilities?: FacilitiesData;
  sponsorship?: SponsorshipData | null;
  starting_xi_ids: string[];
  match_roles?: TeamMatchRolesData;
  player_roles?: Record<string, PlayerRole>;
  tactics_phase?: TacticsPhaseSettings;
  /**
   * A slot's own position where the manager moved it within its line, one per slot of `formation`;
   * empty (or absent, in a save from before it) means every slot is the formation's own.
   */
  slot_positions?: string[];
  form: string[];
  history: TeamSeasonRecord[];
}

export interface PlayerSeasonStats {
  appearances: number;
  goals: number;
  assists: number;
  clean_sheets: number;
  yellow_cards: number;
  red_cards: number;
  avg_rating: number;
  rated_appearances?: number;
  minutes_played: number;
  shots?: number;
  shots_on_target?: number;
  passes_completed?: number;
  passes_attempted?: number;
  tackles_won?: number;
  interceptions?: number;
  fouls_committed?: number;
}

export interface HallOfFameLegendData {
  player_id: string;
  full_name: string;
  nationality: string;
  football_nation: string;
  position: string;
  appearances: number;
  goals: number;
  assists: number;
  titles: number;
  last_club_name: string | null;
  final_season: number | null;
}

export interface CareerEntry {
  season: number;
  team_id: string;
  team_name: string;
  appearances: number;
  goals: number;
  assists: number;
  /** `YYYY-MM-DD`: when the stint began, the stint's end, and the day the season's stats began. Left out when not kept (a save from before they were). Nothing on the screen reads them: the career projection places the rows. */
  from?: string | null;
  until?: string | null;
  season_began_on?: string | null;
  /** How he stood at the season's end, kept for a club he appeared for. Left out when not recorded (a row from before they were kept, a package's, a generated past season). A reader never receives `potential`. */
  ovr?: number | null;
  potential?: number | null;
  /** The minutes and the average match rating at this club that season. */
  minutes?: number | null;
  average_rating?: number | null;
}

export interface PlayerMoraleCoreData {
  manager_trust: number;
  renewal_state?: ContractRenewalStateData | null;
  /** A promise the manager made the player, kept or broken over the matches remaining. */
  pending_promise?: { kind: "PlayingTime"; matches_remaining: number } | null;
  /** The date until which the player won't take another talk. */
  talk_cooldown_until?: string | null;
  /** Sent by the backend; the frontend doesn't read them from the game state. */
  unresolved_issue?: unknown;
  recent_treatment?: unknown;
}

export type PlayerSquadRole = "Senior" | "Youth";

/** Optional media paths for player visuals. resolveLocalMediaPath accepts local paths only. */
export interface PlayerMediaData {
  /** Local path to a player face image; remote URLs and data URIs are ignored. */
  face?: string;
}

/** A step on the backend's one good-to-bad scale; each names a `tone-*` colour token. */
export type RatedTone = "top" | "good" | "fair" | "low" | "bad";

/** The band a player's condition is in, by the backend's one rule (fresh 75+, tiring 40 to 74,
 * exhausted 25 to 39, critical below 25). */
export type ConditionBand = "Fresh" | "Tiring" | "Exhausted" | "Critical";

/** A condition as the backend says to show it: its band, the word for it and its tone. */
export interface ConditionStatus {
  band: ConditionBand;
  label_key: string;
  tone: RatedTone;
}

export interface PlayerData {
  /** Computed by the backend squad projection; never stored in a save. */
  match_day_eligible?: boolean;
  /** Young enough for the youth academy: the backend's rule, from the squad projection. */
  youth_age_eligible?: boolean;
  /** Computed by the backend squad projection; never stored in a save. */
  condition_status?: ConditionStatus;
  birth_country?: string | null;
  fitness?: number;
  id: string;
  match_name: string;
  full_name: string;
  date_of_birth: string;
  /** Whole years on the game's date; null when the date of birth cannot be read. */
  age?: number | null;
  nationality: string;
  football_nation?: string;
  media?: PlayerMediaData;
  position: string;
  natural_position: string;
  alternate_positions: string[];
  footedness?: string;
  weak_foot?: number;
  training_focus: TrainingFocus | null;
  attributes: {
    pace: number;
    stamina: number;
    strength: number;
    agility: number;
    passing: number;
    shooting: number;
    tackling: number;
    dribbling: number;
    defending: number;
    positioning: number;
    vision: number;
    decisions: number;
    composure: number;
    aggression: number;
    teamwork: number;
    leadership: number;
    handling: number;
    reflexes: number;
    aerial: number;
  };
  condition: number;
  morale: number;
  injury: null | { name: string; days_remaining: number };
  team_id: string | null;
  retired: boolean;
  squad_role?: PlayerSquadRole;
  /**
   * When the current contract began. Absent or null means unknown, not expired:
   * a save from before the field existed knows only when the deal ends.
   */
  contract_start?: string | null;
  contract_end: string | null;
  /** The last day a loan of him may end; only the game state carries it. */
  latest_loan_end?: string | null;
  wage: number;
  market_value: number;
  /** The top of the range when the club does not know him; absent or null when exact. */
  market_value_to?: number | null;
  stats: PlayerSeasonStats;
  /** This season's league matches alone; the division's awards rank by it. */
  league_stats_by_competition?: Record<string, PlayerSeasonStats>;
  career: CareerEntry[];
  movement_history?: PlayerMovementEntry[];
  transfer_listed: boolean;
  loan_listed: boolean;
  transfer_offers: TransferOfferData[];
  loan_offers?: LoanOfferData[];
  active_loan?: ActiveLoanData | null;
  traits: string[];
  morale_core?: PlayerMoraleCoreData;
  /** Whether he refuses to talk about a new contract today; only the game state carries it. */
  renewal_talks_blocked?: boolean;
  /** Position-weighted overall rating (1–99). Computed by the backend from the player's natural position. */
  ovr?: number;
  /** Player's potential ceiling (1–99). Set at generation; higher than ovr for young players. */
  potential?: number;
  /** Jersey/squad number (1–99). Null if unassigned. */
  jersey_number?: number | null;
}

/**
 * A player as the game state carries him (`ofm_core::wire::ReaderPlayer`): his rating and attributes
 * only when the club knows him, its own player or one in its division. Anyone else's are null; a
 * scouted player's are in the scout's report. `PlayerData` is the full player, as the club's own
 * squad (`get_squad`) sends him.
 */
export interface GamePlayerData extends Omit<PlayerData, "ovr" | "attributes" | "wage"> {
  /** Only exact pay travels with the game. The wage request supplies any estimate. */
  wage: number | null;
  attributes: PlayerData["attributes"] | null;
  ovr?: number | null;
}

export interface TransferOfferData {
  id: string;
  from_team_id: string;
  fee: number;
  wage_offered: number;
  last_manager_fee: number | null;
  negotiation_round: number;
  suggested_counter_fee: number | null;
  status: "Pending" | "PendingRegistration" | "Accepted" | "Rejected" | "Withdrawn";
  date: string;
  registration_date?: string | null;
  /** Why an agreed transfer was voided at registration; absent for ordinary withdrawn talks. */
  registration_failure_reason?: string | null;
  /**
   * When talks ended, for offers that were rejected or withdrawn. Distinct from `date`, which
   * is when the offer arrived and is rewritten whenever a club re-opens talks.
   */
  closed_on?: string | null;
}

export interface LoanOfferData {
  id: string;
  from_team_id: string;
  parent_team_id: string;
  start_date: string;
  end_date: string;
  wage_contribution_pct: number;
  buy_option_fee?: number | null;
  last_manager_wage_contribution_pct?: number | null;
  last_manager_end_date?: string | null;
  last_manager_buy_option_fee?: number | null;
  negotiation_round?: number;
  suggested_wage_contribution_pct?: number | null;
  suggested_end_date?: string | null;
  suggested_buy_option_fee?: number | null;
  status: "Pending" | "PendingRegistration" | "Accepted" | "Rejected" | "Withdrawn";
  date: string;
  /** See {@link TransferOfferData.closed_on}. */
  closed_on?: string | null;
}

export interface ActiveLoanData {
  parent_team_id: string;
  loan_team_id: string;
  start_date: string;
  end_date: string;
  wage_contribution_pct: number;
  buy_option_fee?: number | null;
  previous_seasons_minutes?: number;
  previous_seasons_appearances?: number;
  loan_start_minutes?: number;
  loan_start_appearances?: number;
  development_reported_minutes?: number;
  development_reported_appearances?: number;
}

export interface StaffData {
  id: string;
  first_name: string;
  last_name: string;
  /** The name to show: the known-as name, or the full name. The backend chooses; never rebuild it. */
  display_name: string;
  date_of_birth: string;
  /** Whole years on the game's date; null when the date of birth cannot be read. */
  age?: number | null;
  nationality: string;
  football_nation?: string;
  birth_country?: string | null;
  known_as?: string | null;
  role: "AssistantManager" | "Coach" | "Scout" | "Physio";
  attributes: {
    coaching: number;
    judgingAbility: number;
    judgingPotential: number;
    physiotherapy: number;
  };
  team_id: string | null;
  specialization: string | null;
  wage: number;
  contract_end: string | null;
}

export interface MessageAction {
  id: string;
  label: string;
  action_type:
    | "Acknowledge"
    | "Dismiss"
    | { NavigateTo: { route: string } }
    | { ChooseOption: { options: MessageActionOption[] } };
  resolved: boolean;
  label_key?: string;
}

export interface MessageActionOption {
  id: string;
  label: string;
  description: string;
  label_key?: string;
  description_key?: string;
}

export interface ScoutReportData {
  player_id: string;
  player_name: string;
  position: string;
  nationality: string;
  dob: string;
  team_name: string | null;
  pace: number | null;
  shooting: number | null;
  passing: number | null;
  dribbling: number | null;
  defending: number | null;
  physical: number | null;
  condition: number | null;
  morale: number | null;
  avg_rating: number | null;
  rating_key: string;
  potential_key: string;
  confidence_key: string;
}

export interface DelegatedRenewalCaseMessageData {
  player_id: string;
  player_name: string;
  status: string;
  agreed_wage?: number | null;
  agreed_years?: number | null;
  note_key?: string;
  note_params?: Record<string, string>;
}

export interface DelegatedRenewalReportMessageData {
  success_count: number;
  failure_count: number;
  stalled_count: number;
  cases: DelegatedRenewalCaseMessageData[];
}

export interface PlayerSelectionOptions {
  openRenewal?: boolean;
  openTermination?: boolean;
}

export interface MessageContext {
  team_id: string | null;
  team_name?: string | null;
  player_id: string | null;
  fixture_id: string | null;
  youth_target_position?: string | null;
  youth_search_region?: string | null;
  youth_search_objective?: string | null;
  youth_prospects?: PlayerData[];
  /** Each prospect's age on the game's date, by id; none for one whose date cannot be read. */
  youth_prospect_ages?: Record<string, number> | null;
  match_result: null | {
    home_team_id: string;
    home_team_name?: string;
    away_team_id: string;
    away_team_name?: string;
    home_goals: number;
    away_goals: number;
  };
  scout_report?: ScoutReportData;
  delegated_renewal_report?: DelegatedRenewalReportMessageData;
}

export interface MessageData {
  id: string;
  subject: string;
  body: string;
  sender: string;
  sender_role: string;
  date: string;
  read: boolean;
  category: string;
  priority: string;
  actions: MessageAction[];
  context: MessageContext;
  subject_key?: string;
  body_key?: string;
  sender_key?: string;
  sender_role_key?: string;
  i18n_params?: Record<string, string>;
}

export interface ManagerCareerStats {
  matches_managed: number;
  wins: number;
  draws: number;
  losses: number;
  trophies: number;
  best_finish: number | null;
}

export interface ManagerCareerEntry {
  team_id: string;
  team_name: string;
  start_date: string;
  end_date: string | null;
  matches: number;
  wins: number;
  draws: number;
  losses: number;
  best_league_position: number | null;
  /** The board's stint this spell is; absent for a spell kept from before stints. Nothing reads it yet. */
  stint_id?: number;
}

export interface ManagerData {
  id: string;
  first_name: string;
  last_name: string;
  /** What they are called when it differs from their name; shown via `display_name`. */
  known_as?: string | null;
  /** The name to show: decided in Rust (known-as, else first and last name). Render as is. */
  display_name: string;
  date_of_birth: string;
  nationality: string;
  football_nation?: string;
  birth_country?: string | null;
  reputation: number;
  satisfaction: number;
  fan_approval: number;
  team_id: string | null;
  warning_stage?: number;
  /** Holding the job until a permanent appointment arrives. */
  interim?: boolean;
  career_stats: ManagerCareerStats;
  career_history: ManagerCareerEntry[];
}

/** Mirrors the backend's `FixtureCompetition` enum. */
export type FixtureCompetition =
  | "League"
  | "Cup"
  | "ContinentalClub"
  | "InternationalClub"
  | "InternationalNation"
  | "Friendly"
  | "FriendlyCup"
  | "PreseasonTournament";

export interface FixtureData {
  id: string;
  competition_id?: string;
  matchday: number;
  date: string;
  home_team_id: string;
  away_team_id: string;
  competition: FixtureCompetition;
  /** Whether the match is played for something: not a friendly, friendly cup or preseason
   *  tournament. Computed by the backend (`Fixture::is_competitive`), never stored. */
  competitive: boolean;
  /** The side a knockout tie sends on once there is a result (goals, then the shootout); null
   *  before one. Computed by the backend (`Fixture::advancing_team_id`), never stored; read it for
   *  knockout fixtures only. */
  advancing_team_id: string | null;
  status: "Scheduled" | "InProgress" | "Completed";
  /** Set when the match was moved off a date the player had already been shown. */
  postponement?: {
    original_date: string;
    reason: "InternationalWindow" | "CupTie" | "ContinentalTie" | "LeagueClash";
  } | null;
  result: null | {
    home_goals: number;
    away_goals: number;
    home_scorers: { player_id: string; minute: number }[];
    away_scorers: { player_id: string; minute: number }[];
    report?: CompactMatchReportData | null;
    /** Shootout score when a knockout tie was decided on penalties. */
    home_penalties?: number | null;
    away_penalties?: number | null;
  };
}

export interface CompactMatchEventData {
  minute: number;
  event_type: string;
  side: "Home" | "Away";
  player_id: string | null;
  secondary_player_id: string | null;
}

export interface CompactTeamMatchStatsData {
  possession_pct: number;
  shots: number;
  shots_on_target: number;
  fouls: number;
  corners: number;
  yellow_cards: number;
  red_cards: number;
}

export interface CompactMatchReportData {
  total_minutes: number;
  home_stats: CompactTeamMatchStatsData;
  away_stats: CompactTeamMatchStatsData;
  events: CompactMatchEventData[];
}

export interface StandingData {
  team_id: string;
  played: number;
  won: number;
  drawn: number;
  lost: number;
  goals_for: number;
  goals_against: number;
  points: number;
}

export interface CompletedTransferData {
  date: string;
  from_team_id: string;
  to_team_id: string;
  player_id: string;
  fee: number;
}

export interface TransferRumourData {
  id: string;
  date: string;
  player_id: string;
  player_name: string;
  team_id: string;
  team_name: string;
}

/** The authored season specification shared by package definitions and runtime calendars. */
export interface CompetitionCalendarData {
  division?: { familyId: string; tier: number; phase: "annual" | "opening" | "closing" } | null;
  windowEnd?: { month: number; day: number } | null;
}

export interface LeagueData {
  /** One-based finishing places on a projected competition. Absent on the legacy mirror. */
  zones?: TableZones;
  /** Every region that has to be followed for this one to be. Absent on the legacy mirror. */
  needed_region_ids?: string[];
  /** Where its current edition stands. Absent on the legacy mirror. */
  edition_status?: EditionStatus;
  season_start_month?: number;
  season_start_day?: number;
  /** Where finishing places lead (a continental cup, promotion); read by the backend only. */
  berths?: unknown[];
  calendar?: {
    definition_id: string;
    edition_basis:
      | { kind: "calendarYear" }
      | { kind: "legacyOrdinal"; season_at_opener: number; opener_year: number }
      | { kind: "unresolved" };
    league_legs: number | null;
    matchday_gap_days: number | null;
    season: CompetitionCalendarData;
  } | null;
  id: string;
  name: string;
  kind?: string;
  scope?: string;
  season: number;
  /** The competition's badge, relative to the asset root; absent in legacy saves. */
  logo?: string | null;
  region_id?: string | null;
  country_id?: string | null;
  required_region_ids?: string[];
  participant_ids?: string[];
  rules?: {
    format: "LeagueTable" | "Knockout" | "GroupAndKnockout";
    counts_in_season_flow: boolean;
    group_size?: number;
    group_best_third_qualifiers?: number;
    group_qualifiers_per_group?: number;
    group_stage_legs?: number;
    group_matchday_gap_days?: number;
    knockout_matches_per_day?: number;
    knockout_round_gap_days?: number;
  };
  fixtures: FixtureData[];
  standings: StandingData[];
  groups?: {
    id: string;
    name: string;
    team_ids: string[];
    standings: StandingData[];
  }[];
  knockout_rounds?: {
    id: string;
    /** The English name it is stored under: shown only when the round has no stage. */
    name: string;
    stage: KnockoutStage | null;
    fixture_ids: string[];
    bye_team_ids?: string[];
    completed: boolean;
  }[];
  transfer_log?: CompletedTransferData[];
  transfer_rumours?: TransferRumourData[];
  priority?: number;
  name_key?: string;
}

export interface WorldCupChampionData {
  year: number;
  nation_code: string;
  nation_name: string;
}

export interface NationalTeamData {
  id: string;
  name: string;
  football_nation: string;
  region_id?: string | null;
  squad_player_ids: string[];
  manager_name?: string | null;
  reputation: number;
  fixtures: FixtureData[];
  name_key?: string | null;
}

export interface WorldRegionData {
  id: string;
  name: string;
  country_codes: string[];
}

export type SeasonPhase = "Preseason" | "InSeason" | "PostSeason";

export type TransferWindowStatus = "Closed" | "Open" | "DeadlineDay";

export interface TransferWindowContextData {
  status: TransferWindowStatus;
  opens_on: string | null;
  closes_on: string | null;
  days_until_opens: number | null;
  days_remaining: number | null;
  /** The day a deal agreed today is registered; null when none can be. */
  deals_register_on?: string | null;
}

export interface SeasonContextData {
  phase: SeasonPhase;
  season_start: string | null;
  season_end: string | null;
  /** The end date of a loan that runs to the end of the season. */
  season_loan_end?: string | null;
  /** Whether that season is over by the new year, as where they play from spring to autumn. */
  season_over_by_new_year: boolean;
  days_until_season_start: number | null;
  transfer_window: TransferWindowContextData;
  /** Whether the rollover to next season is available now. Decided by the
   *  backend, which is also what `advance_to_next_season` enforces. */
  season_complete: boolean;
}

export interface NewsMatchScore {
  home_team_id: string;
  away_team_id: string;
  home_goals: number;
  away_goals: number;
}

export interface NewsArticle {
  id: string;
  headline: string;
  body: string;
  source: string;
  date: string;
  category: string;
  team_ids: string[];
  player_ids: string[];
  match_score: NewsMatchScore | null;
  read: boolean;
  headline_key?: string;
  body_key?: string;
  source_key?: string;
  i18n_params?: Record<string, string>;
  /** The season whose awards it presents; null for any other article. */
  awards_season?: number | null;
}

export interface SeasonAwardEntryData {
  player_id: string;
  player_name: string;
  team_id: string;
  team_name: string;
  value: number;
}

export interface SeasonManagerAwardEntryData {
  manager_id: string;
  manager_name: string;
  team_id: string;
  team_name: string;
  value: number;
  win_rate: number | null;
}

export interface SeasonAwardsData {
  golden_boot: SeasonAwardEntryData[];
  assist_king: SeasonAwardEntryData[];
  player_of_year: SeasonAwardEntryData[];
  clean_sheet_king: SeasonAwardEntryData[];
  most_appearances: SeasonAwardEntryData[];
  young_player: SeasonAwardEntryData[];
  manager_of_season: SeasonManagerAwardEntryData[];
}

export interface BoardObjective {
  id: string;
  description: string;
  target: number;
  objective_type: string;
  met: boolean;
}

export interface ScoutingAssignment {
  id: string;
  scout_id: string;
  player_id: string;
  days_remaining: number;
}

export interface ScoutedPlayer {
  player_id: string;
  scouted_on: string;
  attributes: PlayerData["attributes"];
}

/** The backend's verdict on a report: out of date once the season it was scouted in is over. */
export interface ScoutedPlayerView extends ScoutedPlayer {
  out_of_date: boolean;
}

export interface YouthScoutingAssignment {
  id: string;
  scout_id: string;
  region?: string;
  objective?: string;
  target_position?: string | null;
  days_remaining: number;
}

export interface GameStateData {
  /** Names the career this game was installed as; commands that write on the screen's behalf hand it back. */
  career_token?: number;
  /** How many writes the game has had since it was installed; with `career_token`, it orders snapshots (`gameSnapshot.ts`). */
  revision?: number;
  manager_id?: string;
  /** The seed the day's dice come from. A u64 in Rust: past 2^53 a JS number rounds it, so never compute with it. */
  seed?: number;
  days_since_last_job_offer?: number | null;
  /** Days each club has been without a manager, by club id. */
  vacant_team_days?: Record<string, number>;
  /** Keys of one-off events already announced, so none is announced twice. */
  emitted_events?: string[];
  legacy_tactics_imported?: boolean;
  legacy_world_cup_draw?: boolean;
  /** The first date a completed home fixture is paid a gate for (`YYYY-MM-DD`); null until then. */
  gate_settled_from?: string | null;
  /** The day the last season ended (`YYYY-MM-DD`): a scout's report from before it is out of date.
   *  Null until the career's first season end. */
  last_season_rollover_on?: string | null;
  /** Sent by the backend; the frontend reads these through their own commands. */
  custom_tactics?: unknown[];
  scouted_players?: unknown[];
  clock: {
    current_date: string;
    start_date: string;
  };
  manager: ManagerData;
  managers?: ManagerData[];
  teams: TeamData[];
  players: GamePlayerData[];
  staff: StaffData[];
  messages: MessageData[];
  news: NewsArticle[];
  competitions?: LeagueData[];
  national_teams?: NationalTeamData[];
  world_history?: {
    world_cup_champions?: WorldCupChampionData[];
    national_team_ranking?: { nation_code: string; points: number }[];
    world_cup_hosts?: { year: number; nation_code: string; nation_name: string }[];
    /** Sent by the backend; the frontend reads awards through get_season_awards instead. */
    rivalries?: unknown[];
    season_awards?: unknown[];
    departed_contenders?: unknown[];
    first_played_season?: number | null;
  };
  followed_region_ids?: string[];
  followed_competition_ids?: string[];
  league: LeagueData | null;
  scouting_assignments: ScoutingAssignment[];
  youth_scouting_assignments?: YouthScoutingAssignment[];
  board_objectives: BoardObjective[];
  season_context: SeasonContextData;
  available_staff_market_last_activity_date?: string | null;
  extra_translations?: Record<string, Record<string, unknown>>;
  package_lockfile?: Array<{ id: string; version: string; hash: string }>;
}
