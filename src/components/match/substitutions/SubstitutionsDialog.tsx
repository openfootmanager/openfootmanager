// The substitutions dialog: the pitch, the two tables and the tray, in one modal.
//
// A swap or a role is staged here and reaches the engine only when it is confirmed, in the order it
// was staged; leaving with something staged asks first. A formation or a play style is not staged:
// it takes effect at once, and the Shape tab says so. The pitch and both tables read the same
// selection, and every figure's band, tone and role comes from the backend.
import { RefreshCw } from "lucide-react";
import { useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { usePositionTable } from "../../../hooks/usePositionGroups";
import type { ConditionStatus, PlayerRole } from "../../../store/types";
import { Dialog, DialogCloseButton, TabPanel, Tabs } from "../../ui";
import type { EnginePlayerData, MatchSnapshot } from "../types";
import { ChangesTray } from "./ChangesTray";
import { PlayersTab } from "./PlayersTab";
import { ShapeTab } from "./ShapeTab";
import { sideView } from "./sideView";
import { stageSwap, stagedRoleOf, stagedSwaps, swapsStaged } from "./stagedChanges";
import { buildTrayLines } from "./trayLines";
import { useRolesAfterComingOn } from "./useRolesAfterComingOn";
import { useStagedConfirm } from "./useStagedConfirm";

export interface SubstitutionsDialogProps {
  snapshot: MatchSnapshot;
  side: "Home" | "Away";
  /** Changes with the match (its minute, the substitutions made, the formation): re-reads figures. */
  revision: string;
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  moraleOf: (playerId: string) => number | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  /** Hears every snapshot the engine answers a confirmed change with, as it happens. */
  onSnapshot: (snapshot: MatchSnapshot) => void;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  /** The engine's refusal of the last formation or play style change, if it refused. */
  shapeFailure: string | null;
  /** A formation change is not answered yet: the plan cannot be confirmed until it is. */
  formationPending: boolean;
  onClose: () => void;
}

/** Moves focus to a starter's row, where a change was just staged and the selection let go. */
function focusStarterRow(dialog: HTMLElement | null, playerId: string) {
  const rows = dialog?.querySelectorAll<HTMLElement>("[data-xi-row]") ?? [];
  Array.from(rows)
    .find((row) => row.dataset.xiRow === playerId)
    ?.focus();
}

export function SubstitutionsDialog({
  snapshot,
  side,
  revision,
  conditionOf,
  moraleOf,
  numberOf,
  onSnapshot,
  onFormationChange,
  onPlayStyleChange,
  shapeFailure,
  formationPending,
  onClose,
}: SubstitutionsDialogProps) {
  const { t } = useTranslation();
  const ids = useId();
  const positions = usePositionTable();
  const view = sideView(snapshot, side);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [previewId, setPreviewId] = useState<string | null>(null);
  const [tab, setTab] = useState<"players" | "shape">("players");
  const [panel, setPanel] = useState<HTMLDivElement | null>(null);
  const staged = useStagedConfirm({
    side,
    onSnapshot,
    onClose,
    // A confirmation may have taken the selected starter off the pitch: choose nobody afterwards.
    onSettled: () => {
      setSelectedId(null);
      setPreviewId(null);
    },
    admittedRoles: view.admittedRoles,
    formationPending,
  });
  const { plan } = staged;

  const everyone = useMemo(
    () =>
      new Map<string, EnginePlayerData>(
        [...view.team.players, ...view.bench].map((p) => [p.id, p]),
      ),
    [view.team.players, view.bench],
  );
  const substitutedOffIds = useMemo(
    () => new Set(snapshot.substitutions.map((record) => record.player_off_id)),
    [snapshot.substitutions],
  );
  const subsLeft = Math.max(0, snapshot.max_subs - view.subsMade);
  const swaps = plan.filter(
    (change): change is Extract<(typeof plan)[number], { kind: "swap" }> => change.kind === "swap",
  );
  const comingOn = Object.fromEntries(
    swaps.map((change) => [
      change.offId,
      { name: everyone.get(change.onId)?.name ?? "", number: numberOf(change.onId) },
    ]),
  );
  const selected = selectedId ? everyone.get(selectedId) : undefined;
  const incoming = previewId ? everyone.get(previewId) : undefined;
  const selectedComingOff = selectedId !== null && swaps.some((c) => c.offId === selectedId);
  const canChoose =
    !staged.busy && selectedId !== null && (selectedComingOff || swapsStaged(plan) < subsLeft);
  const noneLeft = subsLeft - swapsStaged(plan) <= 0 && !selectedComingOff;

  // The engine says what role each swap would leave the substitute with, the swaps asked as one
  // chain in the order they would be sent so each meets the state the earlier ones leave. The tray
  // is asked about the plan as staged; the preview about the plan as it would stand if the bench
  // player under the pointer were pressed (his swap takes the place of an earlier one for the same
  // starter, as `stageSwap` puts it). Two questions, so a preview never changes a line of the tray.
  const previewPair = selected && incoming ? { offId: selected.id, onId: incoming.id } : null;
  const roleAfterPlan = useRolesAfterComingOn(stagedSwaps(plan), revision);
  const roleAfterPreview = useRolesAfterComingOn(
    previewPair ? stagedSwaps(stageSwap(plan, previewPair.offId, previewPair.onId, subsLeft)) : [],
    revision,
  );
  const lineRankOf = (position: string) => positions.lineRankOf(position);

  const lines = buildTrayLines({
    plan,
    players: everyone,
    numberOf,
    conditionOf,
    roleAfter: roleAfterPlan,
    lineRankOf,
    t: (key, options) => String(t(key, options)),
  });

  function chooseBench(onId: string) {
    if (selectedId === null) return;
    staged.stageSwap(selectedId, onId, subsLeft);
    setSelectedId(null);
    setPreviewId(null);
    focusStarterRow(panel, selectedId);
  }

  const tabs = [
    { id: "players", label: t("substitutions.tabPlayers") },
    { id: "shape", label: t("substitutions.tabShape") },
  ];

  return (
    <Dialog
      label={t("match.substitutions")}
      // A close is not asked for while a confirmation is in flight: it would not stop the sending.
      onClose={staged.busy ? undefined : staged.requestClose}
      dismissOnBackdrop
      busy={staged.busy}
      className="flex max-h-full w-full max-w-6xl flex-col overflow-hidden rounded-xl"
    >
      <header className="flex shrink-0 items-center gap-3 border-b border-line px-4 py-2">
        <RefreshCw aria-hidden="true" className="size-5 text-fg-muted" />
        <h2 className="font-heading text-heading font-semibold uppercase tracking-label">
          {t("match.substitutions")}
        </h2>
        <span className="rounded-full bg-hover px-2 text-caption font-semibold">
          {t("match.subsUsed", { used: view.subsMade, max: snapshot.max_subs })}
        </span>
        <span className="flex-1" />
        <Tabs
          idPrefix={ids}
          label={t("match.substitutions")}
          tabs={tabs}
          selectedId={tab}
          onSelect={(id) => setTab(id === "shape" ? "shape" : "players")}
        />
        <DialogCloseButton onClose={staged.requestClose} disabled={staged.busy} />
      </header>

      <div ref={setPanel} className="@container flex min-h-0 flex-1 flex-col gap-3 bg-page p-3">
        <TabPanel
          idPrefix={ids}
          tabId="players"
          hidden={tab !== "players"}
          className="flex min-h-0 flex-1"
        >
          <PlayersTab
            view={view}
            sentOff={snapshot.sent_off}
            injuredOff={snapshot.injured_off}
            conditionOf={conditionOf}
            moraleOf={moraleOf}
            numberOf={numberOf}
            comingOn={comingOn}
            stagedOnIds={new Set(swaps.map((change) => change.onId))}
            substitutedOffIds={substitutedOffIds}
            selectedId={selectedId}
            onSelect={setSelectedId}
            canChoose={canChoose}
            blockedReason={noneLeft ? t("substitutions.noSubsLeft") : undefined}
            onChoose={chooseBench}
            onPreview={setPreviewId}
            selected={selected}
            incoming={incoming}
            roleAfter={
              selected && incoming ? roleAfterPreview(selected.id, incoming.id) : undefined
            }
            otherLine={
              selected && incoming
                ? lineRankOf(selected.position) !== lineRankOf(incoming.position)
                : false
            }
            selectedRole={selected ? (stagedRoleOf(plan, selected.id) ?? selected.role) : ""}
            selectedComingOff={selectedComingOff}
            locked={staged.busy}
            onRole={(role) =>
              selected && staged.stageRole(selected.id, role, selected.role as PlayerRole)
            }
          />
        </TabPanel>
        <TabPanel
          idPrefix={ids}
          tabId="shape"
          hidden={tab !== "shape"}
          className="flex min-h-0 flex-1"
        >
          <ShapeTab
            snapshot={snapshot}
            side={side}
            players={view.team.players}
            plan={plan}
            admittedRoles={view.admittedRoles}
            locked={staged.busy}
            onFormationChange={onFormationChange}
            onPlayStyleChange={onPlayStyleChange}
            shapeFailure={shapeFailure}
            onRole={(player, role) => staged.stageRole(player.id, role, player.role as PlayerRole)}
          />
        </TabPanel>
        <ChangesTray
          lines={lines}
          substitutionsLeft={Math.max(0, subsLeft - swapsStaged(plan))}
          outcome={staged.outcome}
          busy={staged.busy}
          confirmBlocked={formationPending}
          leaving={staged.leaving}
          onUnstage={staged.unstage}
          onConfirm={staged.confirm}
          onDiscardAll={staged.discardAll}
          onLeaveConfirm={staged.confirm}
          onLeaveDiscard={staged.discardAndClose}
          onLeaveKeep={staged.keepEditing}
        />
      </div>
    </Dialog>
  );
}
