import type { GamePlayerData } from "../store/gameStore";

/** Stored wages and wage budgets are already weekly euros. */
export function weeklyWageAmount(amount: number): number {
  return Math.max(0, Math.floor(amount));
}

function clampPercent(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }

  return Math.max(0, Math.min(100, value));
}

export function getPlayerWeeklyWageCommitment(
  player: GamePlayerData,
  teamId: string,
): number | null {
  const activeLoan = player.active_loan;
  if (!activeLoan && player.team_id !== teamId) return 0;
  if (activeLoan && activeLoan.loan_team_id !== teamId && activeLoan.parent_team_id !== teamId) {
    return 0;
  }
  if (player.wage == null) return null;
  const weeklyWage = Math.max(0, player.wage);
  if (!activeLoan) return weeklyWage;

  const loanTeamContributionPct = clampPercent(activeLoan.wage_contribution_pct);
  const loanTeamShare = Math.floor((weeklyWage * loanTeamContributionPct) / 100);

  if (activeLoan.loan_team_id === teamId) {
    return loanTeamShare;
  }

  return weeklyWage - loanTeamShare;
}

/** A runway of this many weeks or fewer reads in weeks; a longer one reads in years and months. */
const RUNWAY_IN_WEEKS_UP_TO = 104;
const WEEKS_PER_YEAR = 52;

/**
 * How the cash runway reads: stable when there is no finite runway, a count of weeks up to two years
 * (the unit the backend counts in), and above that whole years and months ("17 yr 9 mo", not "923
 * weeks"). A month is a twelfth of a 52-week year, rounded, and twelve of them carry into the years.
 */
export function runwayLabel(
  t: (key: string, options?: Record<string, string | number>) => string,
  weeks: number | null | undefined,
): string {
  if (weeks === null || weeks === undefined) {
    return t("finances.runwayStable");
  }
  if (weeks <= RUNWAY_IN_WEEKS_UP_TO) {
    return t("finances.runwayWeeks", { count: weeks });
  }

  const wholeYears = Math.floor(weeks / WEEKS_PER_YEAR);
  const months = Math.round(((weeks % WEEKS_PER_YEAR) * 12) / WEEKS_PER_YEAR);
  const carry = months === 12;
  return t("finances.runwayYears", {
    years: wholeYears + (carry ? 1 : 0),
    months: carry ? 0 : months,
  });
}
