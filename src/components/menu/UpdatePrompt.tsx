import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Download } from "lucide-react";

import { logError } from "../../lib/logger";
import { checkForUpdate, installUpdate } from "../../services/updateService";
import type { UpdateOffer } from "../../store/generated/UpdateOffer";
import { resolveBackendError } from "../../utils/backendI18n";
import { Button, Dialog } from "../ui";

/**
 * The main menu's update offer (#583, slice D). The backend decides whether there is one, for
 * this build's channel only, and whether it installs without asking; the dialog only shows it.
 * `suspended`: another dialog is open (the bug report), so the offer waits, still held.
 */
export function UpdatePrompt({ suspended = false }: { suspended?: boolean }) {
  const [offer, setOffer] = useState<UpdateOffer | null>(null);

  useEffect(() => {
    let cancelled = false;
    void checkForUpdate()
      .then((found) => {
        if (!cancelled) setOffer(found ?? null);
      })
      .catch((error: unknown) => {
        // An update offer is a courtesy. A feed that cannot be read must not get in front of the
        // menu, so the failure is only logged.
        logError(`[updater] could not check for an update: ${String(error)}`);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const close = useCallback(() => setOffer(null), []);

  if (offer === null || suspended) return null;
  return <UpdateDialog offer={offer} onClose={close} />;
}

type Step = { kind: "offer" } | { kind: "installing" } | { kind: "failed"; message: string };

function UpdateDialog({ offer, onClose }: { offer: UpdateOffer; onClose: () => void }) {
  const { t } = useTranslation();
  const titleId = useId();
  const bodyId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [step, setStep] = useState<Step>(
    offer.install_without_asking ? { kind: "installing" } : { kind: "offer" },
  );
  const installing = step.kind === "installing";
  // The browser would not open the download page: the player is given its address instead.
  const [pageUnopened, setPageUnopened] = useState(false);
  const openDownloadPage = () => {
    openUrl(offer.download_page).catch((error: unknown) => {
      logError(`[updater] could not open the download page: ${String(error)}`);
      setPageUnopened(true);
    });
  };
  // One install per attempt, even when a development build's strict mode runs effects twice.
  const installStarted = useRef(false);

  // Installing is final: on success the game restarts, so the promise only settles on failure.
  useEffect(() => {
    if (!installing || installStarted.current) return;
    installStarted.current = true;
    installUpdate(offer.version).catch((error: unknown) =>
      setStep({ kind: "failed", message: resolveBackendError(error) }),
    );
  }, [installing, offer.version]);

  // Each step mounts its own heading (keyed by the step), and focus moves to it, so a screen
  // reader hears the new step. Focusing the heading that already has focus would say nothing.
  useEffect(() => {
    headingRef.current?.focus();
  }, [step.kind]);

  const fromPackage = offer.route === "download_page";
  const title =
    step.kind === "installing"
      ? t("updatePrompt.installingTitle")
      : step.kind === "failed"
        ? t("updatePrompt.failedTitle")
        : t("updatePrompt.title");

  return (
    <Dialog
      labelledBy={titleId}
      describedBy={bodyId}
      onClose={installing ? undefined : onClose}
      busy={installing}
      className="flex max-h-full w-full max-w-lg flex-col rounded-xl p-6"
    >
      <div className="flex items-start gap-3">
        <span className="mt-0.5 shrink-0 text-info">
          <Download className="h-5 w-5" aria-hidden="true" />
        </span>
        <h2
          key={step.kind}
          id={titleId}
          ref={headingRef}
          tabIndex={-1}
          className="font-heading text-title font-bold uppercase tracking-label text-fg focus:outline-none"
        >
          {title}
        </h2>
      </div>

      <div id={bodyId} className="mt-3 space-y-3 text-body text-fg">
        {step.kind === "failed" ? (
          <p role="alert">{step.message}</p>
        ) : (
          <p>
            {t("updatePrompt.available", {
              version: offer.version,
              current: offer.current_version,
            })}
          </p>
        )}
        {/* Present from the start and filled in when the install starts: a live region that
            appears already holding its text is often not read. */}
        <p role="status" className={installing ? "text-fg-muted" : "sr-only"}>
          {installing ? t("updatePrompt.installing") : ""}
        </p>
        {step.kind === "offer" && fromPackage && <p>{t("updatePrompt.packageInstall")}</p>}
        {step.kind === "offer" && pageUnopened && (
          <p role="alert" className="break-words">
            {t("updatePrompt.openFailed", { url: offer.download_page })}
          </p>
        )}
      </div>

      {step.kind === "offer" && <ReleaseNotes notes={offer.notes} titleId={titleId} />}

      <div className="mt-6 flex gap-3">
        {step.kind === "failed" ? (
          <Button className="flex-1" onClick={onClose}>
            {t("common.close")}
          </Button>
        ) : step.kind === "offer" ? (
          <>
            {fromPackage ? (
              <Button className="flex-1" onClick={openDownloadPage}>
                {t("updatePrompt.openDownloadPage")}
              </Button>
            ) : (
              <Button className="flex-1" onClick={() => setStep({ kind: "installing" })}>
                {t("updatePrompt.install")}
              </Button>
            )}
            <Button variant="outline" onClick={onClose}>
              {t("updatePrompt.later")}
            </Button>
          </>
        ) : null}
      </div>
    </Dialog>
  );
}

/**
 * The release notes, as plain text with their line breaks: the feed is not signed, so nothing in
 * it is rendered as markup. Focusable so a keyboard player can scroll long notes.
 */
function ReleaseNotes({ notes, titleId }: { notes: string; titleId: string }) {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <section
      aria-labelledby={`${titleId} ${headingId}`}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling area must be reachable to be scrolled by keyboard.
      tabIndex={0}
      className="mt-4 min-h-0 flex-1 overflow-y-auto rounded-lg bg-sunken p-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
    >
      <h3 id={headingId} className="text-caption font-semibold text-fg-muted">
        {t("updatePrompt.notesHeading")}
      </h3>
      <p className="mt-1 whitespace-pre-wrap break-words text-body text-fg">
        {notes.trim() === "" ? t("updatePrompt.noNotes") : notes}
      </p>
    </section>
  );
}
