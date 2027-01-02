import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizeCompetitionName, type NamedCompetition } from "../../lib/competitionName";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ExpectationBasis } from "../../store/generated/ExpectationBasis";
import { partsToOneDecimal } from "./boardPoints";
import type { NumberWords, Translate } from "./boardWords";

/** The board's one demand of the season, `target` in words, over the league it is for. */
export function TargetLine({
  view,
  target,
  competitions,
}: {
  view: BoardExpectationView;
  target: string;
  competitions: readonly NamedCompetition[] | undefined;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-0.5">
      <p className="text-body font-heading font-bold text-fg">{target}</p>
      <p className="text-caption text-fg-muted">
        {localizeCompetitionName(view.competition_name, competitions, t, view.competition_id)}
      </p>
    </div>
  );
}

interface Reason {
  id: string;
  points: number;
  /** The reason in words, worth `points`. */
  say: (points: number) => string;
}

/**
 * The reasons for the target, each worth points to one decimal that still add up to it. One worth
 * nothing is no reason and is left out, all but the squad's own worth.
 */
function reasonLines(
  basis: ExpectationBasis,
  margin: number,
  words: NumberWords,
  t: Translate,
): { id: string; text: string }[] {
  const reasons: Reason[] = [
    {
      id: "squad",
      points: basis.squad_points,
      say: (points) =>
        t("home.board.whyRank", {
          rank: basis.ovr_rank,
          clubs: basis.clubs,
          points: words.points(points),
        }),
    },
    {
      id: "last_season",
      points: basis.last_season_points,
      say: (points) => t("home.board.whyLastSeason", { points: words.signed(points) }),
    },
    ...basis.ambition.map((contribution) => ({
      id: contribution.factor,
      points: contribution.points,
      say: (points: number) =>
        t("home.board.whyFactor", {
          factor: t(`home.board.factor.${contribution.factor}`),
          points: words.signed(points),
        }),
    })),
    {
      id: "season_limit",
      points: basis.season_limit_points,
      say: (points) => t("home.board.whySeasonLimit", { points: words.signed(points) }),
    },
    {
      id: "margin",
      points: margin,
      say: (points) => t("home.board.whyMargin", { points: words.signed(points) }),
    },
  ];
  const shown = partsToOneDecimal(reasons.map((reason) => reason.points));
  return reasons
    .map(({ id, say }, index) => ({ id, points: shown[index], say }))
    .filter(({ id, points }) => id === "squad" || points !== 0)
    .map(({ id, points, say }) => ({ id, text: say(points) }));
}

/**
 * Why the board asks for this: a disclosure, closed until the player opens it. The parts add up
 * to the points asked; the margin (the target's points less those) closes the list on the target.
 * Nothing when the backend gives none: the board made no forecast, or, before the user takes a job,
 * they don't know the club's squad.
 */
export function BoardReasons({ view, words }: { view: BoardExpectationView; words: NumberWords }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const panelId = useId();
  if (view.basis === null) {
    return null;
  }
  const margin = view.points_floor - view.requested_points;
  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((wasOpen) => !wasOpen)}
        className="flex min-h-6 items-center gap-1 self-start rounded py-1 text-caption font-medium text-fg-muted hover:text-fg focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-sunken"
      >
        <ChevronDown
          aria-hidden="true"
          className={`h-3.5 w-3.5 transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`}
        />
        {t("home.board.why")}
      </button>
      <ul
        id={panelId}
        // biome-ignore lint/a11y/noRedundantRoles: WebKit drops a list's semantics under list-style: none, so the role is restated.
        role="list"
        hidden={!open}
        className="flex flex-col gap-1 text-caption text-fg"
      >
        {reasonLines(view.basis, margin, words, t).map((reason) => (
          <li key={reason.id}>{reason.text}</li>
        ))}
      </ul>
    </div>
  );
}
