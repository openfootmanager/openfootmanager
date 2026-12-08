import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button, Dialog } from "../components/ui";
import { logError } from "../lib/logger";
import { channelSwitchPlan, switchChannel } from "../services/channelSwitchService";
import type { ChannelSwitchPlan } from "../store/generated/ChannelSwitchPlan";
import type { SwitchOutcome } from "../store/generated/SwitchOutcome";
import type { SwitchTarget } from "../store/generated/SwitchTarget";
import { resolveBackendError } from "../utils/backendI18n";
import { SettingRow } from "./Settings.components";

/** The words for each direction, as literal keys so the locale checks can see every one. */
const WORDING: Record<
  SwitchTarget,
  {
    label: string;
    description: string;
    action: string;
    title: string;
    warning: string;
    unavailable: string;
  }
> = {
  nightly: {
    label: "channelSwitch.toNightlyLabel",
    description: "channelSwitch.toNightlyDesc",
    action: "channelSwitch.toNightlyAction",
    title: "channelSwitch.toNightlyTitle",
    warning: "channelSwitch.toNightlyWarning",
    unavailable: "channelSwitch.noNightlyYet",
  },
  stable: {
    label: "channelSwitch.toStableLabel",
    description: "channelSwitch.toStableDesc",
    action: "channelSwitch.toStableAction",
    title: "channelSwitch.toStableTitle",
    warning: "channelSwitch.toStableWarning",
    unavailable: "channelSwitch.noNewerStableYet",
  },
};

/** What a finished switch says, whichever way it went. Unavailable depends on the direction. */
const DONE: Record<Exclude<SwitchOutcome, "unavailable">, string> = {
  installer_started: "channelSwitch.installerStarted",
  installed_beside: "channelSwitch.installedBeside",
  already_installed: "channelSwitch.alreadyInstalled",
};

type Step =
  | { kind: "confirm" }
  | { kind: "switching" }
  | { kind: "done"; outcome: SwitchOutcome }
  | { kind: "failed"; message: string };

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

/** The warning before a switch, the switch itself once the player confirms, and its outcome. */
function SwitchDialog({ plan, onClose }: { plan: ChannelSwitchPlan; onClose: () => void }) {
  const { t } = useTranslation();
  const titleId = useId();
  const bodyId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [step, setStep] = useState<Step>({ kind: "confirm" });
  const [pageUnopened, setPageUnopened] = useState(false);
  const wording = WORDING[plan.target];
  const switching = step.kind === "switching";

  // Each step replaces the buttons the player pressed, so focus moves to the heading, and the
  // status region below says what changed.
  useEffect(() => {
    if (step.kind !== "confirm") headingRef.current?.focus();
  }, [step.kind]);

  const openPage = () => {
    openUrl(plan.download_page)
      .then(onClose)
      .catch((error: unknown) => {
        logError(`[updater] could not open ${plan.download_page}: ${String(error)}`);
        setPageUnopened(true);
      });
  };

  // Started from the click, not an effect: one confirmation is one switch, in strict mode too.
  const install = () => {
    setStep({ kind: "switching" });
    switchChannel()
      .then((outcome) => setStep({ kind: "done", outcome }))
      .catch((error: unknown) => {
        logError(`[updater] the channel switch failed: ${String(error)}`);
        setStep({ kind: "failed", message: resolveBackendError(error) });
      });
  };

  const status =
    step.kind === "switching"
      ? t("channelSwitch.switching")
      : step.kind === "done"
        ? t(step.outcome === "unavailable" ? wording.unavailable : DONE[step.outcome])
        : "";
  const offersPage =
    step.kind === "failed" || (step.kind === "done" && step.outcome === "unavailable");

  return (
    <Dialog
      labelledBy={titleId}
      describedBy={bodyId}
      onClose={switching ? undefined : onClose}
      busy={switching}
      className="flex max-h-full w-full max-w-lg flex-col rounded-xl p-6"
    >
      <h2
        id={titleId}
        ref={headingRef}
        tabIndex={-1}
        className="font-heading text-title font-bold uppercase tracking-label text-fg focus:outline-none"
      >
        {t(wording.title)}
      </h2>
      <div id={bodyId} className="mt-3 space-y-3 text-body text-fg">
        {step.kind === "confirm" && <p>{t(wording.warning)}</p>}
        {step.kind === "failed" && <p role="alert">{step.message}</p>}
        {/* Present from the start and filled in later: a live region that appears already
            holding its text is often not read. */}
        <p role="status" className={status ? undefined : "sr-only"}>
          {status}
        </p>
        {pageUnopened && (
          <p role="alert" className="break-words">
            {t("updatePrompt.openFailed", { url: plan.download_page })}
          </p>
        )}
      </div>
      {!switching && (
        <div className="mt-6 flex gap-3">
          {step.kind === "confirm" && plan.route === "download_page" && (
            <Button className="flex-1" onClick={openPage}>
              {t("updatePrompt.openDownloadPage")}
            </Button>
          )}
          {step.kind === "confirm" && plan.route !== "download_page" && (
            <Button className="flex-1" onClick={install}>
              {t("channelSwitch.install")}
            </Button>
          )}
          {offersPage && (
            <Button className="flex-1" onClick={openPage}>
              {t("updatePrompt.openDownloadPage")}
            </Button>
          )}
          <Button variant="outline" onClick={onClose}>
            {step.kind === "confirm" ? t("common.cancel") : t("common.close")}
          </Button>
        </div>
      )}
    </Dialog>
  );
}
