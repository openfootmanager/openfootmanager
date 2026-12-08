import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { FormationPitch } from "./FormationPitch";
import type { PlayerMoveHandler } from "./formationPitchMoves";
import type { EngineTeamData } from "./types";

interface SubPanelMovesPitchProps {
  team: EngineTeamData;
  sentOff: string[];
  subbedOnIds: Set<string>;
  onPlayerMove: PlayerMoveHandler;
}

/**
 * The substitutions panel's pitch once every substitution is used. Nobody can come off any more,
 * but moving the eleven uses no substitution, and during play this panel is the only place to do it.
 * A pick on the pitch is therefore the first half of a swap: a second starter picked changes
 * places with the first. Dragging, and Alt with Enter or an arrow key, work as they always do.
 */
export function SubPanelMovesPitch({
  team,
  sentOff,
  subbedOnIds,
  onPlayerMove,
}: SubPanelMovesPitchProps) {
  const { t } = useTranslation();
  const [pickedId, setPickedId] = useState<string | null>(null);
  const hintId = useId();

  const handlePick = (playerId: string) => {
    if (pickedId && pickedId !== playerId) {
      void onPlayerMove(pickedId, { kind: "swap", withPlayerId: playerId });
      setPickedId(null);
      return;
    }
    setPickedId(playerId === pickedId ? null : playerId);
  };

  return (
    <div className="flex w-full max-w-md flex-col gap-1">
      <FormationPitch
        formation={team.formation}
        players={team.players}
        sentOff={sentOff}
        selectedId={pickedId}
        subbedOnIds={subbedOnIds}
        onPlayerClick={handlePick}
        onPlayerMove={onPlayerMove}
        hintId={hintId}
        className="h-[210px] shrink-0"
      />
      <p id={hintId} className="text-caption text-fg-muted">
        {t("match.movesOnlyPitchHint")}
      </p>
    </div>
  );
}
