// The youth academy's prospects: the shared player filters, then the prospects as a table or as
// cards. Who passes the filters is the backend's answer.
import { GraduationCap } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useListView } from "../../hooks/useListView";
import { useRatingTiers } from "../../hooks/useRatingTiers";
import { gameKnowledgeRevision, traitsForLists } from "../../lib/playerKnowledge";
import { naturalPositionOf } from "../../lib/positions";
import type { GamePlayerData, GameStateData, TeamData } from "../../store/gameStore";
import {
  buildPromoteToSeniorSquadMenuItem,
  buildViewProfileMenuItem,
} from "../playerActions/playerContextMenuItems";
import PlayerCard from "../PlayerCard";
import PlayerCardMenu from "../PlayerCardMenu";
import PlayerListFilters from "../players/PlayerListFilters";
import { EMPTY_SQUAD_LIST_QUERY, type SquadListQuery } from "../squad/SquadRosterView.state";
import { squadPageQuery, useSquadMatches } from "../squad/useSquadMatches";
import { TraitList } from "../TraitBadge";
import { Card, CardBody, CardGrid, CardHeader, ConditionMeter, ViewSwitch } from "../ui";
import YouthProspectsTable from "./YouthProspectsTable";

export type YouthProspect = Omit<GamePlayerData, "age" | "ovr"> & { age: number; ovr: number };

interface YouthProspectsProps {
  gameState: GameStateData | null;
  team: TeamData | null;
  /** The academy's players, best-rated first. */
  prospects: YouthProspect[];
  onSelectPlayer?: (id: string) => void;
  onPromote: (playerId: string) => void;
}

export default function YouthProspects({
  gameState,
  team,
  prospects,
  onSelectPlayer,
  onPromote,
}: YouthProspectsProps) {
  const { t } = useTranslation();
  const [view, setView] = useListView();
  const tierOf = useRatingTiers();
  const [query, setQuery] = useState<SquadListQuery>(EMPTY_SQUAD_LIST_QUERY);
  const matches = useSquadMatches(
    query,
    `${gameState ? gameKnowledgeRevision(gameState) : ""}|${gameState?.revision}`,
  );
  const players = matches.ids
    ? prospects.filter((player) => matches.ids?.has(player.id))
    : prospects;
  const menuItemsFor = (playerId: string) => [
    buildViewProfileMenuItem(t, () => onSelectPlayer?.(playerId)),
    buildPromoteToSeniorSquadMenuItem(t, () => onPromote(playerId)),
  ];

  const cards = (
    <div className="p-4">
      <CardGrid>
        {players.map((player) => (
          <li key={player.id} className="min-w-0">
            <PlayerCardMenu playerName={player.match_name} items={menuItemsFor(player.id)}>
              {(actions) => (
                <PlayerCard
                  portrait={player}
                  name={player.match_name}
                  position={naturalPositionOf(player)}
                  nationality={player.nationality}
                  age={player.age}
                  teamName={team?.name ?? null}
                  kit={team?.colors ?? null}
                  ovr={player.ovr}
                  tier={tierOf(player.ovr)}
                  status={
                    <>
                      <ConditionMeter value={player.condition} status={player.condition_status} />
                      <div className="flex flex-wrap items-center gap-1.5">
                        <TraitList traits={traitsForLists(player.traits || [])} max={2} />
                        {actions}
                      </div>
                    </>
                  }
                  onOpen={() => onSelectPlayer?.(player.id)}
                />
              )}
            </PlayerCardMenu>
          </li>
        ))}
      </CardGrid>
    </div>
  );

  return (
    <Card>
      <CardHeader action={<ViewSwitch value={view} onChange={setView} />}>
        {t("youthAcademy.youthProspects")}
      </CardHeader>
      <CardBody className="p-0">
        {prospects.length === 0 ? (
          <div className="flex flex-col items-center gap-3 py-12">
            <GraduationCap className="w-10 h-10 text-fg-subtle" />
            <p className="text-body text-fg-muted">{t("youthAcademy.noYouthPlayers")}</p>
          </div>
        ) : (
          <>
            <div className="p-4 pb-0">
              <PlayerListFilters
                query={squadPageQuery(query)}
                onChange={(patch) => setQuery((current) => ({ ...current, ...patch }))}
                statusOptions={[]}
              />
              {matches.error ? (
                <p role="alert" className="text-caption text-danger">
                  {matches.error}
                </p>
              ) : null}
            </div>
            {/* Always mounted, so a screen reader hears the list empty while the filters are typed in. */}
            <p
              role="status"
              className={
                players.length === 0 ? "p-8 text-center text-body text-fg-muted" : "sr-only"
              }
            >
              {players.length === 0 ? t("players.noMatch") : null}
            </p>
            {players.length === 0 ? null : view === "cards" ? (
              cards
            ) : (
              <YouthProspectsTable
                players={players}
                menuItemsFor={menuItemsFor}
                onSelectPlayer={onSelectPlayer}
              />
            )}
          </>
        )}
      </CardBody>
    </Card>
  );
}
