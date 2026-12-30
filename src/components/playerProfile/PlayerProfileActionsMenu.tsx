import { useRef, useState } from "react";
import { useFetchedSquad } from "../../hooks/useFetchedSquad";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { useClubLineup } from "../../hooks/useTacticsLineupProjection";
import { ChevronDown, Repeat, RotateCcw, TimerOff, Trash2, Users } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { GamePlayerData, GameStateData } from "../../store/gameStore";
import type { ContractRiskLevel } from "../../lib/contractUtils";
import { knownPlayers } from "../../lib/playerKnowledge";
import ContextMenu, { type ContextMenuHandle, type ContextMenuItem } from "../ContextMenu";
import {
  buildDelegateToYouthAcademyMenuItem,
  buildDividerMenuItem,
  buildMakeTransferBidMenuItem,
  buildOfferFreeAgentContractMenuItem,
  buildToggleLoanListMenuItem,
  buildToggleTransferListMenuItem,
} from "../playerActions/playerContextMenuItems";
import {
  buildDemoteFromStartingXi,
  buildPromoteToStartingXi,
  startingXiIdsOf,
} from "../squad/SquadTab.helpers";
import {
  canDelegateToYouthAcademy,
  isMatchDayEligible,
  isRuledOutOfMatchDay,
} from "../../lib/playerSquad";
import { setPlayerSquadRole, setStartingXi } from "../../services/squadService";
import { toggleLoanList, toggleTransferList } from "../../services/transfersService";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { Button } from "../ui";
import { terminationBlockedBy } from "./PlayerProfile.contract";

interface PlayerProfileActionsMenuProps {
  player: GamePlayerData;
  gameState: GameStateData;
  isManagerOwnedProfile: boolean;
  isFreeAgent: boolean;
  hasLetExpireIntent: boolean;
  contractRiskLevel: ContractRiskLevel;
  actionSubmitting: boolean;
  onGameUpdate: (game: GameStateData) => void;
  onOpenRenewal: () => void;
  onMarkLetExpire: () => void;
  onClearLetExpire: () => void;
  onOpenTermination: () => void;
  onOpenBid: () => void;
  onOpenFreeAgentContract: () => void;
  onError: (message: string) => void;
}

/**
 * "Actions" dropdown on the player profile. Reuses the shared player
 * context-menu builders so the profile offers the same management
 * actions as the squad roster (contract, market listing, squad
 * planning, youth delegation) and the transfer surfaces (bid, free
 * agent offer) without leaving the page.
 */
export default function PlayerProfileActionsMenu({
  player,
  gameState,
  isManagerOwnedProfile,
  isFreeAgent,
  hasLetExpireIntent,
  contractRiskLevel,
  actionSubmitting,
  onGameUpdate,
  onOpenRenewal,
  onMarkLetExpire,
  onClearLetExpire,
  onOpenTermination,
  onOpenBid,
  onOpenFreeAgentContract,
  onError,
}: PlayerProfileActionsMenuProps) {
  const { t } = useTranslation();
  const positionTable = usePositionTable();
  // The squad's match-day eligibility is the backend's, from get_squad (raw game players carry
  // none), and a lineup is only saved from it once it has answered for this revision.
  const [fetchedSquad, , squadAnswered] = useFetchedSquad(
    gameState.manager.team_id ?? null,
    gameState.clock?.current_date ?? "",
    gameState,
  );
  // The club's slots as the backend has them: the one lineup every screen shares.
  const lineupAnswer = useClubLineup(gameState);
  const backendLineup = lineupAnswer.lineup;
  // A lineup change is worked out from the club's slots, so it waits for the backend's lineup too:
  // the formation's own positions would put a player into an unmoved slot.
  const lineupReady = positionTable.loaded && squadAnswered && lineupAnswer.loaded;
  const menuRef = useRef<ContextMenuHandle>(null);
  const [mutationPending, setMutationPending] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);

  // No management action applies to a retired player, regardless of
  // which club last held their contract.
  if (player.retired) {
    return null;
  }

  const managerTeamId = gameState.manager.team_id;
  const managerTeam = gameState.teams.find((team) => team.id === managerTeamId);
  const actionBusy = mutationPending || actionSubmitting;

  const runMutation = async (mutation: () => Promise<GameStateData>): Promise<void> => {
    setMutationPending(true);
    try {
      onGameUpdate(await mutation());
    } catch (error) {
      onError(resolveTranslatedErrorMessage(error));
    } finally {
      setMutationPending(false);
    }
  };

  const items: ContextMenuItem[] = [];

  // Squad planning only applies while the player is actually in the
  // manager's squad (not loaned out elsewhere).
  const isInManagerSquad = isManagerOwnedProfile && managerTeam && player.team_id === managerTeamId;

  if (isInManagerSquad) {
    const roster =
      fetchedSquad ??
      knownPlayers(gameState.players.filter((candidate) => candidate.team_id === managerTeamId));
    const available = roster.filter(isMatchDayEligible);
    // The XI is drawn from everyone not ruled out, so it shows before get_squad answers; only the
    // strict pool above feeds a lineup change.
    const drawable = roster.filter((candidate) => !isRuledOutOfMatchDay(candidate));
    const formation = managerTeam.formation || "4-4-2";
    const startingXiIds = startingXiIdsOf(
      backendLineup,
      formation,
      managerTeam.starting_xi_ids ?? [],
      drawable,
    );
    const inXI = startingXiIds.includes(player.id);
    const playersById = new Map(available.map((candidate) => [candidate.id, candidate]));

    const persistStartingXi = (nextXiIds: string[] | null): void => {
      // Nothing is saved from a lineup worked out before the position table has loaded or from a
      // squad the backend has not answered for this revision.
      if (!lineupReady || !nextXiIds || nextXiIds.join(",") === startingXiIds.join(",")) {
        return;
      }
      void runMutation(() => setStartingXi(nextXiIds));
    };

    items.push(
      inXI
        ? {
            label: t("squad.sendToBench"),
            icon: <RotateCcw className="w-4 h-4" />,
            disabled:
              !lineupReady ||
              actionBusy ||
              available.filter((candidate) => !startingXiIds.includes(candidate.id)).length === 0,
            onClick: () =>
              persistStartingXi(
                buildDemoteFromStartingXi(
                  startingXiIds,
                  available,
                  formation,
                  player.id,
                  positionTable,
                  undefined,
                  backendLineup,
                ),
              ),
          }
        : {
            label: t("squad.makeStarter"),
            icon: <Users className="w-4 h-4" />,
            disabled: !lineupReady || actionBusy || Boolean(player.injury),
            onClick: () =>
              persistStartingXi(
                buildPromoteToStartingXi(
                  startingXiIds,
                  playersById,
                  formation,
                  player.id,
                  positionTable,
                  undefined,
                  backendLineup,
                ),
              ),
          },
      buildDividerMenuItem(),
    );
  }

  if (isManagerOwnedProfile) {
    items.push(
      {
        label: t("common.renewContract"),
        icon: <Repeat className="w-4 h-4" />,
        urgent: contractRiskLevel !== "stable",
        disabled: !player.contract_end,
        onClick: onOpenRenewal,
      },
      hasLetExpireIntent
        ? {
            label: t("playerProfile.reopenContractTalks"),
            icon: <RotateCcw className="w-4 h-4" />,
            disabled: !player.contract_end || actionSubmitting,
            onClick: onClearLetExpire,
          }
        : {
            label: t("playerProfile.letContractExpire"),
            icon: <TimerOff className="w-4 h-4" />,
            disabled: !player.contract_end || actionSubmitting,
            onClick: onMarkLetExpire,
          },
      {
        label: t("playerProfile.terminateContract"),
        icon: <Trash2 className="w-4 h-4" />,
        danger: true,
        disabled: terminationBlockedBy(player) !== null,
        onClick: onOpenTermination,
      },
      buildDividerMenuItem(),
      {
        ...buildToggleTransferListMenuItem(t, player.transfer_listed, () => {
          void runMutation(() => toggleTransferList(player.id));
        }),
        disabled: actionBusy,
      },
      {
        ...buildToggleLoanListMenuItem(t, player.loan_listed, () => {
          void runMutation(() => toggleLoanList(player.id));
        }),
        disabled: actionBusy,
      },
    );

    // The age verdict is on the squad projection; the profile's player carries none.
    const squadRow = fetchedSquad?.find((candidate) => candidate.id === player.id);
    if (
      canDelegateToYouthAcademy({
        squad_role: player.squad_role,
        youth_age_eligible: squadRow?.youth_age_eligible,
      })
    ) {
      items.push({
        ...buildDelegateToYouthAcademyMenuItem(t, () => {
          void runMutation(() => setPlayerSquadRole(player.id, "Youth"));
        }),
        disabled: actionBusy,
      });
    }
  } else if (managerTeamId) {
    if (isFreeAgent) {
      items.push(buildOfferFreeAgentContractMenuItem(t, onOpenFreeAgentContract));
    } else {
      items.push(buildMakeTransferBidMenuItem(t, onOpenBid));
    }
  }

  if (items.length === 0) {
    return null;
  }

  return (
    <ContextMenu ref={menuRef} items={items} onOpenChange={setMenuOpen}>
      <Button
        size="sm"
        variant="outline"
        onClick={(event) => {
          event.stopPropagation();
          const rect = event.currentTarget.getBoundingClientRect();
          menuRef.current?.open(rect.left, rect.bottom + 4);
        }}
        aria-label={t("common.playerActions", { name: player.match_name })}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
      >
        {t("common.actions")}
        <ChevronDown className="w-4 h-4 ml-1" />
      </Button>
    </ContextMenu>
  );
}
