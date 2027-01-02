import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { ChannelSaveCopyDialog, saveCopyWording } from "../components/menu/ChannelSaveCopyPrompt";
import { Button } from "../components/ui";
import { logError } from "../lib/logger";
import { copyOtherChannelSaves, channelSaveCopyPlan } from "../services/channelSaveCopyService";
import type { ChannelSaveCopyOffer } from "../store/generated/ChannelSaveCopyOffer";
import { SettingRow } from "./Settings.components";

/**
 * The Settings entry to copy careers from the other build (#1482, #583): the first-launch offer's
 * copy, available again whatever the player answered then. The backend says whether there is
 * another build to copy from, and which, by giving a plan; without one there is no entry.
 */
export function ChannelSaveCopySetting() {
  const { t } = useTranslation();
  const [plan, setPlan] = useState<ChannelSaveCopyOffer | null>(null);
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
  const wording = saveCopyWording(plan.from);
  return (
    <>
      <SettingRow label={t(wording.settingLabel)} description={t(wording.settingDesc)}>
        <Button variant="outline" onClick={() => setReviewing(true)}>
          {t("stableSaveCopy.settingAction")}
        </Button>
      </SettingRow>
      {reviewing && (
        <ChannelSaveCopyDialog
          offer={plan.plan}
          from={plan.from}
          mode="settings"
          copy={copyOtherChannelSaves}
          onClose={close}
        />
      )}
    </>
  );
}
