import type { BoardWarning } from "../../store/generated/BoardWarning";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import type { WarningCause } from "../../store/generated/WarningCause";
import { BOARD_CARD_ID } from "../home/boardCardId";
import type { DashboardAlert } from "./dashboardHelpers";

type Translate = (key: string) => string;

/** The alert's words for each warning on record and what concerns the board now (#1512). */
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
 * The board's warning on record as a dashboard alert that names what concerns the board now, which
 * may have moved since its letter. It leads to the board's card on Home when Home has one
 * (`cardOpens`), and is a plain notice when it does not. Null with no warning, or before the
 * standing has answered. The warning and the cause are the backend's.
 */
export function boardWarningAlert(
  standing: Pick<ManagerStanding, "warning" | "warning_cause"> | null,
  cardOpens: boolean,
  t: Translate,
): DashboardAlert | null {
  if (!standing || standing.warning === "none") {
    return null;
  }
  return {
    id: "board_warning",
    text: t(ALERT_KEYS[standing.warning][standing.warning_cause]),
    severity: "warn",
    ...(cardOpens ? { tab: "Home", sectionId: BOARD_CARD_ID } : { tab: null }),
  };
}
