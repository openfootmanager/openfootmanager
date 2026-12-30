import type { GameStateData } from "../../store/gameStore";
import { Card, CardHeader, CardBody, ProgressBar, CountryFlag } from "../ui";
import { ManagerCareerChart } from "./ManagerCareerChart";
import { formatDate } from "../../lib/helpers";
import { useTranslation } from "react-i18next";
import { countryName } from "../../lib/countries";
import ContextMenu from "../ContextMenu";
import { buildViewTeamMenuItem } from "../playerActions/playerContextMenuItems";
import type { BoardMood } from "../../store/generated/BoardMood";
import type { BoardWarning } from "../../store/generated/BoardWarning";
import type { FansMood } from "../../store/generated/FansMood";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";

/** The words for each board mood the backend sends; every mood has one. */
const BOARD_MOOD_KEYS: Record<BoardMood, string> = {
  very_pleased: "manager.boardVeryPleased",
  satisfied: "manager.boardSatisfied",
  concerned: "manager.boardConcerns",
  under_threat: "manager.boardThreat",
};

/** The line for each board warning on record, and its colour; none shows nothing. */
const BOARD_WARNING_LINES: Record<Exclude<BoardWarning, "none">, { key: string; tone: string }> = {
  warned: { key: "manager.boardWarned", tone: "text-warning" },
  final_warning: { key: "manager.boardFinalWarning", tone: "text-danger" },
};

/** The words for each fans' mood the backend sends; every mood has one. */
const FANS_MOOD_KEYS: Record<FansMood, string> = {
  adore: "manager.fanAdore",
  behind: "manager.fanBehind",
  mixed: "manager.fanMixed",
  restless: "manager.fanRestless",
  unrest: "manager.fanUnrest",
};

interface ManagerTabProps {
  gameState: GameStateData;
  /** The board's and the fans' view of the manager; null until the backend has answered. */
  standing: ManagerStanding | null;
  onSelectTeam?: (id: string) => void;
}

export default function ManagerTab({ gameState, standing, onSelectTeam }: ManagerTabProps) {
  const { t, i18n } = useTranslation();
  const mgr = gameState.manager;
  const myTeam = gameState.teams.find((tm) => tm.id === mgr.team_id);
  const stats = mgr.career_stats;

  return (
    <div className="grid grid-cols-1 md:grid-cols-3 gap-5">
      {/* Profile card */}
      <Card accent="primary" className="md:col-span-3">
        <div className="bg-gradient-to-r from-navy-700 to-navy-800 p-6 rounded-t-xl flex items-center gap-6">
          <div className="w-20 h-20 rounded-xl bg-primary-500/20 flex items-center justify-center font-heading font-bold text-3xl text-primary-400 border-2 border-primary-500/30">
            {mgr.first_name.charAt(0)}
            {mgr.last_name.charAt(0)}
          </div>
          <div>
            <h2 className="text-2xl font-heading font-bold text-white uppercase tracking-wide">
              {mgr.display_name}
            </h2>
            <p className="text-gray-400 text-sm mt-1">
              <CountryFlag
                code={mgr.nationality}
                locale={i18n.language}
                className="mr-1 text-sm leading-none"
              />
              {countryName(mgr.nationality, i18n.language)} • {t("manager.born")}{" "}
              {formatDate(mgr.date_of_birth, i18n.language)}
            </p>
            {myTeam && onSelectTeam ? (
              <ContextMenu items={[buildViewTeamMenuItem(t, () => onSelectTeam(myTeam.id))]}>
                <button
                  type="button"
                  data-testid="manager-current-team"
                  onClick={() => onSelectTeam(myTeam.id)}
                  className="text-primary-400 text-sm font-semibold mt-0.5 hover:text-primary-300 transition-colors"
                >
                  {t("manager.managerOf", { team: myTeam.name })}
                </button>
              </ContextMenu>
            ) : myTeam ? (
              <p className="text-primary-400 text-sm font-semibold mt-0.5">
                {t("manager.managerOf", { team: myTeam.name })}
              </p>
            ) : null}
          </div>
          <div className="ml-auto text-right">
            <p className="text-xs text-gray-400 font-heading uppercase tracking-wider">
              {t("manager.reputation")}
            </p>
            <p className="font-heading font-bold text-2xl text-accent-400">{mgr.reputation}</p>
          </div>
        </div>
      </Card>

      {/* Career stats */}
      <Card accent="accent" className="md:col-span-2">
        <CardHeader>{t("manager.careerStats")}</CardHeader>
        <CardBody>
          <div className="grid grid-cols-3 md:grid-cols-6 gap-3">
            <StatBlock label={t("manager.matches")} value={stats.matches_managed} />
            <StatBlock label={t("manager.wins")} value={stats.wins} />
            <StatBlock label={t("manager.draws")} value={stats.draws} />
            <StatBlock label={t("manager.losses")} value={stats.losses} />
            <StatBlock label={t("manager.trophies")} value={stats.trophies} />
            <StatBlock
              label={t("manager.winPercent")}
              value={
                stats.matches_managed > 0
                  ? `${((stats.wins / stats.matches_managed) * 100).toFixed(0)}%`
                  : "—"
              }
            />
          </div>
        </CardBody>
      </Card>

      {/* Board satisfaction + Fan approval */}
      <Card>
        <CardHeader>{t("manager.boardStatus")}</CardHeader>
        <CardBody>
          <div className="grid grid-cols-2 gap-4">
            {/* Board */}
            <div>
              <div className="text-center mb-2">
                <p className="font-heading font-bold text-3xl text-gray-800 dark:text-gray-100">
                  {mgr.satisfaction}%
                </p>
                <p className="text-[10px] text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider mt-0.5">
                  {t("manager.board")}
                </p>
              </div>
              <ProgressBar value={mgr.satisfaction} variant="auto" size="md" />
              <p className="text-[10px] text-gray-400 dark:text-gray-500 text-center mt-2">
                {standing ? t(BOARD_MOOD_KEYS[standing.board]) : null}
              </p>
              {standing && standing.warning !== "none" ? (
                <p
                  className={`text-caption font-semibold text-center mt-1 ${BOARD_WARNING_LINES[standing.warning].tone}`}
                >
                  {t(BOARD_WARNING_LINES[standing.warning].key)}
                </p>
              ) : null}
            </div>
            {/* Fans */}
            <div>
              <div className="text-center mb-2">
                <p className="font-heading font-bold text-3xl text-gray-800 dark:text-gray-100">
                  {mgr.fan_approval ?? 50}%
                </p>
                <p className="text-[10px] text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider mt-0.5">
                  {t("manager.fans")}
                </p>
              </div>
              <ProgressBar value={mgr.fan_approval ?? 50} variant="auto" size="md" />
              <p className="text-[10px] text-gray-400 dark:text-gray-500 text-center mt-2">
                {standing ? t(FANS_MOOD_KEYS[standing.fans]) : null}
              </p>
            </div>
          </div>
        </CardBody>
      </Card>

      {/* Career history */}
      {mgr.career_history.length > 0 && (
        <Card className="md:col-span-3">
          <CardHeader>{t("manager.careerHistory")}</CardHeader>
          <CardBody className="p-0">
            <div className="px-4 pt-4 pb-2">
              <ManagerCareerChart
                history={mgr.career_history}
                wonLabel={t("manager.wins")}
                drawnLabel={t("manager.draws")}
                lostLabel={t("manager.losses")}
              />
            </div>
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="bg-gray-50 dark:bg-navy-800 border-b border-gray-200 dark:border-navy-600 text-xs">
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("manager.club")}
                  </th>
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("manager.period")}
                  </th>
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("common.played")}
                  </th>
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("common.won")}
                  </th>
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("common.drawn")}
                  </th>
                  <th className="py-3 px-5 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("common.lost")}
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-gray-100 dark:divide-navy-600">
                {mgr.career_history.map((entry, i) => {
                  const canSelectTeam =
                    !!onSelectTeam && gameState.teams.some((team) => team.id === entry.team_id);
                  const historyRow = (
                    <tr
                      key={i}
                      data-testid={`manager-history-${entry.team_id}`}
                      onClick={canSelectTeam ? () => onSelectTeam(entry.team_id) : undefined}
                      onKeyDown={
                        canSelectTeam
                          ? (event) => {
                              if (event.key === "Enter" || event.key === " ") {
                                event.preventDefault();
                                onSelectTeam(entry.team_id);
                              }
                            }
                          : undefined
                      }
                      role={canSelectTeam ? "button" : undefined}
                      tabIndex={canSelectTeam ? 0 : undefined}
                      className={
                        canSelectTeam
                          ? "cursor-pointer hover:bg-gray-50 dark:hover:bg-navy-700/30 transition-colors"
                          : undefined
                      }
                    >
                      <td className="py-3 px-5 font-semibold text-sm text-gray-800 dark:text-gray-200">
                        {entry.team_name}
                      </td>
                      <td className="py-3 px-5 text-sm text-gray-500 dark:text-gray-400">
                        {entry.start_date.substring(0, 4)} —{" "}
                        {entry.end_date?.substring(0, 4) || t("common.present")}
                      </td>
                      <td className="py-3 px-5 text-center text-sm text-gray-600 dark:text-gray-400 tabular-nums">
                        {entry.matches}
                      </td>
                      <td className="py-3 px-5 text-center text-sm text-gray-600 dark:text-gray-400 tabular-nums">
                        {entry.wins}
                      </td>
                      <td className="py-3 px-5 text-center text-sm text-gray-600 dark:text-gray-400 tabular-nums">
                        {entry.draws}
                      </td>
                      <td className="py-3 px-5 text-center text-sm text-gray-600 dark:text-gray-400 tabular-nums">
                        {entry.losses}
                      </td>
                    </tr>
                  );

                  if (!canSelectTeam) {
                    return historyRow;
                  }

                  return (
                    <ContextMenu
                      items={[buildViewTeamMenuItem(t, () => onSelectTeam(entry.team_id))]}
                      key={i}
                    >
                      {historyRow}
                    </ContextMenu>
                  );
                })}
              </tbody>
            </table>
          </CardBody>
        </Card>
      )}
    </div>
  );
}

function StatBlock({ label, value }: { label: string; value: number | string }) {
  return (
    <div className="text-center p-3 bg-gray-50 dark:bg-navy-700 rounded-lg">
      <p className="font-heading font-bold text-xl text-gray-800 dark:text-gray-100 tabular-nums">
        {value}
      </p>
      <p className="text-xs text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider mt-0.5">
        {label}
      </p>
    </div>
  );
}
