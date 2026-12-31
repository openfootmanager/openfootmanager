import { useTranslation } from "react-i18next";

import type { TeamColors } from "../../store/types";
import SquadCardGrid from "./SquadCardGrid";
import type { SquadRosterListProps } from "./SquadRosterView";
import { SquadSortControl } from "./SquadSortControl";

interface SquadCardsViewProps extends SquadRosterListProps {
  kit: TeamColors;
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
