import { AlertTriangle, CheckCircle2, Circle } from "lucide-react";
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import type { NamedCompetition } from "../../lib/competitionName";
import type { BoardObjective } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import {
  editionTargetText,
  type NumberWords,
  numberWords,
  type Translate,
} from "../board/boardWords";
import { BoardReasons, TargetLine } from "../board/LeagueTarget";
import { ObjectiveCard, ObjectiveCards } from "../board/ObjectiveCards";
import { Badge, Card, CardBody, CardHeader, ProgressBar } from "../ui";
import { BOARD_CARD_ID, hasBoardCard } from "./boardCardId";

interface HomeBoardCardProps {
  /** The board's target and the user's progress (`get_board_expectation`); null with no mandate. */
  expectation: BoardExpectationView | null;
  /** The board's warning and what it blames (`get_manager_standing`); null until it answers. */
  standing: ManagerStanding | null;
  /** Whether both of those have been answered or have failed, and are not still on their way. */
  settled: boolean;
  /** The season's saved objectives, already translated: an older save's, or a mandate's rows. */
  objectives: BoardObjective[];
  satisfaction: number;
  /** The game's competitions, for the target's league name in the player's language. */
  competitions: readonly NamedCompetition[] | undefined;
}

/**
 * The saved row of a kind among a mandate's: its place and points are one target, met by either,
 * and its wins a milestone, never judged (14 Dec ruling).
 */
function rowOf(objectives: BoardObjective[], type: BoardObjective["objective_type"]) {
  return objectives.find((objective) => objective.objective_type === type);
}

function targetText(view: BoardExpectationView, words: NumberWords, t: Translate): string {
  return view.scope === "matches_left"
    ? t("home.board.targetSinceTakeover", { points: view.points_floor, games: view.games })
    : editionTargetText(view, words, t);
}

function progressText(view: BoardExpectationView, words: NumberWords, t: Translate): string {
  const { place, clubs, points, played, remaining } = view.progress;
  // Before the edition's first match the table is only an order of clubs with no points.
  if (place === null || !view.in_play) {
    return t("home.board.progressNoPlace", { points, played, remaining });
  }
  return t("home.board.progress", { place: words.place(place), clubs, points, played, remaining });
}

/** How far a count is towards what it needs. Plain decoration: the words beside it say the same. */
function TowardsBar({
  count,
  needed,
  variant,
}: {
  count: number;
  needed: number;
  variant: "success" | "danger" | "muted";
}) {
  return <ProgressBar value={needed > 0 ? (count / needed) * 100 : 100} variant={variant} />;
}

/** The colour of the points' bar: the guard's verdict, and none before it has judged a match. */
function courseVariant({ in_play, pace }: BoardExpectationView): "success" | "danger" | "muted" {
  if (!in_play || pace.judged === 0) {
    return "muted";
  }
  return pace.on_course ? "success" : "danger";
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
          line: words.points(view.pace.on_course_from),
          expected: words.points(view.pace.expected),
        })}
      </p>
    </div>
  );
}

/** What the board blames now, while a warning stands; nothing with no warning. */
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
  competitions,
}: {
  view: BoardExpectationView;
  competitions: HomeBoardCardProps["competitions"];
}) {
  const { t, i18n } = useTranslation();
  const words = numberWords(i18n.language, t);
  return (
    <div className="flex flex-col gap-2">
      <TargetLine view={view} target={targetText(view, words, t)} competitions={competitions} />
      <p className="text-body text-fg">{progressText(view, words, t)}</p>
      <TowardsBar
        count={view.progress.points}
        needed={view.points_floor}
        variant={courseVariant(view)}
      />
      <CourseVerdict view={view} words={words} />
      <BoardReasons view={view} words={words} />
    </div>
  );
}

/** Whether the wage budget is kept, said in words with an icon, not by colour alone. */
function WageBudgetLine({ kept }: { kept: boolean }) {
  const { t } = useTranslation();
  const Icon = kept ? CheckCircle2 : AlertTriangle;
  return (
    <p
      className={`flex items-center gap-1.5 text-body font-medium ${kept ? "text-positive" : "text-danger"}`}
    >
      <Icon aria-hidden="true" className="h-4 w-4 shrink-0" />
      {kept ? t("home.board.wageBudgetKept") : t("home.board.wageBudgetOverspent")}
    </p>
  );
}

/**
 * A mandate's wins: a milestone the board would like to see and never judges, so its card says
 * that and has no badge, icon or colour that would make it read as a demand. `won` is null when
 * the board's own view, which counts them, is missing.
 */
function WinsCard({ won, target }: { won: number | null; target: number }) {
  const { t } = useTranslation();
  return (
    <ObjectiveCard title={t("home.board.cards.wins")}>
      {won !== null && (
        <>
          <p className="text-body text-fg">{t("home.board.winsSoFar", { won, target })}</p>
          <TowardsBar count={won} needed={target} variant="muted" />
        </>
      )}
      <p className="text-caption text-fg-muted">{t("home.board.winsMilestone", { target })}</p>
    </ObjectiveCard>
  );
}

/**
 * A mandate's target from its saved rows, for when the board's own view of it is missing: its
 * request failed, or the edition is over while others play on. Only for rows the backend says are
 * the current target's. One target with no status of its own: the rows say a club that met it by
 * its points also met its place, and the backend's count below says whether it is met.
 */
function SavedTarget({ objectives }: { objectives: BoardObjective[] }) {
  const { t, i18n } = useTranslation();
  const words = numberWords(i18n.language, t);
  const place = rowOf(objectives, "LeaguePosition")?.target;
  const points = rowOf(objectives, "LeaguePoints")?.target;
  return (
    <p className="text-body font-heading font-bold text-fg">
      {place === undefined
        ? t("home.board.targetPoints", { points })
        : t("home.board.targetPlace", { place: words.place(place), points })}
    </p>
  );
}

/** An older save's objective: a demand of its own, met or not. */
function DemandCard({ objective }: { objective: BoardObjective }) {
  const { t } = useTranslation();
  const Icon = objective.met ? CheckCircle2 : Circle;
  return (
    <ObjectiveCard
      title={objective.description}
      status={
        <Badge variant={objective.met ? "success" : "neutral"} size="sm" className="shrink-0 gap-1">
          <Icon aria-hidden="true" className="h-3.5 w-3.5 shrink-0" />
          {objective.met ? t("home.met") : t("home.inProgress")}
        </Badge>
      }
    />
  );
}

/** How satisfied the board is, over all its objectives, and what it blames while a warning stands. */
function SatisfactionStrip({
  standing,
  satisfaction,
  countsDemands,
}: {
  standing: ManagerStanding;
  satisfaction: number;
  countsDemands: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1.5">
      <p className="text-body text-fg">
        {countsDemands
          ? t("home.objectivesMet", {
              done: standing.demands.met,
              total: standing.demands.total,
              pct: satisfaction,
            })
          : t("home.board.satisfaction", { pct: satisfaction })}
      </p>
      <ProgressBar value={satisfaction} variant="muted" />
      <WarningCauseLine standing={standing} />
    </div>
  );
}

/**
 * The board's card on Home (#1512): how satisfied the board is and what it blames while a warning
 * stands, then a card for each objective: the league target with where the club stands against it
 * and why the board asks for it, the wage budget, and the wins it hopes for. Every number is the
 * backend's; the cards only word them.
 */
export default function HomeBoardCard({
  expectation,
  standing,
  settled,
  objectives,
  satisfaction,
  competitions,
}: HomeBoardCardProps): JSX.Element | null {
  const { t } = useTranslation();
  if (!hasBoardCard(expectation, objectives)) {
    return null;
  }
  // What the rows stand for is the backend's to say. Objectives set before the mandates are each a
  // demand, listed even beside the next edition's mandate.
  const olderObjectives = standing?.objectives === "demands" ? objectives : [];
  // A mandate's rows are its one target. The board's own view states it; without that they do, but
  // not once the board has moved on to a later target than theirs.
  const showsSavedTarget = expectation === null && standing?.objectives === "current_target";
  const targetUnknown = expectation === null && !showsSavedTarget && olderObjectives.length === 0;
  // The board's own view covers the target it shows; the saved rows are season totals, the matches
  // before a takeover included.
  const savedWins = showsSavedTarget ? (rowOf(objectives, "Wins")?.target ?? 0) : 0;
  const winsHopedFor = expectation?.expected_wins ?? savedWins;
  // The verdict says more than a one-of-one count would, so it stands without one.
  const countsDemands = showsSavedTarget || olderObjectives.length > 0;
  const wageBudgetKept = standing?.demands.wage_budget_kept ?? null;
  return (
    <section
      id={BOARD_CARD_ID}
      tabIndex={-1}
      aria-label={t("home.boardObjectives")}
      className="scroll-mt-6 rounded-xl focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
    >
      <Card>
        <CardHeader>{t("home.boardObjectives")}</CardHeader>
        <CardBody className="flex flex-col gap-4">
          {standing && (
            <SatisfactionStrip
              standing={standing}
              satisfaction={satisfaction}
              countsDemands={countsDemands}
            />
          )}
          <ObjectiveCards>
            {(expectation || showsSavedTarget || (targetUnknown && settled)) && (
              <ObjectiveCard title={t("home.board.cards.league")}>
                {expectation && (
                  <ExpectationSummary view={expectation} competitions={competitions} />
                )}
                {showsSavedTarget && <SavedTarget objectives={objectives} />}
                {targetUnknown && (
                  <p className="text-body text-fg-muted">{t("home.board.targetUnavailable")}</p>
                )}
              </ObjectiveCard>
            )}
            {olderObjectives.map((objective) => (
              <DemandCard key={objective.id} objective={objective} />
            ))}
            {wageBudgetKept !== null && (
              <ObjectiveCard title={t("home.board.cards.wages")}>
                <WageBudgetLine kept={wageBudgetKept} />
              </ObjectiveCard>
            )}
            {olderObjectives.length === 0 && winsHopedFor > 0 && (
              <WinsCard won={expectation?.progress.won ?? null} target={winsHopedFor} />
            )}
          </ObjectiveCards>
        </CardBody>
      </Card>
    </section>
  );
}
