import { ArrowLeft, CheckCircle2, MailOpen, MessageCircle, Trash2 } from "lucide-react";
import type { TFunction } from "i18next";
import type { JSX } from "react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { NamedCompetition } from "../../lib/competitionName";
import { formatDateFull, shownAge } from "../../lib/helpers";
import type { MessageData } from "../../store/gameStore";
import ScoutPlayerCard from "../ScoutPlayerCard";
import SwitchClubConfirmModal from "../SwitchClubConfirmModal";
import { Badge, Button } from "../ui";
import InboxBoardPreview from "./InboxBoardPreview";
import InboxDelegatedRenewalReport from "./InboxDelegatedRenewalReport";
import InboxYouthProspectCard from "./InboxYouthProspectCard";
import { useYouthProspectOpinions } from "../../hooks/useYouthProspectOpinions";
import { useYouthProspectValues } from "../../hooks/useYouthProspectValues";
import {
  getActionButtonClassName,
  getCategoryColor,
  getCategoryIcon,
  isChooseOptionAction,
  isJobOfferMessage,
  isPlayerEventMessage,
  openJobOfferClubId,
  renderMessageBodyLine,
} from "./inboxHelpers";

interface PendingSwitch {
  messageId: string;
  actionId: string;
  optionId: string;
  newClubName: string;
}

interface InboxMessageDetailPaneProps {
  effectFeedback: string | null;
  currentTeamId: string | null;
  currentTeamName: string | null;
  language: string;
  /** The game's knowledge revision (`gameKnowledgeRevision`): the scout's opinions are asked again when it moves. */
  knowledgeRevision: string;
  /** Counts every write to the game: a job offer's board is asked again when it moves. */
  gameRevision: number;
  /** The game's competitions, for the league a job offer's board names. */
  competitions: readonly NamedCompetition[] | undefined;
  selectedMessage: MessageData | null;
  /** A response is on its way to the backend: no other one is sent until it answers. */
  isActionInFlight: boolean;
  /** Why the backend refused the last response, already in the player's language. */
  actionError: string | null;
  onAction: (messageId: string, actionId: string, optionId?: string) => void;
  onCloseSelectedMessage: () => void;
  onRequestDelete: () => void;
  onScoutPlayerClick: (playerId: string) => void;
}

/**
 * What the prospects' values are asked again on. Signing one makes him the club's own player, whose
 * value is exact, and moves nothing in the game's knowledge revision.
 */
function prospectValuesRevision(knowledgeRevision: string, message: MessageData | null): string {
  const signedIds = (message?.context?.youth_prospects ?? [])
    .filter((prospect) => prospect.team_id != null)
    .map((prospect) => prospect.id);
  return JSON.stringify([knowledgeRevision, signedIds]);
}

export default function InboxMessageDetailPane({
  effectFeedback,
  currentTeamId,
  currentTeamName,
  language,
  knowledgeRevision,
  gameRevision,
  competitions,
  selectedMessage,
  isActionInFlight,
  actionError,
  onAction,
  onCloseSelectedMessage,
  onRequestDelete,
  onScoutPlayerClick,
}: InboxMessageDetailPaneProps): JSX.Element {
  const { t } = useTranslation();
  const [pendingSwitch, setPendingSwitch] = useState<PendingSwitch | null>(null);

  // Drop any in-flight switch-confirm when the selected message changes —
  // otherwise the modal can survive selection changes and confirm an action
  // captured against a now-unrelated message.
  useEffect(() => {
    setPendingSwitch(null);
  }, [selectedMessage?.id]);

  const currentClubName = currentTeamName ?? "";
  const hasYouthProspects = Boolean(selectedMessage?.context?.youth_prospects?.length);
  const youthReportId = hasYouthProspects && selectedMessage ? selectedMessage.id : null;
  const prospectOpinions = useYouthProspectOpinions(youthReportId, knowledgeRevision);
  const prospectValues = useYouthProspectValues(
    youthReportId,
    prospectValuesRevision(knowledgeRevision, selectedMessage),
  );
  const offeringClubId = selectedMessage && openJobOfferClubId(selectedMessage);
  const linkedPlayerId = selectedMessage?.context?.player_id ?? null;

  const handleOptionClick = (messageId: string, actionId: string, optionId: string) => {
    const offerTeamId = selectedMessage?.context?.team_id ?? null;
    const isSwitch =
      isJobOfferMessage(messageId) &&
      optionId === "accept" &&
      !!currentTeamId &&
      !!selectedMessage &&
      // Skip the "leave your current club?" modal when the offer points at
      // the manager's own current club — the backend treats that as a no-op
      // and the warning would otherwise misleadingly suggest a real switch.
      offerTeamId !== currentTeamId;
    if (!isSwitch) {
      onAction(messageId, actionId, optionId);
      return;
    }
    const newClubName = selectedMessage.context?.team_name ?? "";
    setPendingSwitch({ messageId, actionId, optionId, newClubName });
  };

  if (!selectedMessage) {
    return (
      <div className="flex-1 flex items-center justify-center">
        <div className="text-center">
          <MailOpen className="w-12 h-12 text-gray-300 dark:text-navy-600 mx-auto mb-3" />
          <p className="text-sm text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider">
            {t("inbox.selectMessage")}
          </p>
        </div>
      </div>
    );
  }

  return (
    <>
      {/* The header scrolls with the message: in the smallest window it would leave the text no room.
          Another message starts at its top again. */}
      <div key={selectedMessage.id} className="min-h-0 flex-1 overflow-y-auto">
        <div className="border-b border-gray-100 p-5 dark:border-navy-600">
          <button
            type="button"
            onClick={onCloseSelectedMessage}
            className="md:hidden flex items-center gap-1.5 text-xs text-gray-500 dark:text-gray-400 hover:text-gray-800 dark:hover:text-gray-200 mb-3"
          >
            <ArrowLeft className="w-3.5 h-3.5" /> {t("inbox.backToInbox")}
          </button>
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-1 basis-56 items-start gap-3">
              <div
                className={`w-10 h-10 rounded-lg flex items-center justify-center shrink-0 ${getCategoryColor(selectedMessage.category)} bg-primary-500/10 dark:bg-primary-500/20`}
              >
                {getCategoryIcon(selectedMessage.category)}
              </div>
              <div className="flex-1 min-w-0">
                <h3 className="font-heading font-bold text-lg text-gray-900 dark:text-gray-100">
                  {selectedMessage.subject}
                </h3>
                <div className="mt-1 flex flex-wrap items-center gap-x-3">
                  <span className="text-sm font-medium text-gray-600 dark:text-gray-300">
                    {selectedMessage.sender}
                    {selectedMessage.sender_role ? ` — ${selectedMessage.sender_role}` : ""}
                  </span>
                  <span className="text-xs text-gray-400 dark:text-gray-500">
                    {formatDateFull(selectedMessage.date, language)}
                  </span>
                </div>
                <div className="mt-1.5 flex flex-wrap items-center gap-2">
                  <Badge variant="neutral" size="sm">
                    {t(`inbox.categories.${selectedMessage.category}`)}
                  </Badge>
                  {selectedMessage.priority === "Urgent" ? (
                    <Badge variant="danger" size="sm">
                      {t("inbox.urgent")}
                    </Badge>
                  ) : null}
                  {selectedMessage.priority === "High" ? (
                    <Badge variant="accent" size="sm">
                      {t("inbox.important")}
                    </Badge>
                  ) : null}
                </div>
              </div>
            </div>
            <Button
              type="button"
              size="sm"
              onClick={onRequestDelete}
              icon={<Trash2 className="w-4 h-4" />}
              className="bg-red-500 hover:bg-red-600 active:bg-red-700 focus:ring-red-500"
              data-testid="inbox-delete-message"
            >
              {t("inbox.deleteMessage")}
            </Button>
          </div>
        </div>

        <div className="p-6">
          <div className="max-w-2xl">
            {selectedMessage.body
              .split("\n")
              .map((line, index) => renderMessageBodyLine(line, index))}

            {linkedPlayerId &&
            !selectedMessage.context?.scout_report &&
            !hasYouthProspects &&
            !selectedMessage.context?.delegated_renewal_report ? (
              <div className="mt-4 flex">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => onScoutPlayerClick(linkedPlayerId)}
                >
                  {t("squad.viewProfile")}
                </Button>
              </div>
            ) : null}

            <InboxDelegatedRenewalReport
              message={selectedMessage}
              onPlayerClick={onScoutPlayerClick}
            />

            {selectedMessage.context?.scout_report ? (
              <ScoutPlayerCard
                report={selectedMessage.context.scout_report}
                onPlayerClick={onScoutPlayerClick}
              />
            ) : null}

            {selectedMessage.category === "ScoutReport" &&
            !selectedMessage.context?.scout_report ? (
              <div className="mt-6 flex flex-col gap-3">
                <div className="flex flex-wrap items-center gap-2 rounded-xl border border-gray-100 bg-gray-50 px-4 py-3 dark:border-navy-600 dark:bg-navy-700/60">
                  <span className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("scouting.youthTargetLabel")}
                  </span>
                  <Badge variant="neutral" size="sm">
                    {selectedMessage.context?.youth_target_position
                      ? t(`common.positions.${selectedMessage.context.youth_target_position}`)
                      : t("scouting.youthAnyPosition")}
                  </Badge>
                  {selectedMessage.context?.youth_search_region ? (
                    <Badge variant="neutral" size="sm">
                      {translateYouthSearchRegion(t, selectedMessage.context.youth_search_region)}
                    </Badge>
                  ) : null}
                  {selectedMessage.context?.youth_search_objective ? (
                    <Badge variant="neutral" size="sm">
                      {translateYouthSearchObjective(
                        t,
                        selectedMessage.context.youth_search_objective,
                      )}
                    </Badge>
                  ) : null}
                </div>

                {selectedMessage.context?.youth_prospects?.length ? (
                  <div className="grid gap-3">
                    {selectedMessage.context.youth_prospects.map((prospect) => (
                      <InboxYouthProspectCard
                        key={prospect.id}
                        prospect={prospect}
                        age={shownAge({
                          age: selectedMessage.context?.youth_prospect_ages?.[prospect.id],
                        })}
                        opinion={prospectOpinions[prospect.id] ?? null}
                        value={prospectValues[prospect.id] ?? null}
                        action={selectedMessage.actions.find(
                          (candidate) => candidate.id === `prospect:${prospect.id}`,
                        )}
                        messageId={selectedMessage.id}
                        currentTeamId={currentTeamId}
                        language={language}
                        t={t}
                        isActionInFlight={isActionInFlight}
                        onAction={onAction}
                        onScoutPlayerClick={onScoutPlayerClick}
                      />
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}

            {selectedMessage.context?.match_result ? (
              <div className="mt-6 p-4 bg-gray-50 dark:bg-navy-700 rounded-xl flex items-center justify-center gap-8 border border-gray-100 dark:border-navy-600">
                <span className="font-heading font-bold text-sm text-gray-700 dark:text-gray-200">
                  {selectedMessage.context.match_result.home_team_name ||
                    selectedMessage.context.match_result.home_team_id}
                </span>
                <span className="font-heading font-bold text-2xl text-gray-800 dark:text-gray-100">
                  {selectedMessage.context.match_result.home_goals} -{" "}
                  {selectedMessage.context.match_result.away_goals}
                </span>
                <span className="font-heading font-bold text-sm text-gray-700 dark:text-gray-200">
                  {selectedMessage.context.match_result.away_team_name ||
                    selectedMessage.context.match_result.away_team_id}
                </span>
              </div>
            ) : null}

            {offeringClubId ? (
              <InboxBoardPreview
                clubId={offeringClubId}
                revision={`${knowledgeRevision}|${gameRevision}`}
                competitions={competitions}
              />
            ) : null}

            {actionError ? (
              <p
                role="alert"
                className="mt-4 rounded-lg border border-line bg-danger-tint px-4 py-2 text-body font-medium text-danger"
              >
                {actionError}
              </p>
            ) : null}

            {effectFeedback ? (
              <div className="mt-4 p-3 bg-primary-50 dark:bg-primary-500/10 border border-primary-200 dark:border-primary-500/30 rounded-xl flex items-center gap-2">
                <CheckCircle2 className="w-4 h-4 text-primary-500 shrink-0 animate-pulse" />
                <span className="text-sm font-medium text-fg">
                  {t("inbox.effectOutcomeLabel")}: {effectFeedback}
                </span>
              </div>
            ) : null}

            {selectedMessage.actions.length > 0 && !hasYouthProspects ? (
              <div className="mt-6">
                {selectedMessage.actions.map((action) => {
                  if (isChooseOptionAction(action.action_type)) {
                    const options = action.action_type.ChooseOption.options;

                    if (action.resolved) {
                      return (
                        <div
                          key={action.id}
                          className="flex items-center gap-2 text-sm text-gray-400 dark:text-gray-500 mt-2"
                        >
                          <CheckCircle2 className="w-4 h-4 text-primary-500" />
                          <span className="font-heading font-bold uppercase tracking-wider text-xs">
                            {t("inbox.responded")}
                          </span>
                        </div>
                      );
                    }

                    return (
                      <div key={action.id} className="space-y-2">
                        <p className="text-xs font-heading font-bold uppercase tracking-widest text-gray-400 dark:text-gray-500 flex items-center gap-1.5 mb-3">
                          <MessageCircle className="w-3.5 h-3.5" />
                          {isPlayerEventMessage(selectedMessage.id)
                            ? t("inbox.chooseResponseOutcomeVaries")
                            : t("inbox.chooseResponse")}
                        </p>
                        {options.map((option) => (
                          <button
                            type="button"
                            key={option.id}
                            disabled={isActionInFlight}
                            onClick={() =>
                              handleOptionClick(selectedMessage.id, action.id, option.id)
                            }
                            className="w-full text-left p-4 rounded-xl border border-gray-200 dark:border-navy-600 hover:border-primary-400 dark:hover:border-primary-500 hover:bg-primary-50/50 dark:hover:bg-primary-500/5 transition-all group disabled:bg-sunken disabled:cursor-wait"
                          >
                            <p className="text-sm font-heading font-bold text-gray-800 dark:text-gray-200 group-hover:text-selected group-disabled:text-fg-muted transition-colors">
                              {option.label}
                            </p>
                            <p className="text-xs text-gray-500 dark:text-gray-400 mt-1">
                              {option.description}
                            </p>
                          </button>
                        ))}
                      </div>
                    );
                  }

                  return (
                    <button
                      type="button"
                      key={action.id}
                      disabled={action.resolved || isActionInFlight}
                      onClick={() => onAction(selectedMessage.id, action.id)}
                      className={getActionButtonClassName(action)}
                    >
                      {action.resolved ? `✓ ${action.label}` : action.label}
                    </button>
                  );
                })}
              </div>
            ) : null}
          </div>
        </div>
      </div>
      <SwitchClubConfirmModal
        open={pendingSwitch !== null}
        currentClubName={currentClubName}
        newClubName={pendingSwitch?.newClubName ?? ""}
        onCancel={() => setPendingSwitch(null)}
        onConfirm={() => {
          if (!pendingSwitch) return;
          const { messageId, actionId, optionId } = pendingSwitch;
          setPendingSwitch(null);
          onAction(messageId, actionId, optionId);
        }}
      />
    </>
  );
}

function translateYouthSearchRegion(t: TFunction, value: string): string {
  if (value === "International") {
    return t("scouting.regionInternational");
  }

  return t("scouting.regionDomestic");
}

function translateYouthSearchObjective(t: TFunction, value: string): string {
  if (value === "HighPotential") {
    return t("scouting.objectiveHighPotential");
  }
  if (value === "ReadySoon") {
    return t("scouting.objectiveReadySoon");
  }

  return t("scouting.objectiveBalanced");
}
