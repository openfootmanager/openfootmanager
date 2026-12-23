import type { PlayerData } from "../../store/gameStore";

/**
 * TEST-ONLY: the state and mock bodies the SquadTab suites share.
 *
 * Each suite keeps its own `vi.mock(...)` lines — vitest hoists them per file — and each factory
 * imports its body from here, so every suite mocks the same hooks against the same state objects.
 * This module must not import the component: a factory that waits on a module which imports the
 * component deadlocks while that component is being evaluated.
 */

// What the backend's contract warning stages read as on a badge, by player id; a test says which
// players are at risk. The hook that asks for them has its own test.
export const riskLevels = {
  current: {} as Record<string, "critical" | "warning" | "stable">,
};

// Whether the backend's position table has arrived; a test says it has not.
export const positionTableState = { arrived: true };
// Whether the backend's familiarity has arrived, and the players it grades (every one built here).
export const familiarityState = {
  arrived: true,
  players: new Map<string, unknown>(),
};

export const squadTabTranslation = (
  key: string,
  fallback?: string | Record<string, unknown>,
): string => {
  if (key === "common.renewContract") return "Renew Contract";
  if (key === "playerProfile.letContractExpire") return "Let Expire";
  if (key === "playerProfile.reopenContractTalks") return "Reopen Talks";
  if (key === "playerProfile.terminateContract") return "Terminate Now";
  if (key === "squad.addToLoanList") return "Add to Loan List";
  if (key === "squad.removeFromLoanList") return "Remove from Loan List";
  if (key === "transfers.loan") return "Loan";
  if (key === "transfers.transfer") return "Transfer";
  if (key === "youthAcademy.delegateToYouthAcademy") return "Delegate to youth academy";
  if (key === "playerProfile.yearsRemaining") return "Years Remaining";
  if (key === "finances.contractRisk") return "Contract Risk";
  if (key === "finances.contractRiskCritical") return "Critical";
  if (key === "finances.contractRiskWarning") return "Warning";
  if (key === "finances.wagePerYear") return "Wage/yr";
  if (key === "finances.perYearSuffix") return "/yr";
  if (key === "finances.contractExpiresOn")
    return `Expires ${String((fallback as Record<string, unknown> | undefined)?.date ?? "")}`;
  if (key === "playerProfile.daysRemaining")
    return `${String((fallback as Record<string, unknown> | undefined)?.count ?? "")} days remaining`;
  if (key === "playerProfile.injuryDaysShort")
    return `${String((fallback as Record<string, unknown> | undefined)?.count ?? "")}d`;
  if (key.startsWith("common.injuries."))
    return String((fallback as Record<string, unknown> | undefined)?.defaultValue ?? key);
  return typeof fallback === "string" ? fallback : key;
};

export const contractRiskLevelsModule = () => ({
  useContractRiskLevels: () => (playerId: string) => riskLevels.current[playerId] ?? "stable",
});

export async function familiarityModule() {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  return cannedFamiliarityModule(
    (playerId) => familiarityState.players.get(playerId) as PlayerData | undefined,
    () => familiarityState.arrived,
  );
}

export async function positionGroupsModule() {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  const { createPositionTable } = await import("../../lib/positionTable");
  const canned = cannedPositionsModule();
  const notArrived = createPositionTable([]);
  return {
    ...canned,
    usePositionTable: () => {
      const arrived = canned.usePositionTable();
      return positionTableState.arrived ? arrived : notArrived;
    },
  };
}

export async function ratingTiersModule() {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
}

/**
 * A faithful stand-in for the backend's `get_players_page` on the squad: it keeps the club's
 * players the search names, as `matches_search` does by name. Position, age and rating are the
 * backend's own rules and are tested there.
 */
export function squadPageFor(
  command: unknown,
  args: unknown,
  players: ReadonlyArray<{ id: string; full_name: string; match_name: string }>,
): { items: { id: string }[]; total: number } | null {
  if (command !== "get_players_page") return null;
  const query = (args as { query: { search: string | null } }).query;
  const needle = query.search?.trim().toLowerCase() ?? "";
  const items = players
    .filter((player) => `${player.full_name} ${player.match_name}`.toLowerCase().includes(needle))
    .map((player) => ({ id: player.id }));
  return { items, total: items.length };
}
