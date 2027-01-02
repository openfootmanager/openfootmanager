// The chosen starter, and the bench player under the pointer: what a swap would trade, in facts
// (condition, overall, morale, a card, a knock), the role the engine says the substitute would have,
// and the starter's own role. Nothing here decides; the screen hands it the backend's figures.
import { useId } from "react";
import { useTranslation } from "react-i18next";

import type { ConditionStatus, PlayerRole } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import { RoleSelect } from "./RoleSelect";
import type { SideView } from "./sideView";
import { useMoraleFact } from "./useMoraleFact";
import { conditionWords } from "./trayLines";

export interface PlayerFactsSources {
  view: SideView;
  injuredOff: readonly string[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  moraleOf: (playerId: string) => number | undefined;
  numberOf: (playerId: string) => number | null | undefined;
}

/** One player and what is known of him now, in one line. */
function PlayerFacts({
  player,
  sources,
}: {
  player: EnginePlayerData;
  sources: PlayerFactsSources;
}) {
  const { t } = useTranslation();
  const { view, injuredOff, conditionOf, moraleOf, numberOf } = sources;
  const number = numberOf(player.id);
  const moraleFact = useMoraleFact();
  const morale = moraleFact(moraleOf(player.id));
  const isInjuredOff = injuredOff.includes(player.id);
  const knock = isInjuredOff ? undefined : view.knocks[player.id];
  const facts = [
    conditionWords(conditionOf(player.id), player.condition),
    t("common.overallRating", { value: Math.round(player.ovr) }),
    (view.yellows[player.id] ?? 0) > 0 ? t("match.eventTypes.YellowCard") : "",
    knock === undefined ? "" : t("substitutions.knockAt", { minute: knock }),
    isInjuredOff ? t("match.eventTypes.Injury") : "",
  ].filter((fact) => fact !== "");
  return (
    <div className="flex min-w-0 max-w-full items-baseline gap-2">
      <span className="min-w-0 truncate font-semibold">
        {number == null ? player.name : `#${number} ${player.name}`}
      </span>
      <span className="truncate text-caption text-fg-muted" title={facts.join(" · ")}>
        {facts.join(" · ")}
      </span>
      {morale && (
        <span
          className={`shrink-0 text-caption ${morale.className}`}
          role="img"
          title={morale.text}
          aria-label={morale.text}
        >
          {morale.text}
        </span>
      )}
    </div>
  );
}

export interface SwapPreviewProps {
  selected: EnginePlayerData;
  /** The roles the slot the starter stands in admits. */
  admittedRoles: readonly PlayerRole[];
  /** The bench player under the pointer or the focus, if any. */
  incoming: EnginePlayerData | undefined;
  sources: PlayerFactsSources;
  /** The role the engine says `incoming` would have on coming on for `selected`. */
  roleAfter: PlayerRole | undefined;
  /** Whether the bench player and the starter are on different lines, by the backend's table. */
  otherLine: boolean;
  /** The role staged for the starter, if any, else the one he has. */
  role: string;
  comingOff: boolean;
  /** A confirmation is in flight: the plan cannot change until the engine has answered. */
  locked: boolean;
  onRole: (role: PlayerRole) => void;
}

export function SwapPreview({
  selected,
  admittedRoles,
  incoming,
  sources,
  roleAfter,
  otherLine,
  role,
  comingOff,
  locked,
  onRole,
}: SwapPreviewProps) {
  const { t } = useTranslation();
  const roleId = useId();
  const swapFacts = [
    otherLine ? t("substitutions.otherLine") : "",
    roleAfter
      ? t("substitutions.roleOnComingOn", { role: t(`tactics.playerRoles.${roleAfter}`) })
      : "",
  ].filter((fact) => fact !== "");
  return (
    <section
      aria-label={t("substitutions.previewTitle")}
      className="col-span-full flex shrink-0 flex-wrap items-baseline gap-x-4 gap-y-1 rounded-xl border border-line bg-panel px-3 py-2 text-body"
    >
      <PlayerFacts player={selected} sources={sources} />
      {incoming ? (
        <>
          <span aria-hidden="true" className="text-caption text-fg-subtle">
            →
          </span>
          <PlayerFacts player={incoming} sources={sources} />
          {swapFacts.length > 0 ? (
            <span className="text-caption font-semibold text-fg-muted">
              {swapFacts.join(" · ")}
            </span>
          ) : null}
        </>
      ) : null}
      <label htmlFor={roleId} className="ml-auto flex items-center gap-2">
        <span className="text-caption text-fg-muted">
          {t("match.roleFor", { player: selected.name })}
        </span>
        <RoleSelect
          id={roleId}
          player={selected}
          admitted={admittedRoles}
          engineRole={selected.role}
          role={role}
          disabled={comingOff || locked}
          disabledReason={comingOff ? t("substitutions.roleComingOff") : undefined}
          onRole={onRole}
        />
      </label>
    </section>
  );
}
