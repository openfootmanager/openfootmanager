import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { ChannelSaveCopyDialog } from "../components/menu/ChannelSaveCopyPrompt";
import { Button } from "../components/ui";
import { logError } from "../lib/logger";
import { copyOtherChannelSaves, channelSaveCopyPlan } from "../services/channelSaveCopyService";
import type { SaveCopyPlan } from "../store/generated/SaveCopyPlan";
import { SettingRow } from "./Settings.components";

/**
 * The nightly's Settings entry to copy careers from the stable build (#1482): the first-launch
 * offer's copy, available again whatever the player answered then. The backend says whether this
 * build is the nightly, by giving a plan; on any other build there is no entry.
 */
export function ChannelSaveCopySetting() {
  const { t } = useTranslation();
  const [plan, setPlan] = useState<SaveCopyPlan | null>(null);
  const [reviewing, setReviewing] = useState(false);

  const readPlan = useCallback(() => {
    void channelSaveCopyPlan()
      .then((next) => setPlan(next ?? null))
      .catch((error: unknown) => {
        logError(`[saves] could not read what Settings can copy: ${String(error)}`);
      });
  }, []);

  useEffect(readPlan, [readPlan]);

  // Read again after a copy, so the next review lists what is left to copy.
  const close = useCallback(() => {
    setReviewing(false);
    readPlan();
  }, [readPlan]);

  if (plan === null) return null;
  return (
    <>
      <SettingRow
        label={t("stableSaveCopy.settingLabel")}
        description={t("stableSaveCopy.settingDesc")}
      >
        <Button variant="outline" onClick={() => setReviewing(true)}>
          {t("stableSaveCopy.settingAction")}
        </Button>
      </SettingRow>
      {reviewing && (
        <ChannelSaveCopyDialog offer={plan} mode="settings" copy={copyOtherChannelSaves} onClose={close} />
      )}
    </>
  );
}
