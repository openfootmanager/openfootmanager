import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderInput } from "lucide-react";

import { logError } from "../../lib/logger";
import {
  answerChannelSaveCopyOffer,
  channelSaveCopyOffer,
} from "../../services/channelSaveCopyService";
import type { ChannelSaveCopyOffer } from "../../store/generated/ChannelSaveCopyOffer";
import type { ReleaseChannel } from "../../store/generated/ReleaseChannel";
import type { SaveCopyCandidate } from "../../store/generated/SaveCopyCandidate";
import type { SaveCopyFailure } from "../../store/generated/SaveCopyFailure";
import type { SaveCopyPlan } from "../../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../../store/generated/SaveCopyReport";
import { formatDateTime } from "../../lib/dateFormatting";
import { resolveBackendError, saveDisplayName } from "../../utils/backendI18n";
import { Button, Dialog } from "../ui";

/** The words that name where the careers come from: the build the backend says they are in. */
interface SaveCopyWording {
  title: string;
  body: string;
  onceOnly: string;
  settingLabel: string;
  settingDesc: string;
  settingsTitle: string;
  settingsBody: string;
  nothingToCopy: string;
}

const WORDING: Record<ReleaseChannel, SaveCopyWording> = {
  stable: {
    title: "stableSaveCopy.title",
    body: "stableSaveCopy.body",
    onceOnly: "stableSaveCopy.onceOnly",
    settingLabel: "stableSaveCopy.settingLabel",
    settingDesc: "stableSaveCopy.settingDesc",
    settingsTitle: "stableSaveCopy.settingsTitle",
    settingsBody: "stableSaveCopy.settingsBody",
    nothingToCopy: "stableSaveCopy.nothingToCopy",
  },
  nightly: {
    title: "nightlySaveCopy.title",
    body: "nightlySaveCopy.body",
    onceOnly: "nightlySaveCopy.onceOnly",
    settingLabel: "nightlySaveCopy.settingLabel",
    settingDesc: "nightlySaveCopy.settingDesc",
    settingsTitle: "nightlySaveCopy.settingsTitle",
    settingsBody: "nightlySaveCopy.settingsBody",
    nothingToCopy: "nightlySaveCopy.nothingToCopy",
  },
};

/** The translation keys for a copy of the careers in `from`, the other build. */
export function saveCopyWording(from: ReleaseChannel): SaveCopyWording {
  return WORDING[from];
}

/**
 * The one-time offer to copy the other build's saves into this build's folder (#583): the nightly
 * offers the stable build's, the stable build the nightly's. The backend decides whether there is
 * an offer and which build it comes from; the dialog only shows it and sends the answer.
 */
/**
 * `onCopied`: told once when a copy brought careers over, so a list already on screen can show them.
 * `onSettled`: told when there is nothing left to ask (no offer, or it was answered), so the next
 * question on the main menu can follow.
 */
export function ChannelSaveCopyPrompt({
  onCopied,
  onSettled,
}: {
  onCopied?: () => void;
  onSettled?: () => void;
}) {
  const [offer, setOffer] = useState<ChannelSaveCopyOffer | null>(null);

  useEffect(() => {
    let cancelled = false;
    void channelSaveCopyOffer()
      .then((pending) => {
        if (cancelled) return;
        if (pending) setOffer(pending);
        else onSettled?.();
      })
      .catch((error: unknown) => {
        // An offer is a courtesy. Failing to make one must not get in front of the menu.
        logError(`[saves] could not read the save copy offer: ${String(error)}`);
        if (!cancelled) onSettled?.();
      });
    return () => {
      cancelled = true;
    };
  }, [onSettled]);

  const close = useCallback(() => {
    setOffer(null);
    onSettled?.();
  }, [onSettled]);

  if (offer === null) return null;
  return (
    <ChannelSaveCopyDialog
      offer={offer.plan}
      from={offer.from}
      mode="offer"
      copy={() => answerChannelSaveCopyOffer(true)}
      decline={() => answerChannelSaveCopyOffer(false)}
      onClose={close}
      onCopied={onCopied}
    />
  );
}

type Step =
  /** `error`: why the last answer could not be recorded, e.g. another window is importing. */
  | { kind: "offer"; error?: string }
  | { kind: "copying" }
  | { kind: "declining" }
  | { kind: "done"; report: SaveCopyReport }
  | { kind: "failed"; message: string };

interface ChannelSaveCopyDialogProps {
  offer: SaveCopyPlan;
  /** The build the careers are copied from, as the backend says: the other one. */
  from: ReleaseChannel;
  /**
   * `offer`: the first-launch question, where declining is an answer the backend records.
   * `settings`: the same copy started from Settings (#1482), where cancelling records nothing.
   */
  mode: "offer" | "settings";
  copy: () => Promise<SaveCopyReport>;
  /** Records the refusal (offer mode). Not called in settings mode. */
  decline?: () => Promise<unknown>;
  onClose: () => void;
  /** Told once when a copy brought careers over, so a list already on screen can show them. */
  onCopied?: () => void;
}

/** The copy of the other build's saves, from the first-launch offer or from Settings. */
export function ChannelSaveCopyDialog({
  offer,
  from,
  mode,
  copy: runCopy,
  decline: recordDecline,
  onClose,
  onCopied,
}: ChannelSaveCopyDialogProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const bodyId = useId();
  const failureId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [step, setStep] = useState<Step>({ kind: "offer" });

  // The heading changes with each step; focus follows it so a screen reader hears the new one.
  useEffect(() => {
    headingRef.current?.focus();
  }, [step.kind]);

  const copy = () => {
    setStep({ kind: "copying" });
    runCopy()
      .then((report) => {
        setStep({ kind: "done", report });
        const arrived =
          report.copied.length + report.copied_as_new.length + report.already_present.length;
        if (arrived > 0) onCopied?.();
      })
      .catch((error: unknown) => setStep({ kind: "failed", message: resolveBackendError(error) }));
  };

  // The dialog stays until the refusal is recorded: closing first would lose a refusal the
  // backend turns down (another window importing) without telling the player.
  const decline = () => {
    setStep({ kind: "declining" });
    (recordDecline ?? (() => Promise.resolve()))()
      .then(onClose)
      .catch((error: unknown) => setStep({ kind: "offer", error: resolveBackendError(error) }));
  };

  const copying = step.kind === "copying";
  const answering = copying || step.kind === "declining";
  const fromSettings = mode === "settings";
  // Declining the first-launch offer is permanent, so Escape answers nothing while it is open.
  // From Settings there is no answer to give, and once the copy has run there is nothing left to
  // decide: Escape closes, as in any other dialog.
  const finished = step.kind === "done" || step.kind === "failed";
  const closable = finished || (fromSettings && !answering);
  const nothingToCopy = offer.copyable.length === 0 && offer.played_since.length === 0;
  const wording = saveCopyWording(from);
  const title =
    step.kind === "done"
      ? t("stableSaveCopy.doneTitle")
      : step.kind === "failed"
        ? t("stableSaveCopy.failedTitle")
        : fromSettings
          ? t(wording.settingsTitle)
          : t(wording.title);

  return (
    <Dialog
      labelledBy={titleId}
      describedBy={step.kind === "failed" ? failureId : step.kind === "done" ? undefined : bodyId}
      onClose={closable ? onClose : undefined}
      busy={answering}
      className="flex max-h-full w-full max-w-lg flex-col rounded-xl p-6"
    >
      <div className="flex items-start gap-3">
        <span className="mt-0.5 shrink-0 text-info">
          <FolderInput className="h-5 w-5" aria-hidden="true" />
        </span>
        <h2
          id={titleId}
          ref={headingRef}
          tabIndex={-1}
          className="font-heading text-title font-bold uppercase tracking-label text-fg focus:outline-hidden"
        >
          {title}
        </h2>
      </div>

      {/* Focusable so a keyboard player can scroll a long list: WebKit gives a scrolling area no
          Tab stop of its own, and everything inside is text. */}
      <section
        aria-labelledby={titleId}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling area must be reachable to be scrolled by keyboard.
        tabIndex={0}
        className="mt-3 min-h-0 flex-1 space-y-4 overflow-y-auto rounded-lg focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
      >
        {copying && (
          <p role="status" className="text-body text-fg-muted">
            {t("stableSaveCopy.copying")}
          </p>
        )}
        {step.kind === "offer" && step.error !== undefined && (
          <p role="alert" className="text-body text-danger">
            {step.error}
          </p>
        )}
        {step.kind === "done" ? (
          <CopyOutcome report={step.report} fromSettings={fromSettings} />
        ) : step.kind === "failed" ? (
          <p id={failureId} className="text-body text-fg">
            {step.message}
          </p>
        ) : (
          <OfferDetails
            offer={offer}
            wording={wording}
            bodyId={bodyId}
            fromSettings={fromSettings}
          />
        )}
      </section>

      <div className="mt-6 flex gap-3">
        {finished ? (
          <Button className="flex-1" onClick={onClose}>
            {t("stableSaveCopy.done")}
          </Button>
        ) : (
          <>
            <Button className="flex-1" onClick={copy} disabled={answering || nothingToCopy}>
              {copying ? t("stableSaveCopy.copying") : t("stableSaveCopy.copy")}
            </Button>
            {fromSettings ? (
              <Button variant="outline" onClick={onClose} disabled={answering}>
                {t("common.cancel")}
              </Button>
            ) : (
              <Button variant="outline" onClick={decline} disabled={answering}>
                {t("stableSaveCopy.decline")}
              </Button>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

function OfferDetails({
  offer,
  wording,
  bodyId,
  fromSettings,
}: {
  offer: SaveCopyPlan;
  wording: SaveCopyWording;
  bodyId: string;
  fromSettings: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      <div id={bodyId} className="space-y-2 text-body text-fg">
        {fromSettings ? (
          <p>{t(wording.settingsBody)}</p>
        ) : (
          <>
            <p>{t(wording.body)}</p>
            <p className="text-fg-muted">{t(wording.onceOnly)}</p>
          </>
        )}
        {offer.copyable.length === 0 && offer.played_since.length === 0 && (
          <p className="text-fg-muted">{t(wording.nothingToCopy)}</p>
        )}
      </div>
      <SaveList heading={t("stableSaveCopy.copyableHeading")} saves={offer.copyable} />
      {/* Each a newer copy of a career already here: the moment tells two of them apart. */}
      <SaveList
        heading={t("stableSaveCopy.playedSinceHeading")}
        saves={offer.played_since}
        showLastPlayed
      />
      <SaveList heading={t("stableSaveCopy.newerHeading")} saves={offer.newer} />
      <FailureList heading={t("stableSaveCopy.unreadableHeading")} failures={offer.unreadable} />
    </>
  );
}

function CopyOutcome({ report, fromSettings }: { report: SaveCopyReport; fromSettings: boolean }) {
  const { t } = useTranslation();
  // At first launch a save already here came from an earlier answer and counts as copied all the
  // same. From Settings a repeat copy is the point of the entry, so what was already here is told
  // apart from what this copy brought over.
  const copied = fromSettings ? report.copied : [...report.copied, ...report.already_present];
  return (
    <>
      <SaveList heading={t("stableSaveCopy.copiedHeading")} saves={copied} />
      <SaveList
        heading={t("stableSaveCopy.copiedAsNewHeading")}
        saves={report.copied_as_new}
        showLastPlayed
      />
      {fromSettings && (
        <SaveList heading={t("stableSaveCopy.alreadyHereHeading")} saves={report.already_present} />
      )}
      <SaveList heading={t("stableSaveCopy.newerHeading")} saves={report.newer} />
      <FailureList heading={t("stableSaveCopy.failedHeading")} failures={report.failed} />
    </>
  );
}

function SaveList({
  heading,
  saves,
  showLastPlayed = false,
}: {
  heading: string;
  saves: SaveCopyCandidate[];
  showLastPlayed?: boolean;
}) {
  const headingId = useId();
  if (saves.length === 0) return null;
  return (
    <section>
      <h3 id={headingId} className="text-body font-semibold text-fg-muted">
        {heading}
      </h3>
      {/* biome-ignore lint/a11y/noRedundantRoles: WebKit drops a list's semantics under list-style: none, so the role is restated. */}
      <ul role="list" aria-labelledby={headingId} className="mt-1 divide-y divide-line">
        {saves.map((save) => (
          <li key={save.db_filename} className="py-1.5">
            <SaveName save={save} showLastPlayed={showLastPlayed} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function FailureList({ heading, failures }: { heading: string; failures: SaveCopyFailure[] }) {
  const headingId = useId();
  if (failures.length === 0) return null;
  return (
    <section>
      <h3 id={headingId} className="text-body font-semibold text-danger">
        {heading}
      </h3>
      {/* biome-ignore lint/a11y/noRedundantRoles: WebKit drops a list's semantics under list-style: none, so the role is restated. */}
      <ul role="list" aria-labelledby={headingId} className="mt-1 divide-y divide-line">
        {failures.map((failure) => (
          <li key={failure.save.db_filename} className="py-1.5">
            <SaveName save={failure.save} />
            <p className="text-caption text-danger">{resolveBackendError(failure.error)}</p>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A career's name, then its manager and club when the stable index recorded them. */
function SaveName({
  save,
  showLastPlayed = false,
}: {
  save: SaveCopyCandidate;
  showLastPlayed?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const detail = [save.manager_name, save.team_name].filter((part) => part !== "").join(" · ");
  return (
    <>
      <p className="text-body font-medium text-fg">{saveDisplayName(save.name)}</p>
      {detail !== "" && <p className="text-caption text-fg-muted">{detail}</p>}
      {showLastPlayed && save.last_played_at !== "" && (
        <p className="text-caption text-fg-muted">
          {t("stableSaveCopy.lastPlayed", {
            date: formatDateTime(save.last_played_at, i18n.language),
          })}
        </p>
      )}
    </>
  );
}
