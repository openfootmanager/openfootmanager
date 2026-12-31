import { MoreVertical } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useRatingTiers } from "../../hooks/useRatingTiers";
import { useWidthInRem } from "../../hooks/useWidthInRem";
import { contextMenuPoint } from "../../lib/contextMenuPoint";
import { isRuledOutOfMatchDay } from "../../lib/playerSquad";
import type { PlayerData } from "../../store/gameStore";
import ContextMenu, { type ContextMenuHandle } from "../ContextMenu";
import { DataTable, PositionBadges } from "../ui";
import { INSET_FOCUS_RING } from "../ui/focusRing";
import { squadColumnsToFold } from "./squadColumnFolding";
import type { SquadRosterListProps } from "./SquadRosterView";
import { SquadNameAside, useSquadRosterColumns } from "./SquadRosterView.columns";
import type { SquadListSortKey } from "./SquadRosterView.state";
import { SquadSortControl } from "./SquadSortControl";
import {
  getPreferredPositions,
  translatePositionAbbreviation,
  translatePositionLabel,
} from "./SquadTab.helpers";

/**
 * The roster's table. With attributes chosen it keeps the columns that fit its width and moves the
 * rest into the rows' details; a column that moved has no header to press, so the sort control the
 * cards use then stands above the table if the list can be sorted by it.
 */
export function SquadRosterTable({
  attributes,
  sortKey,
  sortDir,
  onSort,
  players,
  teamName,
  isStarter,
  deployedPositionOf,
  riskLevelOf,
  menuItemsFor,
  onSelectPlayer,
}: SquadRosterListProps) {
  const { t, i18n } = useTranslation();
  const tierOf = useRatingTiers();
  const menuRefs = useRef<Map<string, ContextMenuHandle>>(new Map());
  const [openMenuPlayerId, setOpenMenuPlayerId] = useState<string | null>(null);

  const renderPreferredPositionMeta = (player: PlayerData) => {
    const [natural, ...alternates] = getPreferredPositions(player);
    const deployed = deployedPositionOf(player);
    return (
      <PositionBadges
        max={3}
        oneLine
        natural={natural}
        alternates={alternates}
        deployed={deployed?.position}
        familiarity={deployed?.familiarity ?? undefined}
        describe={(position) => ({
          label: translatePositionAbbreviation(t, position),
          name: translatePositionLabel(t, position),
        })}
      />
    );
  };

  const columns = useSquadRosterColumns({
    t,
    language: i18n.language,
    tierOf,
    riskLevelOf,
    renderPositions: renderPreferredPositionMeta,
    attributes,
  });

  const box = useRef<HTMLDivElement>(null);
  const width = useWidthInRem(box);
  const folded =
    width !== null && attributes.length > 0 ? squadColumnsToFold(attributes, width) : null;
  return (
    <div ref={box}>
      {folded && columns.some(({ key, sortable }) => sortable && folded.has(key)) ? (
        <div className="flex justify-end px-4 pt-3">
          <SquadSortControl {...{ attributes, sortKey, sortDir, onSort }} />
        </div>
      ) : null}
      <DataTable
        label={t("squad.title", { team: teamName })}
        rows={players}
        rowKey={(player) => player.id}
        rowName={(player) => player.match_name}
        columns={
          folded
            ? columns.map((column) => ({
                ...column,
                drawer: folded.has(column.key) ? ("always" as const) : false,
              }))
            : columns
        }
        sort={{ key: sortKey, direction: sortDir }}
        onSortChange={(key) => onSort(key as SquadListSortKey)}
        onOpen={(player) => onSelectPlayer(player.id)}
        rowAccent={(player) =>
          isStarter(player) ? "selected" : isRuledOutOfMatchDay(player) ? "danger" : null
        }
        onRowContextMenu={(player, event) => {
          const point = contextMenuPoint(event, event.currentTarget);
          menuRefs.current.get(player.id)?.open(point.x, point.y);
        }}
        primaryAside={(player) => (
          <SquadNameAside player={player} starting={isStarter(player)} t={t} />
        )}
        rowAction={{
          header: t("common.actions"),
          cell: (player) => (
            <ContextMenu
              items={menuItemsFor(player)}
              ref={(handle) => {
                if (handle) menuRefs.current.set(player.id, handle);
                else menuRefs.current.delete(player.id);
              }}
              onOpenChange={(open) => {
                setOpenMenuPlayerId((prev) => {
                  if (open) return player.id;
                  return prev === player.id ? null : prev;
                });
              }}
            >
              <button
                type="button"
                onClick={(e) => {
                  const rect = e.currentTarget.getBoundingClientRect();
                  menuRefs.current.get(player.id)?.open(rect.left, rect.bottom + 4);
                }}
                aria-label={t("common.playerActions", { name: player.match_name })}
                aria-haspopup="menu"
                aria-expanded={openMenuPlayerId === player.id}
                className={`relative rounded-md p-1.5 text-fg-subtle transition-colors hover:text-fg ${INSET_FOCUS_RING}`}
              >
                <MoreVertical className="h-4 w-4" />
                {player.injury || riskLevelOf(player.id) !== "stable" ? (
                  // Decoration: the injury and the contract stage are said in words in the row.
                  <span
                    aria-hidden="true"
                    className="absolute -right-0.5 -top-0.5 h-2 w-2 rounded-full bg-warning-solid"
                  />
                ) : null}
              </button>
            </ContextMenu>
          ),
        }}
        empty={t("squad.noPlayers")}
      />
    </div>
  );
}
