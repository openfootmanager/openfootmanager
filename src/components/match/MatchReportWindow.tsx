import { createContext, type ReactNode, useCallback, useContext, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { fetchMatchReport } from "../../services/scheduleService";
import MatchDetailsDialog, { type MatchDetailsProps, type MatchScore } from "./MatchDetailsDialog";
import { INSET_FOCUS_RING } from "../ui/focusRing";

interface PlayedMatch extends MatchScore {
  fixtureId: string;
}

interface ReportListProps extends Pick<MatchDetailsProps, "teams" | "players" | "scorerNames"> {
  careerToken: number;
  competitionId: string;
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
  report: MatchDetailsProps["report"];
}

function ReportList({ careerToken, competitionId, children, ...names }: ReportListProps) {
  const [selected, setSelected] = useState<Selection | null>(null);
  const open = useCallback(
    (match: PlayedMatch) => {
      // Two opens of the same score are different requests, even when the ids are identical.
      const pending: Selection = { match, report: "loading" };
      setSelected(pending);
      const finish = (report: Selection["report"]) => {
        setSelected((current) => (current === pending ? { match, report } : current));
      };
      void fetchMatchReport(careerToken, competitionId, match.fixtureId).then(finish, () =>
        finish("failed"),
      );
    },
    [careerToken, competitionId],
  );

  return (
    <OpenReport.Provider value={open}>
      {children}
      {selected && (
        <MatchDetailsDialog
          key={selected.match.fixtureId}
          match={selected.match}
          {...names}
          report={selected.report}
          onClose={() => setSelected(null)}
          onRetry={() => open(selected.match)}
        />
      )}
    </OpenReport.Provider>
  );
}
