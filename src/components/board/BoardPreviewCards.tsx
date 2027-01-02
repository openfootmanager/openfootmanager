import { useTranslation } from "react-i18next";

import type { NamedCompetition } from "../../lib/competitionName";
import type { BoardPreview } from "../../store/generated/BoardPreview";
import { editionTargetText, numberWords } from "./boardWords";
import { BoardReasons, TargetLine } from "./LeagueTarget";
import { ObjectiveCard, ObjectiveCards } from "./ObjectiveCards";

/**
 * What a club's board would ask of the user, before the club is theirs (#1526): Home's board cards
 * without what only a season at the club can fill. The league target with its reasons, the wage
 * budget apart from it, and the wins the board would hope for.
 */
export default function BoardPreviewCards({
  preview,
  competitions,
  headingLevel,
}: {
  preview: BoardPreview;
  /** The game's competitions, for the target's league name in the player's language. */
  competitions: readonly NamedCompetition[] | undefined;
  /** One below the heading the cards sit under. */
  headingLevel: 4 | 5;
}) {
  const { t, i18n } = useTranslation();
  const words = numberWords(i18n.language, t);
  const { expectation: view, wage_budget_percent } = preview;
  const target =
    view.scope === "matches_left"
      ? t("home.board.targetMatchesLeft", { points: view.points_floor, games: view.games })
      : editionTargetText(view, words, t);
  return (
    <ObjectiveCards>
      <ObjectiveCard title={t("home.board.cards.league")} headingLevel={headingLevel}>
        <TargetLine view={view} target={target} competitions={competitions} />
        <BoardReasons view={view} words={words} />
      </ObjectiveCard>
      {wage_budget_percent !== null && (
        <ObjectiveCard title={t("home.board.cards.wages")} headingLevel={headingLevel}>
          <p className="text-body text-fg">
            {t("boardObjectives.objective.FinancialStability", { target: wage_budget_percent })}
          </p>
        </ObjectiveCard>
      )}
      {view.expected_wins > 0 && (
        <ObjectiveCard title={t("home.board.cards.wins")} headingLevel={headingLevel}>
          <p className="text-caption text-fg-muted">
            {t("home.board.winsMilestone", { target: view.expected_wins })}
          </p>
        </ObjectiveCard>
      )}
    </ObjectiveCards>
  );
}
