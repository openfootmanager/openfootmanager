import { createContext, type ReactNode, useContext, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { fetchMatchReport } from "../../services/scheduleService";
import type { CompactMatchReportData, GameStateData } from "../../store/types";
import MatchDetailsDialog, { type MatchScore } from "./MatchDetailsDialog";
import { INSET_FOCUS_RING } from "../ui/focusRing";

interface PlayedMatch extends MatchScore {
  fixtureId: string;
}

interface ReportListProps {
  careerToken: number;
  competitionId: string;
  teams: GameStateData["teams"];
  players: GameStateData["players"];
  children: ReactNode;
}

const OpenReport = createContext<((match: PlayedMatch) => void) | null>(null);

export function useReportScore(match: PlayedMatch | null) {
  const { t } = useTranslation();
  const open = useContext(OpenReport);
  const button = useRef<HTMLButtonElement>(null);
  if (!match) return null;

  const { result, homeName, awayName } = match;
  const score = `${result.home_goals} - ${result.away_goals}`;
  const label = t("match.matchDetails");
  return {
    score,
    buttonProps: {
      ref: button,
      type: "button" as const,
      "aria-label": `${label}: ${homeName} ${score} ${awayName}`,
      "aria-haspopup": "dialog" as const,
      className: `shrink-0 rounded font-heading font-bold tabular-nums underline underline-offset-2 hover:bg-hover ${INSET_FOCUS_RING}`,
      onClick: () => {
        button.current?.focus();
        open?.(match);
      },
    },
    menuItem: {
      label,
      // The menu first restores its own trigger. The dialog must remember the score instead.
      onClick: () => queueMicrotask(() => button.current?.click()),
    },
  };
}

export default function MatchReportWindow(props: ReportListProps) {
  // Both fixture and competition ids can be reused by a new career.
  return <ReportList key={JSON.stringify([props.careerToken, props.competitionId])} {...props} />;
}

interface Selection {
  match: PlayedMatch;
  report: CompactMatchReportData | null | "loading" | "failed";
}

function ReportList({ careerToken, competitionId, teams, players, children }: ReportListProps) {
  const [selected, setSelected] = useState<Selection | null>(null);
  const open = (match: PlayedMatch) => {
    // Two opens of the same score are different requests, even when the ids are identical.
    const pending: Selection = { match, report: "loading" };
    setSelected(pending);
    const finish = (report: Selection["report"]) => {
      setSelected((current) => (current === pending ? { match, report } : current));
    };
    void fetchMatchReport(careerToken, competitionId, match.fixtureId).then(finish, () =>
      finish("failed"),
    );
  };

  return (
    <OpenReport.Provider value={open}>
      {children}
      {selected && (
        <MatchDetailsDialog
          key={selected.match.fixtureId}
          match={selected.match}
          teams={teams}
          players={players}
          report={selected.report}
          onClose={() => setSelected(null)}
          onRetry={() => open(selected.match)}
        />
      )}
    </OpenReport.Provider>
  );
}
