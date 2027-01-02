import { useState } from "react";
import { localizeCompetitionName } from "../../lib/competitionName";
import { useTranslation } from "react-i18next";
import type { FixtureData, GameStateData } from "../../store/gameStore";
import type { MatchOutcome } from "../../store/generated/MatchOutcome";
import type { CompactMatchReportData } from "../../store/types";
import type { CupRoundSummary, MatchSnapshot, RoundSummary } from "./types";
import CupRoundSection from "./CupRoundSection";
import { makeTeamFallback } from "./helpers";
import MatchDetailsDialog, { matchPlayerName } from "./MatchDetailsDialog";
import { matchKey, type MatchReference, useMatchReports } from "./useMatchReports";
import { TeamLogo } from "../ui";
import { Trophy, TrendingDown, Minus, ChevronRight, ArrowUp, ArrowDown, Flame } from "lucide-react";

interface RoundDigestScreenProps {
  snapshot: MatchSnapshot;
  gameState: GameStateData;
  currentFixture: FixtureData | null;
  /** What the match came to for the user's club, or null when it did not play. */
  userResult: MatchOutcome | null;
  roundSummary: RoundSummary | null;
  cupRoundSummaries?: CupRoundSummary[];
  onPressConference: () => void;
  onFinish: () => void;
}
interface OtherMatchEntry {
  match: MatchReference;
  fixture: FixtureData;
  homeTeamName: string;
  awayTeamName: string;
}

export default function RoundDigestScreen({
  snapshot,
  gameState,
  currentFixture,
  userResult,
  roundSummary,
  cupRoundSummaries = [],
  onPressConference,
  onFinish,
}: RoundDigestScreenProps) {
  const { t } = useTranslation();
  const [selectedMatchKey, setSelectedMatchKey] = useState<string | null>(null);

  const userTeamId = gameState.manager.team_id;
  const getTeamNameById = (teamId: string) =>
    gameState.teams.find((team) => team.id === teamId)?.name || teamId;

  const formatOtherMatchScorers = (fixture: FixtureData) => {
    if (!fixture.result) return null;
    const unknown = t("common.unknown");
    const scorers = [...fixture.result.home_scorers, ...fixture.result.away_scorers]
      .sort((a, b) => a.minute - b.minute)
      .map((s) => `${matchPlayerName(gameState.players, s.player_id, unknown)} ${s.minute}'`);
    return scorers.slice(0, 3).join(" • ") || null;
  };

  const { userPlayedInLeagueRound, cupSummaryHasMatch, leagueRoundEntries, competitionEntries } =
    otherMatches(gameState, currentFixture, roundSummary, cupRoundSummaries, getTeamNameById);
  const otherEntries = [...leagueRoundEntries, ...competitionEntries];
  const otherMatchReports = useMatchReports(
    gameState.career_token ?? 0,
    otherEntries.map(({ match }) => match),
  );

  const selectedOtherFixture = otherEntries.find(
    ({ match }) => matchKey(match) === selectedMatchKey,
  )?.fixture;
  const selectedOtherFixtureReport =
    selectedMatchKey === null ? null : otherMatchReports[selectedMatchKey];

  const leagueName = gameState.league
    ? localizeCompetitionName(gameState.league.name, gameState.competitions, t, gameState.league.id)
    : undefined;
  const matchdayLabel = roundSummary
    ? t("schedule.matchday", { number: roundSummary.matchday })
    : null;
  const headingParts = [matchdayLabel, leagueName].filter(Boolean).join(" — ");

  const renderMatchCards = (entries: OtherMatchEntry[], unavailableKey: string) => (
    <MatchCards
      entries={entries}
      unavailableKey={unavailableKey}
      reports={otherMatchReports}
      formatScorers={formatOtherMatchScorers}
      onOpen={setSelectedMatchKey}
    />
  );

  const leagueSideColumn = roundSummary && (
    <LeagueLeaders roundSummary={roundSummary} userTeamId={userTeamId} />
  );

  return (
    <div className="min-h-screen bg-gray-100 text-gray-900 dark:bg-navy-900 dark:text-white flex flex-col transition-colors duration-300">
      {/* Header */}
      <header className="bg-white dark:bg-navy-800 border-b border-gray-200 dark:border-navy-700 px-6 py-4 transition-colors duration-300">
        <div className="flex items-center justify-between">
          <div>
            {headingParts && (
              <p className="text-xs font-heading uppercase tracking-widest text-gray-500 dark:text-gray-400 mb-0.5">
                {headingParts}
              </p>
            )}
            <h1 className="text-lg font-heading font-bold text-gray-900 dark:text-white">
              {userPlayedInLeagueRound ? t("match.roundSummary") : t("match.otherMatches")}
            </h1>
          </div>
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={onFinish}
              className="px-4 py-2 bg-gray-100 hover:bg-gray-200 dark:bg-navy-700 dark:hover:bg-navy-600 rounded-lg font-heading font-bold uppercase tracking-wider text-sm text-gray-700 dark:text-gray-300 transition-colors"
            >
              {t("match.skip")}
            </button>
            <button
              type="button"
              onClick={onPressConference}
              className="flex items-center gap-2 px-5 py-2 bg-primary-700 hover:bg-primary-800 rounded-lg font-heading font-bold uppercase tracking-wider text-sm text-on-brand shadow-md shadow-primary-700/20 transition-all"
            >
              {t("match.pressConference")}
              <ChevronRight className="w-4 h-4" />
            </button>
          </div>
        </div>
      </header>

      {/* Content */}
      <div className="flex-1 overflow-auto">
        <div className="px-6 py-6 flex flex-col gap-6">
          <DigestResult
            snapshot={snapshot}
            teams={gameState.teams}
            userResult={userResult}
            userStanding={
              userPlayedInLeagueRound
                ? roundSummary?.standings_delta.find((entry) => entry.team_id === userTeamId)
                : undefined
            }
          />

          {/* Main content grid */}
          {(userPlayedInLeagueRound || !cupSummaryHasMatch) && (
            <div className="grid grid-cols-3 gap-6">
              {userPlayedInLeagueRound ? (
                <>
                  {/* The league round the user played in: its other results, with the table beside them */}
                  <div className="flex flex-col gap-3 col-span-2">
                    <h2 className="text-xs font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400">
                      {t("match.otherMatchesToday")}
                    </h2>
                    {renderMatchCards(leagueRoundEntries, "match.roundSummaryUnavailable")}
                  </div>
                  {leagueSideColumn}
                </>
              ) : (
                <div className="flex flex-col gap-3 col-span-3">
                  <h2 className="text-xs font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400">
                    {t("match.otherMatches")}
                  </h2>
                  {renderMatchCards(competitionEntries, "match.otherMatchesUnavailable")}
                </div>
              )}
            </div>
          )}

          {cupRoundSummaries.map((summary) => (
            <CupRoundSection
              key={summary.competition_id}
              summary={summary}
              competitions={gameState.competitions}
            />
          ))}

          {/* The user's match was not in the league round (a cup tie, say) but the league played
              too: the round and the table, beneath the match the user played */}
          {roundSummary && !userPlayedInLeagueRound && (
            <div className="grid grid-cols-3 gap-6">
              <div className="flex flex-col gap-3 col-span-2">
                <h2 className="text-xs font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400">
                  {t("match.elsewhereInYourLeague")}
                </h2>
                {renderMatchCards(leagueRoundEntries, "match.roundSummaryUnavailable")}
              </div>
              {leagueSideColumn}
            </div>
          )}

          {/* Notable Upset */}
          {roundSummary?.notable_upset && (
            <div className="bg-white dark:bg-navy-800 rounded-xl border border-gray-200 dark:border-navy-700 shadow-sm p-4 flex items-center gap-4 transition-colors duration-300">
              <div className="w-8 h-8 rounded-lg bg-orange-100 dark:bg-orange-500/20 flex items-center justify-center shrink-0">
                <Flame className="w-4 h-4 text-orange-500 dark:text-orange-400" />
              </div>
              <div>
                <p className="text-[10px] font-heading font-bold uppercase tracking-widest text-orange-500 dark:text-orange-400 mb-0.5">
                  {t("match.notableUpset")}
                </p>
                <p className="text-sm font-heading font-bold text-gray-800 dark:text-gray-200">
                  {roundSummary.notable_upset.underdog_team_name}{" "}
                  {roundSummary.notable_upset.home_goals} – {roundSummary.notable_upset.away_goals}{" "}
                  {roundSummary.notable_upset.favorite_team_name}
                </p>
              </div>
            </div>
          )}
        </div>
      </div>

      {selectedOtherFixture?.result && selectedOtherFixtureReport && (
        <MatchDetailsDialog
          match={{
            homeId: selectedOtherFixture.home_team_id,
            awayId: selectedOtherFixture.away_team_id,
            homeName: getTeamNameById(selectedOtherFixture.home_team_id),
            awayName: getTeamNameById(selectedOtherFixture.away_team_id),
            result: selectedOtherFixture.result,
          }}
          teams={gameState.teams}
          players={gameState.players}
          report={selectedOtherFixtureReport}
          scorers={formatOtherMatchScorers(selectedOtherFixture) ?? undefined}
          onClose={() => setSelectedMatchKey(null)}
        />
      )}
    </div>
  );
}

function otherMatches(
  gameState: GameStateData,
  currentFixture: FixtureData | null,
  roundSummary: RoundSummary | null,
  cupRoundSummaries: CupRoundSummary[],
  getTeamNameById: (id: string) => string,
) {
  // Two facts, not one flag: whether the league played a round the backend summarised, and
  // whether the user's own match was in it (it is when the summary lists the fixture the user
  // played). A cup tie on a day the league also played is the second without the first.
  const userPlayedInLeagueRound =
    roundSummary?.completed_results.some((r) => r.fixture_id === currentFixture?.id) ?? false;

  const leagueRoundEntries: OtherMatchEntry[] = (roundSummary?.completed_results ?? [])
    .filter((r) => r.fixture_id !== currentFixture?.id)
    .flatMap((r) => {
      const league = gameState.league;
      const fixture = league?.fixtures.find((f) => f.id === r.fixture_id);
      return league && fixture?.result
        ? [
            {
              match: { competitionId: league.id, fixtureId: fixture.id },
              fixture,
              homeTeamName: r.home_team_name,
              awayTeamName: r.away_team_name,
            },
          ]
        : [];
    });

  // The backend's cup summary is the day's list for a cup tie the user played; a panel of this
  // screen's own would repeat it, or call it unavailable.
  const cupSummaryHasMatch = cupRoundSummaries.some((summary) =>
    summary.results.some((r) => r.fixture_id === currentFixture?.id),
  );

  // Otherwise the day's other matches come from the competition that holds this one. The legacy
  // `league` mirror is only the manager's league, so a friendly cup is not in it.
  const matchCompetition =
    gameState.competitions?.find((c) => c.fixtures.some((f) => f.id === currentFixture?.id)) ??
    gameState.league;

  const competitionEntries: OtherMatchEntry[] =
    userPlayedInLeagueRound || cupSummaryHasMatch || !matchCompetition
      ? []
      : matchCompetition.fixtures
          .filter(
            (f) =>
              f.id !== currentFixture?.id &&
              f.status === "Completed" &&
              f.result &&
              f.date === currentFixture?.date &&
              f.competition === currentFixture?.competition,
          )
          .map((f) => ({
            match: { competitionId: matchCompetition.id, fixtureId: f.id },
            fixture: f,
            homeTeamName: getTeamNameById(f.home_team_id),
            awayTeamName: getTeamNameById(f.away_team_id),
          }));

  return { userPlayedInLeagueRound, cupSummaryHasMatch, leagueRoundEntries, competitionEntries };
}

function LeagueLeaders({
  roundSummary,
  userTeamId,
}: {
  roundSummary: RoundSummary;
  userTeamId: GameStateData["manager"]["team_id"];
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-4">
      {/* Standings */}
      <div className="bg-white dark:bg-navy-800 rounded-xl border border-gray-200 dark:border-navy-700 shadow-sm p-4 transition-colors duration-300">
        <h3 className="text-[10px] font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400 mb-3">
          {t("tournaments.leagueTable")}
        </h3>
        <div className="flex flex-col gap-1.5">
          {roundSummary.standings_delta.slice(0, 6).map((entry) => {
            const change = entry.previous_position - entry.current_position;
            const isUserTeam = entry.team_id === userTeamId;
            return (
              <div
                key={entry.team_id}
                className={`flex items-center gap-2 text-xs rounded-md px-2 py-1 ${
                  isUserTeam ? "bg-primary-50 dark:bg-primary-500/10 font-bold" : ""
                }`}
              >
                <span className="w-4 text-right tabular-nums text-gray-500 dark:text-gray-400 font-heading">
                  {entry.current_position}
                </span>
                {change > 0 ? (
                  <ArrowUp className="w-3 h-3 text-positive shrink-0" />
                ) : change < 0 ? (
                  <ArrowDown className="w-3 h-3 text-danger shrink-0" />
                ) : (
                  <span className="w-3 shrink-0" />
                )}
                <span
                  className={`truncate flex-1 ${isUserTeam ? "text-selected" : "text-gray-700 dark:text-gray-300"}`}
                >
                  {entry.team_name}
                </span>
                <span className="font-heading font-bold tabular-nums text-gray-500 dark:text-gray-400">
                  {entry.points}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {/* Top Scorers */}
      {roundSummary.top_scorer_delta.length > 0 && (
        <div className="bg-white dark:bg-navy-800 rounded-xl border border-gray-200 dark:border-navy-700 shadow-sm p-4 transition-colors duration-300">
          <h3 className="text-[10px] font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400 mb-3">
            {t("tournaments.topScorers")}
          </h3>
          <div className="flex flex-col gap-1.5">
            {roundSummary.top_scorer_delta.slice(0, 5).map((entry) => {
              const isUserTeamScorer = entry.team_id === userTeamId;
              return (
                <div key={entry.player_id} className="flex items-center gap-2 text-xs">
                  <span className="w-4 text-right tabular-nums text-gray-500 dark:text-gray-400 font-heading">
                    {entry.current_rank}.
                  </span>
                  <span
                    className={`truncate flex-1 ${isUserTeamScorer ? "font-bold text-selected" : "text-gray-700 dark:text-gray-300"}`}
                  >
                    {entry.player_name}
                  </span>
                  <span className="font-heading font-bold tabular-nums text-accent-400">
                    {entry.current_goals}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

function DigestResult({
  snapshot,
  teams,
  userResult,
  userStanding,
}: Pick<RoundDigestScreenProps, "snapshot" | "userResult"> & {
  teams: GameStateData["teams"];
  userStanding?: RoundSummary["standings_delta"][number];
}) {
  const { t } = useTranslation();
  const homeFullTeam = teams.find((t) => t.id === snapshot.home_team.id);
  const awayFullTeam = teams.find((t) => t.id === snapshot.away_team.id);
  const homeTeamColor = homeFullTeam?.colors?.primary || "#10b981";
  const awayTeamColor = awayFullTeam?.colors?.primary || "#6366f1";

  const shootout = snapshot.penalty_shootout;
  const positionChange = userStanding
    ? userStanding.previous_position - userStanding.current_position
    : 0;

  return (
    <div
      className={`rounded-2xl border p-6 transition-colors duration-300 ${
        userResult === "win"
          ? "bg-linear-to-r from-primary-50 to-white dark:from-primary-900/30 dark:to-navy-800 border-primary-200 dark:border-primary-700/50"
          : userResult === "loss"
            ? "bg-linear-to-r from-red-50 to-white dark:from-red-900/20 dark:to-navy-800 border-red-200 dark:border-red-700/50"
            : "bg-white dark:bg-navy-800 border-gray-200 dark:border-navy-700"
      }`}
    >
      <div className="flex items-center justify-between mb-4">
        <p className="text-xs font-heading uppercase tracking-widest text-gray-500 dark:text-gray-400">
          {t("match.yourResult")}
        </p>
        <div className="flex items-center gap-1.5">
          {userResult === "win" && (
            <div className="inline-flex items-center gap-1.5 px-3 py-1 bg-primary-100 dark:bg-primary-500/20 rounded-full">
              <Trophy className="w-3.5 h-3.5 text-accent-700 dark:text-accent-400" />
              <span className="font-heading font-bold text-xs uppercase tracking-widest text-positive">
                {t("match.victory")}
              </span>
            </div>
          )}
          {userResult === "loss" && (
            <div className="inline-flex items-center gap-1.5 px-3 py-1 bg-red-500/10 rounded-full">
              <TrendingDown className="w-3.5 h-3.5 text-red-400" />
              <span className="font-heading font-bold text-xs uppercase tracking-widest text-red-400">
                {t("match.defeat")}
              </span>
            </div>
          )}
          {userResult === "draw" && (
            <div className="inline-flex items-center gap-1.5 px-3 py-1 bg-gray-200 dark:bg-gray-700/50 rounded-full">
              <Minus className="w-3.5 h-3.5 text-gray-500 dark:text-gray-400" />
              <span className="font-heading font-bold text-xs uppercase tracking-widest text-gray-500 dark:text-gray-400">
                {t("match.draw")}
              </span>
            </div>
          )}
        </div>
      </div>

      <div className="flex items-center justify-center gap-8">
        <div className="flex items-center gap-3">
          <TeamLogo
            team={homeFullTeam ?? makeTeamFallback(snapshot.home_team.name)}
            className="w-12 h-12 rounded-xl flex items-center justify-center font-heading font-bold overflow-hidden"
            imageClassName="h-9 w-9 object-contain drop-shadow"
            style={{
              backgroundColor: `${homeTeamColor}30`,
              borderColor: homeTeamColor,
              borderWidth: 2,
            }}
          />
          <p className="font-heading font-bold text-gray-800 dark:text-gray-200">
            {snapshot.home_team.name}
          </p>
        </div>
        <div className="flex items-center gap-4">
          <span className="text-5xl font-heading font-bold text-gray-900 dark:text-white tabular-nums">
            {snapshot.home_score}
          </span>
          <span className="text-2xl font-heading text-gray-400">–</span>
          <span className="text-5xl font-heading font-bold text-gray-900 dark:text-white tabular-nums">
            {snapshot.away_score}
          </span>
        </div>
        <div className="flex items-center gap-3">
          <p className="font-heading font-bold text-gray-800 dark:text-gray-200">
            {snapshot.away_team.name}
          </p>
          <TeamLogo
            team={awayFullTeam ?? makeTeamFallback(snapshot.away_team.name)}
            className="w-12 h-12 rounded-xl flex items-center justify-center font-heading font-bold overflow-hidden"
            imageClassName="h-9 w-9 object-contain drop-shadow"
            style={{
              backgroundColor: `${awayTeamColor}30`,
              borderColor: awayTeamColor,
              borderWidth: 2,
            }}
          />
        </div>
      </div>

      {shootout && (
        <p className="mt-2 text-center text-body text-fg-muted tabular-nums">
          {t("match.cupPenalties", { home: shootout.home_scored, away: shootout.away_scored })}
        </p>
      )}

      {/* Position context */}
      {userStanding && (
        <div className="mt-4 flex items-center justify-center gap-2">
          {positionChange > 0 ? (
            <ArrowUp className="w-4 h-4 text-positive" />
          ) : positionChange < 0 ? (
            <ArrowDown className="w-4 h-4 text-danger" />
          ) : null}
          <p className="text-sm font-heading font-bold text-gray-600 dark:text-gray-400">
            #{userStanding.current_position} ·{" "}
            <span className="text-accent-400">
              {userStanding.points} {t("match.pts")}
            </span>
          </p>
        </div>
      )}
    </div>
  );
}

function MatchCards({
  entries,
  unavailableKey,
  reports,
  formatScorers,
  onOpen,
}: {
  entries: OtherMatchEntry[];
  unavailableKey: string;
  reports: ReturnType<typeof useMatchReports>;
  formatScorers: (fixture: FixtureData) => string | null;
  onOpen: (key: string) => void;
}) {
  const { t } = useTranslation();
  const formatOtherMatchStats = (report: CompactMatchReportData) => {
    const totalYellow = report.home_stats.yellow_cards + report.away_stats.yellow_cards;
    return [
      `${report.home_stats.possession_pct}-${report.away_stats.possession_pct} ${t("match.possession")}`,
      `${report.home_stats.shots + report.away_stats.shots} ${t("match.shots")}`,
      `${totalYellow} ${t("match.yellowCards")}`,
    ].join(" • ");
  };

  return (
    <>
      {entries.length > 0 ? (
        <div className="grid grid-cols-2 gap-3">
          {entries.map((entry) => {
            const scorerSummary = formatScorers(entry.fixture);
            const key = matchKey(entry.match);
            const report = reports[key]?.report;
            const statSummary = report && formatOtherMatchStats(report);
            return (
              <div
                key={key}
                className="bg-white dark:bg-navy-800 rounded-xl border border-gray-200 dark:border-navy-700 shadow-sm px-4 py-3 transition-colors duration-300"
              >
                <div className="flex items-center justify-between gap-2 mb-1">
                  <span className="font-heading font-bold text-sm text-gray-800 dark:text-gray-200 truncate">
                    {entry.homeTeamName} {entry.fixture.result?.home_goals} –{" "}
                    {entry.fixture.result?.away_goals} {entry.awayTeamName}
                  </span>
                  {report && (
                    <button
                      type="button"
                      onClick={() => onOpen(key)}
                      className="shrink-0 text-[10px] font-heading font-bold uppercase tracking-widest text-accent-400 hover:text-accent-300 transition-colors"
                    >
                      {t("match.viewDetails")}
                    </button>
                  )}
                </div>
                {scorerSummary && (
                  <p className="text-[11px] text-gray-500 dark:text-gray-400">{scorerSummary}</p>
                )}
                {statSummary && (
                  <p className="mt-0.5 text-[10px] uppercase tracking-wider text-gray-400 dark:text-gray-500">
                    {statSummary}
                  </p>
                )}
              </div>
            );
          })}
        </div>
      ) : (
        <p className="text-sm text-gray-500 dark:text-gray-400">{t(unavailableKey)}</p>
      )}
    </>
  );
}
