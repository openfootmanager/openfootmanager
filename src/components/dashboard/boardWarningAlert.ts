import type { BoardWarning } from "../../store/generated/BoardWarning";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import type { WarningCause } from "../../store/generated/WarningCause";
import { BOARD_CARD_ID } from "../home/boardCardId";
import type { DashboardAlert } from "./dashboardHelpers";

type Translate = (key: string) => string;

/** The alert's words for each warning on record and what the board blames (#1512). */
const ALERT_KEYS: Record<Exclude<BoardWarning, "none">, Record<WarningCause, string>> = {
  warned: {
    results: "dashboard.alerts.boardWarningResults",
    finances: "dashboard.alerts.boardWarningFinances",
    both: "dashboard.alerts.boardWarningBoth",
  },
  final_warning: {
    results: "dashboard.alerts.boardFinalWarningResults",
    finances: "dashboard.alerts.boardFinalWarningFinances",
    both: "dashboard.alerts.boardFinalWarningBoth",
  },
};

/**
 * The board's warning on record as a dashboard alert that names what the board blames, as its
 * letter did, and leads to the board's card on Home, which says what it expects. Null with no
 * warning, or before the standing has answered. The warning and the cause are the backend's.
 */
export function boardWarningAlert(
  standing: Pick<ManagerStanding, "warning" | "warning_cause"> | null,
  t: Translate,
): DashboardAlert | null {
  if (!standing || standing.warning === "none") {
    return null;
  }
  return {
    id: "board_warning",
    text: t(ALERT_KEYS[standing.warning][standing.warning_cause]),
    tab: "Home",
    sectionId: BOARD_CARD_ID,
    severity: "warn",
  };
}
