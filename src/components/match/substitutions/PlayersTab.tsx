// The Players tab: the two tables side by side, and the pitch beside them where there is room (the
// container is the dialog's content, so the choice follows the dialog's width, not the window's).
import type { ConditionStatus, PlayerRole } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import { BenchTable, XiTable } from "./PlayerTables";
import type { SideView } from "./sideView";
import { SubsPitch } from "./SubsPitch";
import { SwapPreview } from "./SwapPreview";

export interface PlayersTabProps {
  view: SideView;
  sentOff: string[];
  injuredOff: string[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  moraleOf: (playerId: string) => number | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  /** The bench player each starter lined up to come off is replaced by, by the starter's id. */
  comingOn: Record<string, { name: string; number: number | null | undefined }>;
  stagedOnIds: ReadonlySet<string>;
  substitutedOffIds: ReadonlySet<string>;
  selectedId: string | null;
  onSelect: (playerId: string) => void;
  canChoose: boolean;
  blockedReason: string | undefined;
  onChoose: (playerId: string) => void;
  onPreview: (playerId: string | null) => void;
  /** The starter chosen, with what the preview shows of him and the bench player under the pointer. */
  selected: EnginePlayerData | undefined;
  incoming: EnginePlayerData | undefined;
  roleAfter: PlayerRole | undefined;
  otherLine: boolean;
  selectedRole: string;
  selectedComingOff: boolean;
  /** A confirmation is in flight: nothing can be staged until the engine has answered. */
  locked: boolean;
  onRole: (role: PlayerRole) => void;
}

export function PlayersTab(props: PlayersTabProps) {
  const { view, sentOff, injuredOff, conditionOf, moraleOf, numberOf, comingOn, selectedId } =
    props;
  // Two columns (the eleven; the bench) and, where the container is 64rem wide or
  // more, the pitch as a third beside them. Below that the pitch is left out: it only repeats the
  // eleven, and its tokens cannot be told apart in less than 14rem. The preview is a strip under all
  // of them; the tables take the rest of the height (`minmax(0, 1fr)`) and each scrolls inside itself.
  return (
    <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)_minmax(0,1fr)] grid-rows-[minmax(0,1fr)_auto] gap-3 @5xl:grid-cols-[16rem_minmax(0,1fr)_minmax(0,1fr)]">
      <div className="hidden min-h-0 @5xl:block">
        <SubsPitch
          formation={view.team.formation}
          players={view.team.players}
          offThePitch={[...sentOff, ...injuredOff]}
          conditionOf={conditionOf}
          yellows={view.yellows}
          knocks={view.knocks}
          numberOf={numberOf}
          comingOn={comingOn}
          selectedId={selectedId}
          onSelect={props.onSelect}
        />
      </div>
      <XiTable
        players={view.team.players}
        slotPositions={view.slotPositions}
        sentOff={sentOff}
        injuredOff={injuredOff}
        conditionOf={conditionOf}
        moraleOf={moraleOf}
        yellows={view.yellows}
        knocks={view.knocks}
        numberOf={numberOf}
        comingOn={comingOn}
        selectedId={selectedId}
        onSelect={props.onSelect}
      />
      <BenchTable
        players={view.bench}
        conditionOf={conditionOf}
        moraleOf={moraleOf}
        numberOf={numberOf}
        stagedOnIds={props.stagedOnIds}
        substitutedOffIds={props.substitutedOffIds}
        canChoose={props.canChoose}
        blockedReason={props.blockedReason}
        onChoose={props.onChoose}
        onPreview={props.onPreview}
      />
      {props.selected ? (
        <SwapPreview
          selected={props.selected}
          admittedRoles={view.admittedRoles[props.selected.id] ?? []}
          incoming={props.incoming}
          sources={{ view, injuredOff, conditionOf, moraleOf, numberOf }}
          roleAfter={props.roleAfter}
          otherLine={props.otherLine}
          role={props.selectedRole}
          comingOff={props.selectedComingOff}
          locked={props.locked}
          onRole={props.onRole}
        />
      ) : null}
    </div>
  );
}
