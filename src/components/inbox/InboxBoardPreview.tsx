import { useTranslation } from "react-i18next";

import { answeredOr, useKnowledgeAnswer } from "../../hooks/useKnowledgeAnswer";
import type { NamedCompetition } from "../../lib/competitionName";
import { getJobBoardPreview } from "../../services/boardService";
import BoardPreviewCards from "../board/BoardPreviewCards";
import { Card, CardBody, CardHeader } from "../ui";

/**
 * What the board of the club offering the user a job would ask of them, read before they answer.
 * Nothing while it is on its way, when it can't be read, or when that board would set no target.
 */
export default function InboxBoardPreview({
  clubId,
  revision,
  competitions,
}: {
  clubId: string;
  /** Moves with the day and with every write to the game: the board is asked again. */
  revision: string;
  competitions: readonly NamedCompetition[] | undefined;
}) {
  const { t } = useTranslation();
  const answer = useKnowledgeAnswer(`the board preview of ${clubId} at ${revision}`, () =>
    getJobBoardPreview(clubId),
  );
  const preview = answeredOr(answer, null);
  if (!preview) {
    return null;
  }
  return (
    <section aria-label={t("home.board.previewTitle")} className="mt-6">
      <Card>
        <CardHeader headingLevel={4}>{t("home.board.previewTitle")}</CardHeader>
        <CardBody>
          <BoardPreviewCards preview={preview} competitions={competitions} headingLevel={5} />
        </CardBody>
      </Card>
    </section>
  );
}
