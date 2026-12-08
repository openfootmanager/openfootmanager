import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button, Dialog } from "../components/ui";
import { logError } from "../lib/logger";
import { channelSwitchPlan } from "../services/channelSwitchService";
import type { ChannelSwitchPlan } from "../store/generated/ChannelSwitchPlan";
import type { SwitchTarget } from "../store/generated/SwitchTarget";
import { SettingRow } from "./Settings.components";

/** The words for each direction, as literal keys so the locale checks can see every one. */
const WORDING: Record<
  SwitchTarget,
  { label: string; description: string; action: string; title: string; warning: string }
> = {
  nightly: {
    label: "channelSwitch.toNightlyLabel",
    description: "channelSwitch.toNightlyDesc",
    action: "channelSwitch.toNightlyAction",
    title: "channelSwitch.toNightlyTitle",
    warning: "channelSwitch.toNightlyWarning",
  },
  stable: {
    label: "channelSwitch.toStableLabel",
    description: "channelSwitch.toStableDesc",
    action: "channelSwitch.toStableAction",
    title: "channelSwitch.toStableTitle",
    warning: "channelSwitch.toStableWarning",
  },
};

/**
 * The Settings entry to switch between the stable release and the nightly (#583, slice E1). The
 * other build installs beside this one, with its own careers; this one is left as it is. The
 * backend says which way the switch goes and how this build gets the other one.
 */
export function ChannelSwitchSetting() {
  const { t } = useTranslation();
  const [plan, setPlan] = useState<ChannelSwitchPlan | null>(null);
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    let cancelled = false;
    channelSwitchPlan()
      .then((next) => {
        if (!cancelled) setPlan(next);
      })
      .catch((error: unknown) => {
        logError(`[updater] could not read where a channel switch goes: ${String(error)}`);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  if (plan === null) return null;
  const wording = WORDING[plan.target];
  return (
    <>
      <SettingRow label={t(wording.label)} description={t(wording.description)}>
        <Button variant="outline" onClick={() => setConfirming(true)}>
          {t(wording.action)}
        </Button>
      </SettingRow>
      {confirming && <SwitchDialog plan={plan} onClose={() => setConfirming(false)} />}
    </>
  );
}

/** The warning before a switch, and the switch itself once the player confirms. */
function SwitchDialog({ plan, onClose }: { plan: ChannelSwitchPlan; onClose: () => void }) {
  const { t } = useTranslation();
  const titleId = useId();
  const warningId = useId();
  const [pageUnopened, setPageUnopened] = useState(false);
  const wording = WORDING[plan.target];

  const openPage = () => {
    openUrl(plan.download_page)
      .then(onClose)
      .catch((error: unknown) => {
        logError(`[updater] could not open ${plan.download_page}: ${String(error)}`);
        setPageUnopened(true);
      });
  };

  return (
    <Dialog
      labelledBy={titleId}
      describedBy={warningId}
      onClose={onClose}
      className="flex max-h-full w-full max-w-lg flex-col rounded-xl p-6"
    >
      <h2
        id={titleId}
        className="font-heading text-title font-bold uppercase tracking-label text-fg"
      >
        {t(wording.title)}
      </h2>
      <div className="mt-3 space-y-3 text-body text-fg">
        <p id={warningId}>{t(wording.warning)}</p>
        {pageUnopened && (
          <p role="alert" className="break-words">
            {t("updatePrompt.openFailed", { url: plan.download_page })}
          </p>
        )}
      </div>
      <div className="mt-6 flex gap-3">
        <Button className="flex-1" onClick={openPage}>
          {t("updatePrompt.openDownloadPage")}
        </Button>
        <Button variant="outline" onClick={onClose}>
          {t("common.cancel")}
        </Button>
      </div>
    </Dialog>
  );
}
