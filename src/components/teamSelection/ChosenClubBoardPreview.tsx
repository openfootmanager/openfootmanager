import { useId } from "react";
import { useTranslation } from "react-i18next";

import { answeredOr, useKnowledgeAnswer } from "../../hooks/useKnowledgeAnswer";
import type { NamedCompetition } from "../../lib/competitionName";
import { getCareerStartBoardPreview } from "../../services/boardService";
import BoardPreviewCards from "../board/BoardPreviewCards";

/**
 * What the chosen club's board would ask of the user if the career began there, a part of the
 * chosen club's card. Asked for that club alone: the backend works it out by beginning the career
 * on a copy of the world, too much to do for a whole table. Nothing while it is on its way, when
 * it can't be read, when that board would set no target, or when the matches the career missed
 * could still change it.
 */
export default function ChosenClubBoardPreview({
  clubId,
  revision,
  competitions,
}: {
  clubId: string;
  /** Moves with every write to the game: the board is asked again. */
  revision: string;
  competitions: readonly NamedCompetition[] | undefined;
}) {
  const { t } = useTranslation();
  const headingId = useId();
  const answer = useKnowledgeAnswer(`the board preview of ${clubId} at ${revision}`, () =>
    getCareerStartBoardPreview(clubId),
  );
  const preview = answeredOr(answer, null);
  if (!preview) {
    return null;
  }
  return (
    <section aria-labelledby={headingId}>
      <h3
        id={headingId}
        className="mb-2 font-heading text-lead font-semibold uppercase tracking-label text-fg-muted"
      >
        {t("home.board.previewTitle")}
      </h3>
      <BoardPreviewCards preview={preview} competitions={competitions} headingLevel={4} />
    </section>
  );
}
