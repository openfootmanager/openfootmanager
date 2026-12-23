// The Shape tab: formation and play style, which take effect at once, and a role for each starter,
// which is staged like a swap.
import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerRole } from "../../../store/types";
import { translatePositionAbbreviation } from "../../squad/SquadTab.helpers";
import { SegmentedControl, Select } from "../../ui";
import { ShapeFailure } from "../ShapeFailure";
import { FORMATIONS, PLAY_STYLES, type EnginePlayerData, type MatchSnapshot } from "../types";
import { RoleSelect } from "./RoleSelect";
import { type StagedPlan, stagedRoleOf } from "./stagedChanges";

export interface ShapeTabProps {
  snapshot: MatchSnapshot;
  side: "Home" | "Away";
  players: EnginePlayerData[];
  plan: StagedPlan;
  /** The roles the slot each starter stands in admits, by player id. */
  admittedRoles: Record<string, PlayerRole[]>;
  /**
   * A confirmation is in flight: no role can be staged and the shape cannot change until the
   * engine has answered, since a formation that moved a starter would refuse a role staged for him.
   */
  locked: boolean;
  onFormationChange: (formation: string) => void;
  onPlayStyleChange: (playStyle: string) => void;
  shapeFailure: string | null;
  onRole: (player: EnginePlayerData, role: PlayerRole) => void;
}

export function ShapeTab({
  snapshot,
  side,
  players,
  plan,
  admittedRoles,
  locked,
  onFormationChange,
  onPlayStyleChange,
  shapeFailure,
  onRole,
}: ShapeTabProps) {
  const { t } = useTranslation();
  const labelId = useId();
  const team = side === "Home" ? snapshot.home_team : snapshot.away_team;
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto rounded-xl border border-line bg-panel p-3">
      <div className="flex flex-wrap items-center gap-3">
        <Select
          selectSize="sm"
          value={team.formation}
          disabled={locked}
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
          disabled={locked}
          onChange={onPlayStyleChange}
          options={PLAY_STYLES.map((style) => ({
            value: style,
            label: t(`common.playStyles.${style}`, { defaultValue: style }),
          }))}
        />
        <span className="text-caption text-fg-subtle">{t("substitutions.appliesNow")}</span>
      </div>
      <ShapeFailure failure={shapeFailure} />
      <ul className="grid gap-2 @5xl:grid-cols-2">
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
                admitted={admittedRoles[player.id] ?? []}
                engineRole={player.role}
                role={role}
                disabled={comingOff || locked}
                disabledReason={comingOff ? t("substitutions.roleComingOff") : undefined}
                onRole={(next) => onRole(player, next)}
              />
            </li>
          );
        })}
      </ul>
    </div>
  );
}
