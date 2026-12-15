import { useTranslation } from "react-i18next";

import { withCurrentRole } from "../../../lib/playerRoles";
import type { PlayerRole } from "../../../store/types";
import { Select } from "../../ui";
import type { EnginePlayerData } from "../types";

/**
 * A starter's role as a select: the roles the slot he stands in admits, as the engine says them,
 * with the one he has among them. Nothing here knows which roles a position takes.
 */
export function RoleSelect({
  id,
  player,
  admitted,
  engineRole,
  role,
  disabled,
  disabledReason,
  onRole,
}: {
  id?: string;
  player: EnginePlayerData;
  /** The roles his slot admits. */
  admitted: readonly PlayerRole[];
  /** The role the engine has him on: kept among the options even if his slot does not admit it. */
  engineRole: string;
  /** The role shown: the staged pick, else his own. A staged pick is not added to the options. */
  role: string;
  disabled: boolean;
  /** Said as a tooltip when the select is disabled, if there is something to say. */
  disabledReason?: string;
  onRole: (role: PlayerRole) => void;
}) {
  const { t } = useTranslation();
  const options = withCurrentRole(admitted, engineRole);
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
