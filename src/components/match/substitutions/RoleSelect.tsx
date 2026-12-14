import { useTranslation } from "react-i18next";

import { getRoleOptions } from "../../../lib/playerRoles";
import type { PlayerRole } from "../../../store/types";
import { Select } from "../../ui";
import type { EnginePlayerData } from "../types";

/** A player's role as a select: the roles his position takes, the one he has among them. */
export function RoleSelect({
  id,
  player,
  role,
  disabled,
  disabledReason,
  onRole,
}: {
  id?: string;
  player: EnginePlayerData;
  role: string;
  disabled: boolean;
  /** Said as a tooltip when the select is disabled, if there is something to say. */
  disabledReason?: string;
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
      title={disabled ? disabledReason : undefined}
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
