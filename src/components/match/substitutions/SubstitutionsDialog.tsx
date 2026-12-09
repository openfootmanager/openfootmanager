// The substitutions dialog: the pitch, the two tables and the tray, in one modal.
//
// A swap or a role is staged here and reaches the engine only when it is confirmed, in the order it
// was staged; leaving with something staged asks first. A formation or a play style is not staged:
// it takes effect at once, and the Shape tab says so. The pitch and both tables read the same
// selection, and every figure's band and tone comes from the backend.
import { RefreshCw } from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { getRoleOptions } from "../../../lib/playerRoles";
import type { ConditionStatus, PlayerRole } from "../../../store/types";
import { resolveBackendText } from "../../../utils/backendI18n";
import { translatePositionAbbreviation } from "../../squad/SquadTab.helpers";
import { Dialog, DialogCloseButton, SegmentedControl, Select, TabPanel, Tabs } from "../../ui";
import { ShapeFailure } from "../ShapeFailure";
import { FORMATIONS, type EnginePlayerData, type MatchSnapshot } from "../types";
import { ChangesTray, type TrayLine } from "./ChangesTray";
import { confirmChanges, type ConfirmOutcome } from "./confirmChanges";
import { BenchTable, XiTable } from "./PlayerTables";
import {
  EMPTY_PLAN,
  hasUnconfirmed,
  stageRole,
  stagedRoleOf,
  stageSwap,
  swapsStaged,
  unstage,
  type StagedChange,
  type StagedPlan,
} from "./stagedChanges";
import { knockMinutes } from "./knocks";
import { SubsPitch } from "./SubsPitch";

const PLAY_STYLES = [
  "Balanced",
  "Attacking",
  "Defensive",
  "Possession",
  "Counter",
  "HighPress",
] as const;

export interface SubstitutionsDialogProps {
  snapshot: MatchSnapshot;
  side: "Home" | "Away";
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  /** Hears every snapshot the engine answers a confirmed change with, as it happens. */
  onSnapshot: (snapshot: MatchSnapshot) => void;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  /** The engine's refusal of the last formation or play style change, if it refused. */
  shapeFailure: string | null;
  onClose: () => void;
}

/** What a side of the snapshot holds: its eleven, its bench and the figures about them. */
function sideOf(snapshot: MatchSnapshot, side: "Home" | "Away") {
  const home = side === "Home";
  const team = home ? snapshot.home_team : snapshot.away_team;
  const playerIds = new Set([
    ...team.players.map((player) => player.id),
    ...(home ? snapshot.home_bench : snapshot.away_bench).map((player) => player.id),
  ]);
  const knocks = knockMinutes(snapshot.events, playerIds);
  return {
    team,
    bench: home ? snapshot.home_bench : snapshot.away_bench,
    yellows: home ? snapshot.home_yellows : snapshot.away_yellows,
    subsMade: home ? snapshot.home_subs_made : snapshot.away_subs_made,
    knocks,
  };
}

export function SubstitutionsDialog({
  snapshot,
  side,
  conditionOf,
  numberOf,
  onSnapshot,
  onFormationChange,
  onPlayStyleChange,
  shapeFailure,
  onClose,
}: SubstitutionsDialogProps) {
  const { t } = useTranslation();
  const ids = useId();
  const mine = sideOf(snapshot, side);
  const [plan, setPlan] = useState<StagedPlan>(EMPTY_PLAN);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [previewId, setPreviewId] = useState<string | null>(null);
  const [tab, setTab] = useState<"players" | "shape">("players");
  const [leaving, setLeaving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<ConfirmOutcome | null>(null);

  const everyone = useMemo(
    () =>
      new Map<string, EnginePlayerData>(
        [...mine.team.players, ...mine.bench].map((p) => [p.id, p]),
      ),
    [mine.team.players, mine.bench],
  );
  const substitutedOffIds = useMemo(
    () => new Set(snapshot.substitutions.map((record) => record.player_off_id)),
    [snapshot.substitutions],
  );
  const subsLeft = Math.max(0, snapshot.max_subs - mine.subsMade);
  const swaps = plan.filter(
    (change): change is Extract<StagedChange, { kind: "swap" }> => change.kind === "swap",
  );
  const stagedOnIds = new Set(swaps.map((change) => change.onId));
  const comingOn = Object.fromEntries(
    swaps.map((change) => {
      const incoming = everyone.get(change.onId);
      return [change.offId, { name: incoming?.name ?? "", number: numberOf(change.onId) }];
    }),
  );
  const selectedIsComingOff = selectedId !== null && swaps.some((c) => c.offId === selectedId);
  const canChoose = selectedId !== null && (selectedIsComingOff || swapsStaged(plan) < subsLeft);

  const nameOf = (id: string) => {
    const number = numberOf(id);
    return `${number == null ? "" : `#${number} `}${everyone.get(id)?.name ?? ""}`;
  };

  const lines: TrayLine[] = plan.map((change) => {
    if (change.kind === "swap") {
      const off = everyone.get(change.offId);
      const on = everyone.get(change.onId);
      const words = (id: string, player: EnginePlayerData | undefined) => {
        const status = conditionOf(id);
        return `${status ? resolveBackendText(status.label_key, "") : ""} ${Math.round(player?.condition ?? 0)}`.trim();
      };
      const sameLine = off?.position === on?.position;
      return {
        change,
        text: `${nameOf(change.offId)} → ${nameOf(change.onId)}`,
        facts: `${words(change.offId, off)} → ${words(change.onId, on)} · ${
          sameLine ? t("substitutions.lineStays") : t("substitutions.lineResets")
        }`,
      };
    }
    const current = everyone.get(change.playerId)?.role ?? "Standard";
    return {
      change,
      text: `${nameOf(change.playerId)}: ${t(`tactics.playerRoles.${current}`)} → ${t(
        `tactics.playerRoles.${change.role}`,
      )}`,
      facts: "",
    };
  });

  async function confirm() {
    if (busy || plan.length === 0) return;
    setBusy(true);
    const result = await confirmChanges(side, plan, onSnapshot);
    setBusy(false);
    setLeaving(false);
    if (result.remaining.length === 0) {
      setPlan(EMPTY_PLAN);
      setOutcome(null);
      onClose();
      return;
    }
    setPlan(result.remaining);
    setOutcome(result);
  }

  function requestClose() {
    if (hasUnconfirmed(plan)) setLeaving(true);
    else onClose();
  }

  // Ctrl+Enter confirms from anywhere in the dialog; the latest closure is kept in a ref so the
  // listener binds once.
  const confirmRef = useRef(confirm);
  confirmRef.current = confirm;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        void confirmRef.current();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  function chooseBench(onId: string) {
    if (selectedId === null) return;
    setPlan(stageSwap(plan, selectedId, onId, subsLeft));
    setSelectedId(null);
    setOutcome(null);
  }

  const selected = selectedId ? everyone.get(selectedId) : undefined;
  const incoming = previewId ? everyone.get(previewId) : undefined;
  const tabs = [
    { id: "players", label: t("substitutions.tabPlayers") },
    { id: "shape", label: t("substitutions.tabShape") },
  ];

  return (
    <Dialog
      label={t("match.substitutions")}
      onClose={requestClose}
      dismissOnBackdrop
      busy={busy}
      className="@container flex max-h-full w-full max-w-6xl flex-col overflow-hidden rounded-xl"
    >
      <header className="flex shrink-0 items-center gap-3 border-b border-line px-4 py-2">
        <RefreshCw aria-hidden="true" className="size-5 text-fg-muted" />
        <h2 className="font-heading text-heading font-semibold uppercase tracking-label">
          {t("match.substitutions")}
        </h2>
        <span className="rounded-full bg-hover px-2 text-caption font-semibold">
          {t("match.subsUsed", { used: mine.subsMade, max: snapshot.max_subs })}
        </span>
        <span className="flex-1" />
        <Tabs
          idPrefix={ids}
          label={t("match.substitutions")}
          tabs={tabs}
          selectedId={tab}
          onSelect={(id) => setTab(id === "shape" ? "shape" : "players")}
        />
        <DialogCloseButton onClose={requestClose} />
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-3 bg-page p-3">
        <TabPanel
          idPrefix={ids}
          tabId="players"
          hidden={tab !== "players"}
          className="min-h-0 flex-1"
        >
          <div className="grid size-full min-h-0 grid-cols-[14rem_minmax(0,1fr)_minmax(0,1fr)] gap-3 @6xl:grid-cols-[18rem_minmax(0,1fr)_minmax(0,0.85fr)]">
            <div className="min-h-0">
              <SubsPitch
                formation={mine.team.formation}
                players={mine.team.players}
                sentOff={snapshot.sent_off}
                conditionOf={conditionOf}
                yellows={mine.yellows}
                knocks={mine.knocks}
                numberOf={numberOf}
                comingOn={comingOn}
                selectedId={selectedId}
                onSelect={setSelectedId}
              />
            </div>
            <XiTable
              formation={mine.team.formation}
              players={mine.team.players}
              sentOff={snapshot.sent_off}
              conditionOf={conditionOf}
              yellows={mine.yellows}
              knocks={mine.knocks}
              numberOf={numberOf}
              comingOn={comingOn}
              selectedId={selectedId}
              onSelect={setSelectedId}
            />
            <div className="flex min-h-0 flex-col gap-3">
              <BenchTable
                players={mine.bench}
                conditionOf={conditionOf}
                numberOf={numberOf}
                stagedOnIds={stagedOnIds}
                substitutedOffIds={substitutedOffIds}
                canChoose={canChoose}
                blockedReason={
                  subsLeft - swapsStaged(plan) <= 0 && !selectedIsComingOff
                    ? t("substitutions.noSubsLeft")
                    : undefined
                }
                onChoose={chooseBench}
                onPreview={setPreviewId}
              />
              {selected ? (
                <SelectedPanel
                  selected={selected}
                  incoming={incoming}
                  plan={plan}
                  comingOff={selectedIsComingOff}
                  onRole={(role) =>
                    setPlan(stageRole(plan, selected.id, role, selected.role as PlayerRole))
                  }
                />
              ) : null}
            </div>
          </div>
        </TabPanel>
        <TabPanel idPrefix={ids} tabId="shape" hidden={tab !== "shape"} className="min-h-0 flex-1">
          <ShapePanel
            snapshot={snapshot}
            side={side}
            players={mine.team.players}
            plan={plan}
            onFormationChange={onFormationChange}
            onPlayStyleChange={onPlayStyleChange}
            shapeFailure={shapeFailure}
            onRole={(player, role) =>
              setPlan(stageRole(plan, player.id, role, player.role as PlayerRole))
            }
          />
        </TabPanel>
        <ChangesTray
          lines={lines}
          substitutionsLeft={Math.max(0, subsLeft - swapsStaged(plan))}
          outcome={outcome}
          busy={busy}
          leaving={leaving}
          onUnstage={(change: StagedChange) => {
            setPlan(unstage(plan, change));
            setOutcome(null);
          }}
          onConfirm={() => void confirm()}
          onDiscardAll={() => {
            setPlan(EMPTY_PLAN);
            setOutcome(null);
          }}
          onLeaveConfirm={() => void confirm()}
          onLeaveDiscard={onClose}
          onLeaveKeep={() => setLeaving(false)}
        />
      </div>
    </Dialog>
  );
}

/** The chosen starter: the facts of the swap under the pointer, and his role. */
function SelectedPanel({
  selected,
  incoming,
  plan,
  comingOff,
  onRole,
}: {
  selected: EnginePlayerData;
  incoming: EnginePlayerData | undefined;
  plan: StagedPlan;
  comingOff: boolean;
  onRole: (role: PlayerRole) => void;
}) {
  const { t } = useTranslation();
  const roleId = useId();
  const role = stagedRoleOf(plan, selected.id) ?? selected.role;
  return (
    <section
      aria-label={t("substitutions.previewTitle")}
      className="flex flex-col gap-2 rounded-xl border border-line bg-panel p-3 text-body"
    >
      {incoming ? (
        <div className="flex flex-col gap-1">
          <span className="font-semibold">{`${selected.name} → ${incoming.name}`}</span>
          <span className="text-caption text-fg-muted">
            {`${t("common.ovr")} ${Math.round(selected.ovr)} → ${Math.round(incoming.ovr)}`}
          </span>
          <span className="text-caption text-fg-muted">
            {`${t("substitutions.lineLabel")}: `}
            <span className="font-semibold">
              {selected.position === incoming.position
                ? t("substitutions.lineStays")
                : t("substitutions.lineResets")}
            </span>
          </span>
        </div>
      ) : null}
      <label htmlFor={roleId} className="flex items-center gap-2">
        <span className="text-caption text-fg-muted">
          {t("match.roleFor", { player: selected.name })}
        </span>
        <RoleSelect
          id={roleId}
          player={selected}
          role={role}
          disabled={comingOff}
          onRole={onRole}
        />
      </label>
    </section>
  );
}

/** Formation and play style, applied at once, and a role for each player, staged like a swap. */
function ShapePanel({
  snapshot,
  side,
  players,
  plan,
  onFormationChange,
  onPlayStyleChange,
  shapeFailure,
  onRole,
}: {
  snapshot: MatchSnapshot;
  side: "Home" | "Away";
  players: EnginePlayerData[];
  plan: StagedPlan;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  shapeFailure: string | null;
  onRole: (player: EnginePlayerData, role: PlayerRole) => void;
}) {
  const { t } = useTranslation();
  const labelId = useId();
  const team = side === "Home" ? snapshot.home_team : snapshot.away_team;
  return (
    <div className="flex size-full min-h-0 flex-col gap-3 overflow-y-auto rounded-xl border border-line bg-panel p-3">
      <div className="flex flex-wrap items-center gap-3">
        <Select
          selectSize="sm"
          value={team.formation}
          onChange={(event) => onFormationChange(event.target.value)}
          aria-label={t("tactics.formation")}
        >
          {FORMATIONS.map((formation) => (
            <option key={formation} value={formation}>
              {formation}
            </option>
          ))}
        </Select>
        <span id={labelId} className="text-caption text-fg-muted">
          {t("tactics.playStyle")}
        </span>
        <SegmentedControl
          labelledBy={labelId}
          emphasis="strong"
          value={team.play_style}
          onChange={onPlayStyleChange}
          options={PLAY_STYLES.map((style) => ({
            value: style,
            label: t(`common.playStyles.${style}`, { defaultValue: style }),
          }))}
        />
        <span className="text-caption text-fg-subtle">{t("substitutions.appliesNow")}</span>
      </div>
      <ShapeFailure failure={shapeFailure} />
      <ul className="grid gap-2 @6xl:grid-cols-2">
        {players.map((player) => {
          const comingOff = plan.some((c) => c.kind === "swap" && c.offId === player.id);
          const role = stagedRoleOf(plan, player.id) ?? player.role;
          return (
            <li key={player.id} className="flex items-center justify-between gap-2 text-body">
              <span className="min-w-0 truncate">
                <span className="mr-2 font-heading text-fg-subtle">
                  {translatePositionAbbreviation(t, player.position)}
                </span>
                {player.name}
              </span>
              <RoleSelect
                player={player}
                role={role}
                disabled={comingOff}
                onRole={(next) => onRole(player, next)}
              />
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** A player's role as a select: the roles his position takes, the one he has among them. */
function RoleSelect({
  id,
  player,
  role,
  disabled,
  onRole,
}: {
  id?: string;
  player: EnginePlayerData;
  role: string;
  disabled: boolean;
  onRole: (role: PlayerRole) => void;
}) {
  const { t } = useTranslation();
  const options = getRoleOptions(player.position, role);
  return (
    <Select
      id={id}
      selectSize="xs"
      value={role}
      disabled={disabled}
      title={disabled ? t("substitutions.roleComingOff") : undefined}
      onChange={(event) => {
        const chosen = options.find((option) => option === event.target.value);
        if (chosen) onRole(chosen);
      }}
      aria-label={t("match.roleFor", { player: player.name })}
    >
      {options.map((option) => (
        <option key={option} value={option}>
          {t(`tactics.playerRoles.${option}`)}
        </option>
      ))}
    </Select>
  );
}
