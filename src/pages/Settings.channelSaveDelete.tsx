import { useCallback, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { KeptCopiesNotice } from "../components/menu/KeptCopiesNotice";
import { useKeptCopies } from "../components/menu/useKeptCopies";
import { Button, Dialog } from "../components/ui";
import { formatDate } from "../lib/helpers";
import { logError } from "../lib/logger";
import {
  careersPlayedOnThere,
  deleteCareerPlayedOnThere,
} from "../services/channelSaveDeleteService";
import type { CareersPlayedOnThere } from "../store/generated/CareersPlayedOnThere";
import type { DeleteHereOutcome } from "../store/generated/DeleteHereOutcome";
import type { PlayedOnThere } from "../store/generated/PlayedOnThere";
import type { ReleaseChannel } from "../store/generated/ReleaseChannel";
import { resolveBackendError, saveDisplayName } from "../utils/backendI18n";
import { SettingRow } from "./Settings.components";

const WORDING: Record<ReleaseChannel, { label: string; description: string }> = {
  nightly: {
    label: "channelSaveDelete.labelNightly",
    description: "channelSaveDelete.descNightly",
  },
  stable: {
    label: "channelSaveDelete.labelStable",
    description: "channelSaveDelete.descStable",
  },
};

const OUTCOME_MESSAGE: Record<Exclude<DeleteHereOutcome, "missing">, string> = {
  deleted: "channelSaveDelete.deleted",
  still_open: "channelSaveDelete.stillOpen",
  not_played_on_there: "channelSaveDelete.notPlayedOnThere",
};

/**
 * The owner's delete offer (#583, slice E2-2): the careers here that the player has carried on
 * with in the other build since it copied them, each of which can be deleted here. The backend
 * decides which careers qualify and checks again before it deletes; this only shows and asks.
 * Without such a career there is no section.
 */
export function CareersPlayedOnThereSetting() {
  const { t } = useTranslation();
  const [list, setList] = useState<CareersPlayedOnThere | null>(null);
  const [confirming, setConfirming] = useState<PlayedOnThere | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const readList = useCallback(() => {
    void careersPlayedOnThere()
      .then((next) => setList(next ?? null))
      .catch((error: unknown) => {
        logError(
          `[saves] could not read the careers played on in the other build: ${String(error)}`,
        );
      });
  }, []);

  useEffect(readList, [readList]);

  const deleteHere = useCallback(
    (career: PlayedOnThere) => {
      setConfirming(null);
      const name = saveDisplayName(career.name);
      void deleteCareerPlayedOnThere(career.save_id)
        .then((outcome) =>
          setMessage(
            outcome === "missing"
              ? t("be.error.saveNotFound", { saveId: name })
              : t(OUTCOME_MESSAGE[outcome], { name }),
          ),
        )
        .catch((error: unknown) => setMessage(resolveBackendError(error)))
        .finally(readList);
    },
    [readList, t],
  );

  // Kept while it has something to say, so the outcome of deleting the last career is read.
  if (list === null || (list.careers.length === 0 && message === null)) return null;
  const wording = WORDING[list.there];
  return (
    <>
      <SettingRow label={t(wording.label)} description={t(wording.description)}>
        <ul className="flex flex-col gap-2">
          {list.careers.map((career) => (
            <CareerRow key={career.save_id} career={career} onDelete={setConfirming} />
          ))}
        </ul>
      </SettingRow>
      {message !== null && (
        <p role="status" className="text-body text-fg-muted">
          {message}
        </p>
      )}
      {confirming !== null && (
        <ConfirmDeleteHere
          career={confirming}
          onConfirm={() => deleteHere(confirming)}
          onCancel={() => setConfirming(null)}
        />
      )}
    </>
  );
}

function CareerRow({
  career,
  onDelete,
}: {
  career: PlayedOnThere;
  onDelete: (career: PlayedOnThere) => void;
}) {
  const { t, i18n } = useTranslation();
  const name = saveDisplayName(career.name);
  return (
    <li className="flex items-center justify-between gap-3 rounded-lg border border-line bg-sunken p-3">
      <div className="min-w-0">
        <p className="truncate font-heading text-lead text-fg">{name}</p>
        <p className="text-caption text-fg-muted">
          {t("channelSaveDelete.playedOn", {
            here: formatDate(career.last_played_here, i18n.language),
            there: formatDate(career.last_played_there, i18n.language),
          })}
        </p>
      </div>
      <Button
        variant="outline"
        size="sm"
        aria-label={t("channelSaveDelete.deleteLabel", { name })}
        onClick={() => onDelete(career)}
      >
        {t("channelSaveDelete.delete")}
      </Button>
    </li>
  );
}

function ConfirmDeleteHere({
  career,
  onConfirm,
  onCancel,
}: {
  career: PlayedOnThere;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const keptCopies = useKeptCopies(career.save_id);
  return (
    <Dialog labelledBy={headingId} onClose={onCancel} className="w-full max-w-md p-6">
      <p id={headingId} className="text-body text-fg">
        {t("channelSaveDelete.confirm", { name: saveDisplayName(career.name) })}
      </p>
      <KeptCopiesNotice copies={keptCopies} />
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button onClick={onConfirm} disabled={keptCopies === "looking"}>
          {t("channelSaveDelete.confirmDelete")}
        </Button>
      </div>
    </Dialog>
  );
}
