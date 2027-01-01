import type { JSX } from "react";
import type { FixtureData } from "../../store/gameStore";
import type { KnockoutStage } from "../../store/generated/KnockoutStage";
import { useTranslation } from "react-i18next";
import ContextMenu from "../ContextMenu";
import { useReportScore } from "../match/MatchReportWindow";
import { Badge } from "../ui";

interface KnockoutRound {
  id: string;
  name: string;
  stage: KnockoutStage | null;
  fixture_ids: string[];
  bye_team_ids?: string[];
  completed: boolean;
}

interface KnockoutBracketProps {
  rounds: KnockoutRound[];
  fixtures: FixtureData[];
  resolveTeamName: (id: string) => string;
  localizedRoundName: (round: KnockoutRound) => string;
  userTeamId?: string | null;
  roundCompleteLabel: string;
  roundInProgressLabel: string;
  byeLabel: string;
  tbdLabel: string;
}

interface MatchSlotProps {
  fixtureId: string;
  fixture: FixtureData | undefined;
  resolveTeamName: (id: string) => string;
  userTeamId?: string | null;
  tbdLabel: string;
}

function TieScore({ goals, penalties }: { goals: number; penalties?: number | null }) {
  return (
    <span className="flex items-center justify-end gap-1 px-2 text-body text-fg">
      {penalties != null && <span className="text-caption text-fg-muted">({penalties})</span>}
      <span className="min-w-5">{goals}</span>
    </span>
  );
}

function MatchSlot({
  fixtureId,
  fixture,
  resolveTeamName,
  userTeamId,
  tbdLabel,
}: MatchSlotProps): JSX.Element {
  const { t } = useTranslation();
  const result = fixture?.status === "Completed" ? fixture.result : null;
  const homeId = fixture?.home_team_id ?? "";
  const awayId = fixture?.away_team_id ?? "";
  const homeName = homeId ? resolveTeamName(homeId) : tbdLabel;
  const awayName = awayId ? resolveTeamName(awayId) : tbdLabel;
  const report = useReportScore(
    result ? { fixtureId, homeId, awayId, homeName, awayName, result } : null,
  );
  if (!fixture) {
    return (
      <div
        data-testid={`tournaments-bracket-${fixtureId}`}
        className="rounded-lg border border-dashed border-line p-2 text-caption text-fg-muted text-center italic"
      >
        {tbdLabel}
      </div>
    );
  }

  // The tally is shown for a tie the shootout settled; who advances is the backend's answer.
  const decidedByPenalties =
    !!result &&
    result.home_penalties != null &&
    result.away_penalties != null &&
    result.home_goals === result.away_goals;
  const advancingTeamId = fixture.advancing_team_id ?? null;
  const isHomeWinner = !!result && advancingTeamId === fixture.home_team_id;
  const isAwayWinner = !!result && advancingTeamId === fixture.away_team_id;

  const userInvolved =
    userTeamId && (fixture.home_team_id === userTeamId || fixture.away_team_id === userTeamId);

  const baseRow = "min-w-0 truncate px-2 py-1 text-caption";
  const winner = "font-bold text-fg bg-positive-tint";
  const homeStyle = isHomeWinner ? winner : isAwayWinner ? "text-fg-muted" : "text-fg";
  const awayStyle = isAwayWinner ? winner : isHomeWinner ? "text-fg-muted" : "text-fg";
  const penalties = decidedByPenalties
    ? t("match.cupPenalties", { home: result.home_penalties, away: result.away_penalties })
    : "";

  const slot = (
    <div
      data-testid={`tournaments-bracket-${fixtureId}`}
      className={`flex min-w-0 rounded-lg border overflow-hidden ${userInvolved ? "border-selected" : "border-line"}`}
    >
      <div className="min-w-0 flex-1 divide-y divide-line">
        <div className={`${baseRow} ${homeStyle}`}>
          <span title={homeName}>{homeName}</span>
        </div>
        <div className={`${baseRow} ${awayStyle}`}>
          <span title={awayName}>{awayName}</span>
        </div>
      </div>
      {report && result && (
        <button
          {...report.buttonProps}
          aria-label={`${report.buttonProps["aria-label"]} ${penalties}`.trim()}
          className={`${report.buttonProps.className} grid grid-rows-2`}
        >
          <TieScore
            goals={result.home_goals}
            penalties={decidedByPenalties ? result.home_penalties : null}
          />
          <TieScore
            goals={result.away_goals}
            penalties={decidedByPenalties ? result.away_penalties : null}
          />
        </button>
      )}
    </div>
  );
  return report ? <ContextMenu items={[report.menuItem]}>{slot}</ContextMenu> : slot;
}

export default function KnockoutBracket({
  rounds,
  fixtures,
  resolveTeamName,
  localizedRoundName,
  userTeamId,
  roundCompleteLabel,
  roundInProgressLabel,
  byeLabel,
  tbdLabel,
}: KnockoutBracketProps): JSX.Element | null {
  if (rounds.length === 0) return null;

  const fixtureById = new Map(fixtures.map((f) => [f.id, f]));

  return (
    <div className="min-w-0 rounded-xl border border-line bg-panel">
      <div className="flex flex-wrap">
        {rounds.map((round) => {
          const roundFixtures = round.fixture_ids.map((id) => fixtureById.get(id));
          const byeTeams = round.bye_team_ids ?? [];

          return (
            <div
              key={round.id}
              className="flex min-w-0 grow basis-56 flex-col border-r border-line last:border-r-0"
            >
              {/* Round header */}
              <div className="flex items-center justify-between gap-2 px-3 py-2.5 border-b border-line bg-sunken shrink-0 wrap-anywhere">
                <span className="text-caption font-heading font-bold text-fg-muted">
                  {localizedRoundName(round)}
                </span>
                <Badge variant={round.completed ? "accent" : "neutral"} size="sm">
                  {round.completed ? roundCompleteLabel : roundInProgressLabel}
                </Badge>
              </div>

              <div className="flex flex-1 flex-col justify-around p-3 gap-2">
                {roundFixtures.map((fixture, idx) => (
                  <MatchSlot
                    key={round.fixture_ids[idx]}
                    fixtureId={round.fixture_ids[idx]}
                    fixture={fixture}
                    resolveTeamName={resolveTeamName}
                    userTeamId={userTeamId}
                    tbdLabel={tbdLabel}
                  />
                ))}
                {byeTeams.length > 0 && (
                  <div
                    data-testid={`tournaments-byes-${round.id}`}
                    className="rounded-lg border border-dashed border-line px-2 py-1.5 text-caption text-fg-muted wrap-anywhere"
                  >
                    <span className="font-heading font-semibold text-caption text-fg-muted mr-1.5">
                      {byeLabel}
                    </span>
                    {byeTeams.map((id) => resolveTeamName(id)).join(", ")}
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
