import { useMemo } from "react";

import { knownAttributes, type PlayerAttribute } from "../../lib/playerAttributes";
import { useSettingsStore } from "../../store/settingsStore";

/** The attributes the squad list shows as columns: the user's choice, kept with the settings. */
export function useSquadColumns(): [PlayerAttribute[], (chosen: PlayerAttribute[]) => void] {
  const names = useSettingsStore((state) => state.settings.squad_attribute_columns);
  const updateSettings = useSettingsStore((state) => state.updateSettings);
  const chosen = useMemo(() => knownAttributes(names ?? []), [names]);
  return [chosen, (next) => void updateSettings({ squad_attribute_columns: next })];
}
