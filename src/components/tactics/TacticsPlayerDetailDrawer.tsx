import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import { getRoleOptions } from "../../lib/playerRoles";
import type { PlayerData, TeamMatchRolesData } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import { Button, Dialog, DialogCloseButton, Select } from "../ui";
import PlayerAttributes from "./PlayerAttributes";

interface TacticsPlayerDetailDrawerProps {
  player: PlayerData;
  /** 该球员所在槽位的位置（决定可选战术角色）。 */
  position: string;
  role: string | null;
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  matchRoles?: TeamMatchRolesData;
  onAssignMatchRole: (role: keyof TeamMatchRolesData, playerId: string) => void;
  onPromote: (playerId: string) => void;
  onDemote: (playerId: string) => void;
  onAssignBestFit: (playerId: string) => void;
  onOpenProfile: (playerId: string) => void;
  onClose: () => void;
  canPromote: boolean;
  canDemote: boolean;
}

const TITLE_ID = "tactics-detail-drawer-title";

/**
 * 点选球员后从右侧滑入的详情抽屉：战术角色、提拔/撤下/最佳位置、查看资料。
 * 用 Dialog（焦点陷阱、Esc 关闭）。
 */
export default function TacticsPlayerDetailDrawer(props: TacticsPlayerDetailDrawerProps): JSX.Element {
  const { t } = useTranslation();
  const {
    player,
    position,
    role,
    onRoleChange,
    onPromote,
    onDemote,
    onAssignBestFit,
    onOpenProfile,
    onClose,
    canPromote,
    canDemote,
  } = props;
  const roleOptions = getRoleOptions(position, role);

  return (
    <Dialog
      labelledBy={TITLE_ID}
      onClose={onClose}
      dismissOnBackdrop
      overlayClassName="bg-overlay"
      className="ml-auto h-full w-[20rem] max-w-[85vw] self-stretch overflow-y-auto"
    >
      <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
        <h2 id={TITLE_ID} className="font-heading text-body font-bold text-fg">
          {player.match_name || player.full_name}
        </h2>
        <DialogCloseButton onClose={onClose} />
      </div>
      <div className="space-y-4 p-4">
        <div>
          <label className="text-caption text-fg-muted">{t("tactics.playerRoleLabel")}</label>
          <Select
            value={role ?? "Standard"}
            fullWidth
            aria-label={t("tactics.playerRoleLabel")}
            onChange={(event) => {
              const next = roleOptions.find((option) => option === event.target.value);
              if (next) onRoleChange(player.id, next);
            }}
          >
            {roleOptions.map((option) => (
              <option key={option} value={option}>
                {t(`tactics.playerRoles.${option}`)}
              </option>
            ))}
          </Select>
        </div>
        <div className="flex flex-wrap gap-2">
          {canDemote ? (
            <Button size="sm" variant="outline" onClick={() => onDemote(player.id)}>
              {t("tactics.moveToBench")}
            </Button>
          ) : null}
          {canPromote ? (
            <Button size="sm" variant="outline" onClick={() => onPromote(player.id)}>
              {t("tactics.promoteToLineup")}
            </Button>
          ) : null}
          {canDemote ? (
            <Button size="sm" variant="outline" onClick={() => onAssignBestFit(player.id)}>
              {t("tactics.assignBestFit")}
            </Button>
          ) : null}
          <Button size="sm" variant="outline" onClick={() => onOpenProfile(player.id)}>
            {t("squad.viewProfile")}
          </Button>
        </div>
        <PlayerAttributes player={player} />
      </div>
    </Dialog>
  );
}
