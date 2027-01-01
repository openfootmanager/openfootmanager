import type { TFunction } from "i18next";
import { AlertTriangle, Repeat, RotateCcw, TimerOff, Trash2, Users } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { ContractRiskLevel } from "../../lib/contractUtils";
import { resolveInjuryName } from "../../lib/injury";
import { canDelegateToYouthAcademy, isMatchDayEligible } from "../../lib/playerSquad";
import { clearContractExitIntent, setContractExitIntent } from "../../services/contractService";
import { benchStarter, setPlayerSquadRole, setStartingXi } from "../../services/squadService";
import { toggleLoanList, toggleTransferList } from "../../services/transfersService";
import type { GameStateData, PlayerData, PlayerSelectionOptions } from "../../store/gameStore";
import { resolveBackendError } from "../../utils/backendI18n";
import type { useSquadRosterLineup } from "./SquadRosterView.lineup";
import type { ContextMenuItem } from "../ContextMenu";
import {
  buildDelegateToYouthAcademyMenuItem,
  buildDividerMenuItem,
  buildToggleLoanListMenuItem,
  buildToggleTransferListMenuItem,
  buildViewProfileMenuItem,
} from "../playerActions/playerContextMenuItems";

interface SquadRowMenuContext {
  t: TFunction;
  inStartingXi: boolean;
  /** Someone fit is on the bench to take a starter's place. */
  canBench: boolean;
  contractRisk: ContractRiskLevel;
  /**
   * The backend's position table and familiarity have loaded and the squad has answered for this
   * revision: a lineup can be graded, and a change is not made without all three.
   */
  lineupReady: boolean;
  /** A contract action for this player is on its way to the backend. */
  contractActionPending: boolean;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
  onMutationComplete?: (game: GameStateData) => void;
  updateSquadPlanning: (playerId: string, action: "promote" | "demote") => Promise<void>;
  updateContractExitIntent: (playerId: string, shouldLetExpire: boolean) => Promise<void>;
  /** A market or squad-role action failed: the backend's error, shown under the roster. */
  onActionError: (error: unknown) => void;
}

export function useSquadPlayerActions(
  lineup: Pick<
    ReturnType<typeof useSquadRosterLineup>,
    "canChangeLineup" | "planPromotion" | "isStarter" | "benchHasCover"
  >,
  riskLevelOf: (playerId: string) => ContractRiskLevel,
  onSelectPlayer: SquadRowMenuContext["onSelectPlayer"],
  onMutationComplete?: SquadRowMenuContext["onMutationComplete"],
) {
  const { t } = useTranslation();
  const [contractActionPlayerId, setContractActionPlayerId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const onActionError = (error: unknown) => setActionError(resolveBackendError(error));

  // Success clears the last failure even when it came from a different player's menu.
  const completeMutation = (game: GameStateData) => {
    setActionError(null);
    onMutationComplete?.(game);
  };

  const updateContractExitIntent = async (
    playerId: string,
    shouldLetExpire: boolean,
  ): Promise<void> => {
    setContractActionPlayerId(playerId);
    setActionError(null);

    try {
      const result = shouldLetExpire
        ? await setContractExitIntent(playerId, "manager_squad_action")
        : await clearContractExitIntent(playerId);
      completeMutation(result.game);
    } catch (error) {
      onActionError(error);
    } finally {
      setContractActionPlayerId(null);
    }
  };

  const updateSquadPlanning = async (playerId: string, action: "promote" | "demote") => {
    if (!lineup.canChangeLineup) return;
    const nextXiIds = action === "promote" ? lineup.planPromotion(playerId) : null;
    if (action === "promote" && !nextXiIds) return;

    try {
      completeMutation(await (nextXiIds ? setStartingXi(nextXiIds) : benchStarter(playerId)));
    } catch (error) {
      onActionError(error);
    }
  };

  const menuItemsFor = (player: PlayerData) =>
    squadRowMenuItems(player, {
      t,
      inStartingXi: lineup.isStarter(player),
      canBench: lineup.benchHasCover,
      contractRisk: riskLevelOf(player.id),
      contractActionPending: contractActionPlayerId === player.id,
      onSelectPlayer,
      onMutationComplete: completeMutation,
      lineupReady: lineup.canChangeLineup,
      updateSquadPlanning,
      updateContractExitIntent,
      onActionError,
    });

  return { menuItemsFor, actionError };
}

/** What a roster row's menu offers: the injury, the profile, the XI, the contract, the market. */
function squadRowMenuItems(player: PlayerData, context: SquadRowMenuContext): ContextMenuItem[] {
  const { t, onSelectPlayer, onMutationComplete } = context;
  const hasLetExpireIntent = player.morale_core?.renewal_state?.exit_intent?.kind === "let_expire";

  return [
    ...(player.injury
      ? [
          {
            type: "label" as const,
            label: `${resolveInjuryName(player.injury.name, t)} — ${t("playerProfile.injuryDaysShort", { count: player.injury.days_remaining })}`,
            icon: <AlertTriangle className="w-3.5 h-3.5" />,
          },
          buildDividerMenuItem(),
        ]
      : []),
    buildViewProfileMenuItem(t, () => onSelectPlayer(player.id)),
    context.inStartingXi
      ? {
          label: t("squad.sendToBench"),
          icon: <RotateCcw className="w-4 h-4" />,
          disabled: !context.lineupReady || !context.canBench,
          onClick: () => {
            void context.updateSquadPlanning(player.id, "demote");
          },
        }
      : {
          label: t("squad.makeStarter"),
          icon: <Users className="w-4 h-4" />,
          disabled: !context.lineupReady || !isMatchDayEligible(player),
          onClick: () => {
            void context.updateSquadPlanning(player.id, "promote");
          },
        },
    buildDividerMenuItem(),
    {
      label: t("common.renewContract"),
      icon: <Repeat className="w-4 h-4" />,
      urgent: context.contractRisk !== "stable",
      disabled: !player.contract_end,
      onClick: () => onSelectPlayer(player.id, { openRenewal: true }),
    },
    hasLetExpireIntent
      ? {
          label: t("playerProfile.reopenContractTalks"),
          icon: <RotateCcw className="w-4 h-4" />,
          disabled: !player.contract_end || context.contractActionPending,
          onClick: () => {
            void context.updateContractExitIntent(player.id, false);
          },
        }
      : {
          label: t("playerProfile.letContractExpire"),
          icon: <TimerOff className="w-4 h-4" />,
          disabled: !player.contract_end || context.contractActionPending,
          onClick: () => {
            void context.updateContractExitIntent(player.id, true);
          },
        },
    {
      label: t("playerProfile.terminateContract"),
      icon: <Trash2 className="w-4 h-4" />,
      danger: true,
      disabled: !player.contract_end,
      onClick: () => onSelectPlayer(player.id, { openTermination: true }),
    },
    buildDividerMenuItem(),
    buildToggleTransferListMenuItem(t, player.transfer_listed, async () => {
      try {
        const updated = await toggleTransferList(player.id);
        onMutationComplete?.(updated);
      } catch (error) {
        context.onActionError(error);
      }
    }),
    buildToggleLoanListMenuItem(t, player.loan_listed, async () => {
      try {
        const updated = await toggleLoanList(player.id);
        onMutationComplete?.(updated);
      } catch (error) {
        context.onActionError(error);
      }
    }),
    ...(canDelegateToYouthAcademy(player)
      ? [
          buildDelegateToYouthAcademyMenuItem(t, async () => {
            try {
              const updated = await setPlayerSquadRole(player.id, "Youth");
              onMutationComplete?.(updated);
            } catch (error) {
              context.onActionError(error);
            }
          }),
        ]
      : []),
  ];
}
