import { AlertTriangle, CheckCircle2, ChevronDown, Circle } from "lucide-react";
import { type JSX, type ReactNode, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizeCompetitionName, type NamedCompetition } from "../../lib/competitionName";
import { formatOrdinal } from "../../lib/ordinal";
import type { BoardObjective } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ExpectationBasis } from "../../store/generated/ExpectationBasis";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import { Badge, Card, CardBody, CardHeader } from "../ui";
import { BOARD_CARD_ID } from "./boardCardId";

interface HomeBoardCardProps {
  /** The board's target and the user's progress (`get_board_expectation`); null with no mandate. */
  expectation: BoardExpectationView | null;
  /** The board's warning and what it blames (`get_manager_standing`); null until it answers. */
  standing: ManagerStanding | null;
  /** An older save's objectives, already translated. */
  objectives: BoardObjective[];
  satisfaction: number;
  /** The game's competitions, for the target's league name in the player's language. */
  competitions: readonly NamedCompetition[] | undefined;
}

type Translate = ReturnType<typeof useTranslation>["t"];

/**
 * The objective type a mandate sets as a milestone: shown, never judged (14 Dec ruling). A
 * mandate sets no goals row until a goals link is fitted (design §7).
 */
const MILESTONE_TYPE: BoardObjective["objective_type"] = "Wins";

interface NumberWords {
  points: (value: number) => string;
  signed: (value: number) => string;
  place: (value: number) => string;
}

function numberWords(language: string, t: Translate): NumberWords {
  const points = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });
  const signed = new Intl.NumberFormat(language, {
    maximumFractionDigits: 1,
    signDisplay: "exceptZero",
  });
  return {
    points: (value) => points.format(value),
    signed: (value) => signed.format(value),
    place: (value) => formatOrdinal(value, language, t, "place"),
  };
}

function targetText(view: BoardExpectationView, words: NumberWords, t: Translate): string {
  if (view.scope === "matches_left") {
    return t("home.board.targetSinceTakeover", { points: view.points_floor, games: view.games });
  }
  if (view.position_target !== null) {
    return t("home.board.targetPlace", {
      place: words.place(view.position_target),
      points: view.points_floor,
    });
  }
  return t("home.board.targetPoints", { points: view.points_floor });
}

function progressText(view: BoardExpectationView, words: NumberWords, t: Translate): string {
  const { place, clubs, points, played, remaining } = view.progress;
  // Before the edition's first match the table is only an order of clubs with no points.
  if (place === null || !view.in_play) {
    return t("home.board.progressNoPlace", { points, played, remaining });
  }
  return t("home.board.progress", { place: words.place(place), clubs, points, played, remaining });
}

/** The guard's verdict, in words and an icon so colour is never the only signal. */
function CourseVerdict({ view, words }: { view: BoardExpectationView; words: NumberWords }) {
  const { t } = useTranslation();
  if (!view.in_play) {
    return <p className="text-caption text-fg-muted">{t("home.board.notStarted")}</p>;
  }
  if (view.pace.judged === 0) {
    return <p className="text-caption text-fg-muted">{t("home.board.nothingJudged")}</p>;
  }
  const onCourse = view.pace.on_course;
  return (
    <div className="flex flex-col gap-0.5">
      <p
        className={`flex items-center gap-1.5 text-body font-medium ${onCourse ? "text-positive" : "text-danger"}`}
      >
        {onCourse ? (
          <CheckCircle2 aria-hidden="true" className="h-4 w-4 shrink-0" />
        ) : (
          <AlertTriangle aria-hidden="true" className="h-4 w-4 shrink-0" />
        )}
        {onCourse ? t("home.board.onCourse") : t("home.board.offCourse")}
      </p>
      <p className="text-caption text-fg-muted">
        {t("home.board.pace", {
          earned: view.pace.earned,
          judged: view.pace.judged,
          line: words.points(view.pace.line),
          expected: words.points(view.pace.expected),
        })}
      </p>
    </div>
  );
}

/** One reason. Points are shown to one decimal, so a part that rounds to nothing is no reason. */
function Reason({ points, children }: { points: number; children: ReactNode }) {
  return Math.round(points * 10) === 0 ? null : <li>{children}</li>;
}

/**
 * Why the board asks for this: a disclosure, closed until the player opens it. The parts add up
 * to the points asked; `margin` (the target's points less those) closes the list on the target.
 */
function BoardReasons({
  basis,
  margin,
  words,
}: {
  basis: ExpectationBasis;
  margin: number;
  words: NumberWords;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const panelId = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((wasOpen) => !wasOpen)}
        className="flex min-h-6 items-center gap-1 self-start rounded py-1 text-caption font-medium text-fg-muted hover:text-fg focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel"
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
        <li>
          {t("home.board.whyRank", {
            rank: basis.ovr_rank,
            clubs: basis.clubs,
            points: words.points(basis.squad_points),
          })}
        </li>
        <Reason points={basis.last_season_points}>
          {t("home.board.whyLastSeason", { points: words.signed(basis.last_season_points) })}
        </Reason>
        {basis.ambition.map((contribution) => (
          <Reason key={contribution.factor} points={contribution.points}>
            {t("home.board.whyFactor", {
              factor: t(`home.board.factor.${contribution.factor}`),
              points: words.signed(contribution.points),
            })}
          </Reason>
        ))}
        <Reason points={basis.season_limit_points}>
          {t("home.board.whySeasonLimit", { points: words.signed(basis.season_limit_points) })}
        </Reason>
        <Reason points={margin}>
          {t("home.board.whyMargin", { points: words.signed(margin) })}
        </Reason>
      </ul>
    </div>
  );
}

/** What the board blames while a warning stands, as its letter did; nothing with no warning. */
function WarningCauseLine({ standing }: { standing: ManagerStanding | null }) {
  const { t } = useTranslation();
  if (standing === null || standing.warning === "none") {
    return null;
  }
  return (
    <p className="text-caption font-medium text-warning">
      {t(`home.board.blames.${standing.warning_cause}`)}
    </p>
  );
}

function ExpectationSummary({
  view,
  standing,
  competitions,
}: {
  view: BoardExpectationView;
  standing: ManagerStanding | null;
  competitions: HomeBoardCardProps["competitions"];
}) {
  const { t, i18n } = useTranslation();
  const words = numberWords(i18n.language, t);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-col gap-0.5">
        <p className="text-body font-heading font-bold text-fg">{targetText(view, words, t)}</p>
        <p className="text-caption text-fg-muted">
          {localizeCompetitionName(view.competition_name, competitions, t, view.competition_id)}
        </p>
      </div>
      <p className="text-body text-fg">{progressText(view, words, t)}</p>
      <CourseVerdict view={view} words={words} />
      <WarningCauseLine standing={standing} />
      {view.basis && (
        <BoardReasons
          basis={view.basis}
          margin={view.points_floor - view.requested_points}
          words={words}
        />
      )}
    </div>
  );
}

/** The wage budget beside the count and outside it, said in words with an icon, not by colour. */
function WageBudgetLine({ kept }: { kept: boolean }) {
  const { t } = useTranslation();
  const Icon = kept ? CheckCircle2 : AlertTriangle;
  return (
    <p
      className={`flex items-center gap-1.5 text-caption font-medium ${kept ? "text-positive" : "text-danger"}`}
    >
      <Icon aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
      {kept ? t("home.board.wageBudgetKept") : t("home.board.wageBudgetOverspent")}
    </p>
  );
}

/**
 * A mandate's wins: a milestone the board would like to see and never judges, so a muted note
 * that says so, with no badge or icon that would make it read as a demand.
 */
function Milestones({ milestones }: { milestones: BoardObjective[] }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1">
      {milestones.map((milestone) => (
        <p key={milestone.id} className="text-caption text-fg-muted">
          {t("home.board.winsMilestone", { target: milestone.target })}
        </p>
      ))}
    </div>
  );
}

function ObjectiveRows({ objectives }: { objectives: BoardObjective[] }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-2.5">
      {objectives.map((objective) => (
        <div key={objective.id} className="flex items-center gap-3">
          {objective.met ? (
            <CheckCircle2 aria-hidden="true" className="h-4 w-4 shrink-0 text-positive" />
          ) : (
            <Circle aria-hidden="true" className="h-4 w-4 shrink-0 text-fg-subtle" />
          )}
          <span className={`text-body ${objective.met ? "text-positive line-through" : "text-fg"}`}>
            {objective.description}
          </span>
          <Badge variant={objective.met ? "success" : "neutral"} size="sm" className="ml-auto">
            {objective.met ? t("home.met") : t("home.inProgress")}
          </Badge>
        </div>
      ))}
    </div>
  );
}

/**
 * The board's card on Home (#1512): what the board expects of the season, where the club stands
 * against it, whether the board counts the manager on course, what it blames while a warning
 * stands, and why it asks for this. Every number is the backend's; the card only words them.
 */
export default function HomeBoardCard({
  expectation,
  standing,
  objectives,
  satisfaction,
  competitions,
}: HomeBoardCardProps): JSX.Element | null {
  const { t } = useTranslation();
  if (!expectation && objectives.length === 0) {
    return null;
  }
  // The backend counts a mandate season's target alone and reports the wage budget apart; on
  // older objectives it is one of the demands, and stays a row like the others.
  const wageBudgetKept = standing?.demands.wage_budget_kept ?? null;
  const mandateSeason = wageBudgetKept !== null;
  // A mandate's place and points rows are its one target, which the summary already states;
  // drawn again they would read as two more demands, and a one-of-one count says less than the
  // verdict, so the board's satisfaction stands alone. Its wins are a milestone, not judged.
  const summarised = mandateSeason && expectation !== null;
  // Until the standing answers, whether the rows repeat the target is not known, so none is drawn.
  const awaitingStanding = expectation !== null && standing === null;
  const targetRows =
    summarised || awaitingStanding
      ? []
      : objectives.filter(
          (objective) => !mandateSeason || objective.objective_type !== "FinancialStability",
        );
  const milestones = summarised
    ? objectives.filter((objective) => objective.objective_type === MILESTONE_TYPE)
    : [];
  return (
    <section
      id={BOARD_CARD_ID}
      tabIndex={-1}
      aria-label={t("home.boardObjectives")}
      className="scroll-mt-6 rounded-xl focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
    >
      <Card>
        <CardHeader>{t("home.boardObjectives")}</CardHeader>
        <CardBody>
          <div className="flex flex-col gap-3">
            {expectation ? (
              <ExpectationSummary
                view={expectation}
                standing={standing}
                competitions={competitions}
              />
            ) : (
              <WarningCauseLine standing={standing} />
            )}
            {targetRows.length > 0 && <ObjectiveRows objectives={targetRows} />}
            {milestones.length > 0 && <Milestones milestones={milestones} />}
          </div>
          {standing && (
            <div className="mt-3 flex flex-col gap-1.5 border-t border-line pt-2">
              <p className="text-caption text-fg-subtle">
                {summarised
                  ? t("home.board.satisfaction", { pct: satisfaction })
                  : t("home.objectivesMet", {
                      done: standing.demands.met,
                      total: standing.demands.total,
                      pct: satisfaction,
                    })}
              </p>
              {wageBudgetKept !== null && <WageBudgetLine kept={wageBudgetKept} />}
            </div>
          )}
        </CardBody>
      </Card>
    </section>
  );
}
