import { ChevronLeft, ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";

import { countryName } from "../../lib/countries";
import { calcAge, formatMarketValue, getTeamName } from "../../lib/helpers";
import { naturalPositionOf } from "../../lib/positions";
import type { PlayerSortKey, PlayersPageQuery } from "../../services/playersService";
import type { GamePlayerData, TeamData } from "../../store/gameStore";
import PlayerListAlert from "../players/PlayerListAlert";
import PlayerListFilters from "../players/PlayerListFilters";
import PlayerSortHeader from "../players/PlayerSortHeader";
import { PLAYER_SORT_OPTIONS, sortAfterHeaderPress } from "../players/playerSortOptions";
import ContextMenu, { type ContextMenuItem } from "../ContextMenu";
import {
  buildDividerMenuItem,
  buildOfferFreeAgentContractMenuItem,
  buildMakeTransferBidMenuItem,
  buildScoutPlayerMenuItem,
  buildViewProfileMenuItem,
  buildViewTeamMenuItem,
} from "../playerActions/playerContextMenuItems";
import {
  Card,
  CardBody,
  CardHeader,
  CountryFlag,
  PlayerAvatar,
  SortControl,
  ViewSwitch,
} from "../ui";
import { useListView } from "../../hooks/useListView";
import ScoutingPlayerCards, { ScoutAction } from "./ScoutingPlayerCards";
import PlayerPositionBadge from "../PlayerPositionBadge";
import { PANEL_FOCUS_RING } from "../ui/focusRing";

/** The table's columns, each of which sorts it. */
const TABLE_COLUMNS: readonly { key: PlayerSortKey; labelKey: string }[] = [
  { key: "name", labelKey: "scouting.player" },
  { key: "position", labelKey: "scouting.pos" },
  { key: "age", labelKey: "scouting.age" },
  { key: "team", labelKey: "scouting.team" },
  { key: "value", labelKey: "scouting.value" },
];

interface ScoutingPlayerSearchCardProps {
  players: GamePlayerData[];
  teams: TeamData[];
  query: PlayersPageQuery;
  searchFailure?: { message: string; onRetry: () => void } | null;
  scoutError?: string | null;
  /** Only an answer to the current query can give a range or confirm an empty result. */
  hasAnswer?: boolean;
  alreadyScoutingIds: Set<string>;
  availableScoutCount: number;
  sendingPlayerId: string | null;
  safePage: number;
  totalPages: number;
  totalPlayers: number;
  pageSize: number;
  onFilterChange: (patch: Partial<PlayersPageQuery>) => void;
  onBidPlayer?: (player: GamePlayerData) => void;
  onOfferFreeAgent?: (player: GamePlayerData) => void;
  onSelectPlayer?: (id: string) => void;
  onSelectTeam?: (id: string) => void;
  onSendScout: (playerId: string) => void;
  onPreviousPage: () => void;
  onNextPage: () => void;
}

export default function ScoutingPlayerSearchCard({
  players,
  teams,
  query,
  searchFailure,
  scoutError,
  hasAnswer = true,
  alreadyScoutingIds,
  availableScoutCount,
  sendingPlayerId,
  safePage,
  totalPages,
  totalPlayers,
  pageSize,
  onFilterChange,
  onBidPlayer,
  onOfferFreeAgent,
  onSelectPlayer,
  onSelectTeam,
  onSendScout,
  onPreviousPage,
  onNextPage,
}: ScoutingPlayerSearchCardProps) {
  const { t, i18n } = useTranslation();
  const [view, setView] = useListView();
  const showResult = hasAnswer && !searchFailure;

  const contextItemsFor = (player: GamePlayerData): ContextMenuItem[] => {
    const isScouting = alreadyScoutingIds.has(player.id);
    const scoutState = isScouting
      ? "already-assigned"
      : sendingPlayerId === player.id
        ? "busy"
        : availableScoutCount === 0
          ? "unavailable"
          : "ready";
    const contextItems = [
      ...(onSelectPlayer
        ? [
            buildViewProfileMenuItem(t, () => {
              onSelectPlayer(player.id);
            }),
          ]
        : []),
      ...(player.team_id && onSelectTeam
        ? [
            buildViewTeamMenuItem(t, () => {
              onSelectTeam(player.team_id!);
            }),
          ]
        : []),
      buildDividerMenuItem(),
      ...(player.team_id && onBidPlayer
        ? [
            buildMakeTransferBidMenuItem(t, () => {
              onBidPlayer(player);
            }),
          ]
        : !player.team_id && onOfferFreeAgent
          ? [
              buildOfferFreeAgentContractMenuItem(t, () => {
                onOfferFreeAgent(player);
              }),
            ]
          : []),
      buildScoutPlayerMenuItem(t, scoutState, () => {
        onSendScout(player.id);
      }),
    ];
    return contextItems;
  };

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center gap-3 w-full">
          <span>{t("scouting.findPlayers")}</span>
        </div>
      </CardHeader>
      <CardBody>
        <PlayerListFilters
          query={query}
          onChange={onFilterChange}
          statusOptions={[]}
          searchPlaceholder={t("scouting.searchPlaceholder")}
          showValue
          trailing={<ViewSwitch value={view} onChange={setView} />}
        />

        {searchFailure && <PlayerListAlert {...searchFailure} surface="panel" />}
        {scoutError && <PlayerListAlert message={scoutError} />}

        {view === "cards" ? (
          <>
            <div className="mb-3 flex justify-end">
              <SortControl
                options={PLAYER_SORT_OPTIONS.map(({ key, labelKey }) => ({
                  key,
                  label: t(labelKey),
                }))}
                sortKey={query.sort_key}
                ascending={query.sort_asc}
                defaultAscending={(key) => key === "name"}
                onChange={(key, ascending) =>
                  onFilterChange({ sort_key: key, sort_asc: ascending })
                }
              />
            </div>
            <ScoutingPlayerCards
              players={players}
              teams={teams}
              alreadyScoutingIds={alreadyScoutingIds}
              availableScoutCount={availableScoutCount}
              sendingPlayerId={sendingPlayerId}
              contextItemsFor={contextItemsFor}
              onSelectPlayer={onSelectPlayer}
              onSelectTeam={onSelectTeam}
              onSendScout={onSendScout}
            />
          </>
        ) : null}
        {view === "table" ? (
          <div className="overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="border-b border-line-strong">
                  {TABLE_COLUMNS.map(({ key, labelKey }) => (
                    <PlayerSortHeader
                      key={key}
                      label={t(labelKey)}
                      sortKey={key}
                      current={query.sort_key}
                      asc={query.sort_asc}
                      onClick={(pressed) => onFilterChange(sortAfterHeaderPress(query, pressed))}
                      className={key === "name" ? "px-2 py-2" : "px-1 py-2"}
                    />
                  ))}
                  <th
                    scope="col"
                    className="text-left text-caption font-medium text-fg-subtle py-2 px-2"
                  >
                    {t("scouting.action")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {players.map((player) => {
                  const isScouting = alreadyScoutingIds.has(player.id);
                  const team = getTeamName(teams, player.team_id, t);
                  const contextItems = contextItemsFor(player);

                  const row = (
                    <tr
                      key={player.id}
                      className="border-b border-gray-50 dark:border-navy-700/50 hover:bg-gray-50 dark:hover:bg-navy-700/30 transition-colors"
                    >
                      <td className="py-2 px-2">
                        <div className="flex items-center gap-2">
                          <PlayerAvatar
                            player={player}
                            className="h-8 w-8 shrink-0 overflow-hidden rounded-lg bg-gray-100 dark:bg-navy-700 flex items-center justify-center text-[10px] font-heading font-bold text-gray-500 dark:text-gray-300"
                          />
                          <div className="min-w-0">
                            <button
                              type="button"
                              onClick={() => onSelectPlayer?.(player.id)}
                              className={`font-heading font-bold text-gray-800 dark:text-gray-100 hover:text-selected transition-colors text-left rounded-sm ${PANEL_FOCUS_RING}`}
                            >
                              {player.full_name}
                            </button>
                            <div className="text-[10px] text-gray-400 mt-0.5 flex items-center gap-1">
                              <CountryFlag
                                code={player.nationality}
                                locale={i18n.language}
                                className="text-xs leading-none"
                              />
                              <span>{countryName(player.nationality, i18n.language)}</span>
                            </div>
                          </div>
                        </div>
                      </td>
                      <td className="py-2 px-1">
                        <PlayerPositionBadge position={naturalPositionOf(player)} />
                      </td>
                      <td className="py-2 px-1 text-fg-muted">{calcAge(player.date_of_birth)}</td>
                      <td className="py-2 px-1 text-fg-muted text-caption truncate max-w-[120px]">
                        {team}
                      </td>
                      <td className="py-2 px-1 text-fg-muted text-caption whitespace-nowrap">
                        {formatMarketValue(player.market_value, player.market_value_to)}
                      </td>
                      <td className="py-2 px-2">
                        <ScoutAction
                          isScouting={isScouting}
                          availableScoutCount={availableScoutCount}
                          sending={sendingPlayerId === player.id}
                          onSendScout={() => onSendScout(player.id)}
                        />
                      </td>
                    </tr>
                  );

                  return (
                    <ContextMenu items={contextItems} key={player.id}>
                      {row}
                    </ContextMenu>
                  );
                })}
              </tbody>
            </table>
          </div>
        ) : null}
        {players.length === 0 && showResult && (
          <p className="text-center text-body text-fg-muted py-4">{t("scouting.noPlayersFound")}</p>
        )}

        {totalPages > 1 && (
          <div className="flex items-center justify-between pt-3 border-t border-gray-100 dark:border-navy-700 mt-3">
            <output aria-label={t("scouting.findPlayers")} className="text-caption text-fg-muted">
              {showResult &&
                t("scouting.showingRange", {
                  from: safePage * pageSize + 1,
                  to: Math.min((safePage + 1) * pageSize, totalPlayers),
                  total: totalPlayers,
                })}
            </output>
            <div className="flex items-center gap-2">
              <button
                type="button"
                aria-label={t("scouting.previousPage")}
                disabled={safePage === 0}
                onClick={onPreviousPage}
                className="p-1.5 rounded-lg bg-gray-100 dark:bg-navy-700 text-gray-500 dark:text-gray-400 hover:bg-gray-200 dark:hover:bg-navy-600 disabled:opacity-30 disabled:cursor-not-allowed transition-colors"
              >
                <ChevronLeft className="w-4 h-4" />
              </button>
              <span className="text-xs font-heading font-bold text-gray-500 dark:text-gray-400 tabular-nums">
                {safePage + 1} / {totalPages}
              </span>
              <button
                type="button"
                aria-label={t("scouting.nextPage")}
                disabled={safePage >= totalPages - 1}
                onClick={onNextPage}
                className="p-1.5 rounded-lg bg-gray-100 dark:bg-navy-700 text-gray-500 dark:text-gray-400 hover:bg-gray-200 dark:hover:bg-navy-600 disabled:opacity-30 disabled:cursor-not-allowed transition-colors"
              >
                <ChevronRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}
      </CardBody>
    </Card>
  );
}
