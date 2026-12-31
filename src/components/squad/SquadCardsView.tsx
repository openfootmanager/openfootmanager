import { useTranslation } from "react-i18next";

import type { ContractRiskLevel } from "../../lib/contractUtils";
import type { PlayerData } from "../../store/gameStore";
import type { TeamColors } from "../../store/types";
import type { ContextMenuItem } from "../ContextMenu";
import SquadCardGrid, { type DeployedPosition } from "./SquadCardGrid";
import { SquadSortControl, type SquadSortControlProps } from "./SquadSortControl";

interface SquadCardsViewProps extends SquadSortControlProps {
  /** The roster as filtered and sorted for the table: the cards draw the same list. */
  players: readonly PlayerData[];
  teamName: string;
  kit: TeamColors;
  isStarter: (player: PlayerData) => boolean;
  deployedPositionOf: (player: PlayerData) => DeployedPosition | null;
  riskLevelOf: (playerId: string) => ContractRiskLevel;
  menuItemsFor: (player: PlayerData) => ContextMenuItem[];
  onSelectPlayer: (id: string) => void;
}

/**
 * The squad roster as cards: a sort control (cards have no headers to click), then the grid, or
 * the roster's no-players line when the filters leave nobody.
 */
export default function SquadCardsView({
  players,
  attributes,
  sortKey,
  sortDir,
  onSort,
  ...grid
}: SquadCardsViewProps) {
  const { t } = useTranslation();
  return (
    <div className="p-4">
      <div className="mb-3 flex justify-end">
        <SquadSortControl {...{ attributes, sortKey, sortDir, onSort }} />
      </div>
      {players.length === 0 ? (
        <p className="p-8 text-center text-body text-fg-muted">{t("squad.noPlayers")}</p>
      ) : (
        <SquadCardGrid players={players} {...grid} />
      )}
    </div>
  );
}
