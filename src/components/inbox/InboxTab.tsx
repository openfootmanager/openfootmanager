import { useEffect, useMemo, useRef, useState } from "react";
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import type { GameStateData, MessageData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import {
  clearOldMessages,
  deleteMessage,
  deleteMessages,
  fetchMessages,
  markAllMessagesRead,
  markMessageRead,
  resolveMessageAction,
} from "../../services/inboxService";
import { resolveBackendText, resolveMessage } from "../../utils/backendI18n";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { isMessageVisible } from "../../utils/newsVisibility";
import { gameKnowledgeRevision } from "../../lib/playerKnowledge";
import ArchivedMessages from "./ArchivedMessages";
import InboxDeleteConfirmModal from "./InboxDeleteConfirmModal";
import InboxMessageDetailPane from "./InboxMessageDetailPane";
import InboxMessageListPane from "./InboxMessageListPane";
import InboxToolbar from "./InboxToolbar";
import {
  type DeleteModalState,
  getFilteredMessages,
  getNavigationTarget,
  isNavigateAction,
  type MessageSortOrder,
  sortInboxMessages,
  toggleVisibleSelection,
} from "./inboxHelpers";

const EMPTY_MESSAGES: MessageData[] = [];

/** The inbox as the backend gave it, and the game it was asked for (`mailRevisionOf`). */
interface FetchedMail {
  revision: string;
  messages: MessageData[];
}

/** Moves with the day, and with every newer game: another career, or a change from outside the inbox. */
function mailRevisionOf(gameState: GameStateData | null, clockDate: string | null): string {
  return JSON.stringify([gameState?.career_token ?? 0, gameState?.revision ?? 0, clockDate]);
}

interface InboxTabProps {
  gameState: GameStateData | null;
  onGameUpdate: (g: GameStateData) => void;
  initialMessageId?: string | null;
  onNavigate?: (tab: string, context?: { messageId?: string }) => void;
}

export default function InboxTab(props: InboxTabProps): JSX.Element {
  const careerEpoch = useGameStore((state) => state.careerEpoch);
  // Another career opened while this screen stayed mounted: start again. An offer's id is made of
  // its club and date, so a deletion waiting for its yes in the old career could name mail of the new.
  return <InboxOfCareer key={careerEpoch} {...props} />;
}

function InboxOfCareer({
  gameState,
  onGameUpdate,
  initialMessageId,
  onNavigate,
}: InboxTabProps): JSX.Element {
  const { i18n } = useTranslation();
  const { careerEpoch, sessionState } = useGameStore();
  const [fetchedMail, setFetchedMail] = useState<FetchedMail | null>(null);

  // Prefer live sessionState clock; fall back to prop snapshot while sessionState loads.
  const clockDate = sessionState?.clock.current_date ?? gameState?.clock.current_date ?? null;
  const currentTeamId = sessionState?.manager?.team_id ?? gameState?.manager?.team_id ?? null;
  const currentTeamName = sessionState?.team?.name ?? null;
  const knowledgeRevision = gameState ? gameKnowledgeRevision(gameState) : "no-game";
  const mailRevision = mailRevisionOf(gameState, clockDate);
  const mailRevisionRef = useRef(mailRevision);
  const inboxSeqRef = useRef(0);

  useEffect(() => {
    mailRevisionRef.current = mailRevision;
    let cancelled = false;
    const askedAt = inboxSeqRef.current;
    fetchMessages()
      .then((messages) => {
        // A read or a deletion made since then has already shown a newer inbox.
        if (cancelled || askedAt !== inboxSeqRef.current || !Array.isArray(messages)) return;
        setFetchedMail({ revision: mailRevision, messages });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [mailRevision]);

  // An answer that comes back once the game has moved on is dropped: that game's own mail is asked for.
  const showMail = (updated: MessageData[]) => {
    if (mailRevisionRef.current === mailRevision) {
      setFetchedMail({ revision: mailRevision, messages: updated });
    }
  };

  // The same for the game the whole app shows, which outlives this screen.
  const keepMail = (updated: MessageData[]) => {
    showMail(updated);
    const store = useGameStore.getState();
    const sameGame = (store.gameState?.revision ?? 0) === (gameState?.revision ?? 0);
    if (store.careerEpoch === careerEpoch && sameGame) store.setMessages(updated);
  };

  // Mail fetched for an older game is not shown beside a newer one: an offer the game no longer
  // holds open must not keep its answers. The game's own copy stands in until the mail is back.
  const messages = useMemo(() => {
    if (fetchedMail?.revision === mailRevision) return fetchedMail.messages;
    return (gameState?.messages ?? EMPTY_MESSAGES).filter((message) =>
      isMessageVisible(message.date, clockDate),
    );
  }, [fetchedMail, mailRevision, gameState?.messages, clockDate]);
  const allMessages = useMemo(() => messages.map(resolveMessage), [messages]);
  const [selectedMessageId, setSelectedMessageId] = useState<string | null>(
    initialMessageId ?? null,
  );
  const [categoryFilter, setCategoryFilter] = useState<string | null>(null);
  const [sortOrder, setSortOrder] = useState<MessageSortOrder>("newest");
  const [bulkSelectionEnabled, setBulkSelectionEnabled] = useState(false);
  const [selectedMessageIds, setSelectedMessageIds] = useState<string[]>([]);
  const [deleteModalState, setDeleteModalState] = useState<DeleteModalState>(null);
  const [effectFeedback, setEffectFeedback] = useState<string | null>(null);
  const [isDeleting, setIsDeleting] = useState(false);
  // A response is applied by the backend as many times as it is asked (a morale hit, a trust change),
  // so while one answer is on its way the response buttons are disabled.
  const [isResolvingAction, setIsResolvingAction] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  const categoryCounts = useMemo(() => {
    const counts = new Map<string, number>();

    for (const message of allMessages) {
      const currentCount = counts.get(message.category) ?? 0;
      counts.set(message.category, currentCount + 1);
    }

    return counts;
  }, [allMessages]);

  const categories = useMemo(() => Array.from(categoryCounts.keys()), [categoryCounts]);

  const filteredMessages = useMemo(
    () => sortInboxMessages(getFilteredMessages(allMessages, categoryFilter), sortOrder),
    [allMessages, categoryFilter, sortOrder],
  );

  const unreadCount = useMemo(
    () => allMessages.filter((message) => !message.read).length,
    [allMessages],
  );

  const selectedMessage = useMemo(
    () => allMessages.find((message) => message.id === selectedMessageId) ?? null,
    [allMessages, selectedMessageId],
  );

  // Only what is on screen counts as selected: a message can leave the view without the filter
  // changing (reading one in the Unread view), and Delete must never remove it unseen.
  const visibleSelectedMessageIds = useMemo(() => {
    const visibleMessageIds = new Set(filteredMessages.map((message) => message.id));
    return selectedMessageIds.filter((messageId) => visibleMessageIds.has(messageId));
  }, [filteredMessages, selectedMessageIds]);

  useEffect(() => {
    const availableMessageIds = new Set(allMessages.map((message) => message.id));

    if (selectedMessageId && !availableMessageIds.has(selectedMessageId)) {
      setSelectedMessageId(null);
    }
  }, [allMessages, selectedMessageId]);

  useEffect(() => {
    if (effectFeedback === null) return;
    const id = setTimeout(() => setEffectFeedback(null), 4000);
    return () => clearTimeout(id);
  }, [effectFeedback]);

  async function handleSelectMessage(messageId: string): Promise<void> {
    setSelectedMessageId(messageId);
    // A refusal belongs to the message whose buttons were pressed.
    setActionError(null);
    const message = allMessages.find((currentMessage) => currentMessage.id === messageId);

    if (message && !message.read) {
      const seq = ++inboxSeqRef.current;
      try {
        const updated = await markMessageRead(messageId);
        if (seq !== inboxSeqRef.current) return;
        keepMail(updated);
      } catch {}
    }
  }

  async function handleAction(
    messageId: string,
    actionId: string,
    optionId?: string,
  ): Promise<void> {
    const message = allMessages.find((currentMessage) => currentMessage.id === messageId);
    const action = message?.actions.find((currentAction) => currentAction.id === actionId);

    if (action && isNavigateAction(action.action_type)) {
      const navigationTarget = getNavigationTarget(action.action_type.NavigateTo.route);
      onNavigate?.(navigationTarget.tab, navigationTarget.context);

      if (!navigationTarget.shouldResolveAction) {
        return;
      }
    }

    setIsResolvingAction(true);
    setActionError(null);
    try {
      const result = await resolveMessageAction(messageId, actionId, optionId);

      showMail(result.game.messages);
      onGameUpdate(result.game);

      if (result.effect || result.effect_i18n_key) {
        const effectParams = result.effect_i18n_params
          ? Object.fromEntries(
              Object.entries(result.effect_i18n_params).map(([key, value]) => [key, String(value)]),
            )
          : undefined;
        const resolvedEffect = resolveBackendText(
          result.effect_i18n_key ?? undefined,
          result.effect ?? "",
          effectParams,
        );
        setEffectFeedback(resolvedEffect);
      }
    } catch (error) {
      setActionError(resolveTranslatedErrorMessage(error));
    } finally {
      setIsResolvingAction(false);
    }
  }

  async function handleMarkAllRead(): Promise<void> {
    const seq = ++inboxSeqRef.current;
    try {
      const updated = await markAllMessagesRead();
      if (seq !== inboxSeqRef.current) return;
      keepMail(updated);
    } catch {}
  }

  async function handleClearOld(): Promise<void> {
    const seq = ++inboxSeqRef.current;
    try {
      const updated = await clearOldMessages();
      if (seq !== inboxSeqRef.current) return;
      keepMail(updated);
      setSelectedMessageId(null);
    } catch {}
  }

  async function handleConfirmDelete(): Promise<void> {
    if (!deleteModalState) {
      return;
    }

    setIsDeleting(true);
    const seq = ++inboxSeqRef.current;

    try {
      let updatedMessages: MessageData[];
      let deletedMessageIds: string[];

      if (deleteModalState.mode === "single") {
        deletedMessageIds = [deleteModalState.messageId];
        updatedMessages = await deleteMessage(deleteModalState.messageId);
      } else {
        deletedMessageIds = deleteModalState.messageIds;
        updatedMessages = await deleteMessages(deleteModalState.messageIds);
        setBulkSelectionEnabled(false);
      }

      if (seq !== inboxSeqRef.current) return;
      keepMail(updatedMessages);
      setSelectedMessageIds((currentIds) =>
        currentIds.filter((messageId) => !deletedMessageIds.includes(messageId)),
      );

      if (selectedMessageId && deletedMessageIds.includes(selectedMessageId)) {
        setSelectedMessageId(null);
      }

      setDeleteModalState(null);
    } catch {
    } finally {
      setIsDeleting(false);
    }
  }

  function handleCloseDeleteModal(): void {
    if (isDeleting) {
      return;
    }

    setDeleteModalState(null);
  }

  function handleSortOrderChange(nextSortOrder: MessageSortOrder): void {
    setSortOrder(nextSortOrder);
  }

  function handleToggleBulkSelectionMode(): void {
    setBulkSelectionEnabled((currentValue) => {
      if (currentValue) {
        setSelectedMessageIds([]);
      }

      return !currentValue;
    });
  }

  function handleToggleSelectAll(): void {
    setSelectedMessageIds((currentIds) =>
      toggleVisibleSelection(
        currentIds,
        filteredMessages.map((message) => message.id),
      ),
    );
  }

  function handleToggleMessageSelection(messageId: string): void {
    setSelectedMessageIds((currentIds) => {
      if (currentIds.includes(messageId)) {
        return currentIds.filter((currentId) => currentId !== messageId);
      }

      return [...currentIds, messageId];
    });
  }

  function handleRequestBulkDelete(): void {
    if (visibleSelectedMessageIds.length === 0) {
      return;
    }

    setDeleteModalState({
      mode: "bulk",
      messageIds: visibleSelectedMessageIds,
    });
  }

  function handleRequestSingleDelete(): void {
    if (!selectedMessage) {
      return;
    }

    setDeleteModalState({
      mode: "single",
      messageId: selectedMessage.id,
      subject: selectedMessage.subject,
    });
  }

  function handleRequestDeleteMessage(messageId: string, subject: string): void {
    setDeleteModalState({
      mode: "single",
      messageId,
      subject,
    });
  }

  // A new view starts with nothing ticked, so Delete only ever removes what is on screen.
  function handleShowAll(): void {
    setSelectedMessageIds([]);
    setCategoryFilter(null);
  }

  function handleShowUnread(): void {
    setSelectedMessageIds([]);
    setCategoryFilter("__unread");
  }

  function handleToggleCategory(category: string): void {
    setSelectedMessageIds([]);
    setCategoryFilter((currentFilter) => {
      if (currentFilter === category) {
        return null;
      }

      return category;
    });
  }

  function handleCloseSelectedMessage(): void {
    setSelectedMessageId(null);
  }

  function handleScoutPlayerClick(playerId: string): void {
    onNavigate?.("__selectPlayer", { messageId: playerId });
  }

  return (
    <div className="flex flex-col h-full">
      <InboxToolbar
        allMessagesCount={allMessages.length}
        bulkSelectionEnabled={bulkSelectionEnabled}
        categories={categories}
        categoryCounts={categoryCounts}
        categoryFilter={categoryFilter}
        selectedMessageCount={visibleSelectedMessageIds.length}
        visibleMessageCount={filteredMessages.length}
        allVisibleSelected={
          filteredMessages.length > 0 &&
          visibleSelectedMessageIds.length === filteredMessages.length
        }
        someVisibleSelected={visibleSelectedMessageIds.length > 0}
        onToggleSelectAll={handleToggleSelectAll}
        sortOrder={sortOrder}
        unreadCount={unreadCount}
        onClearOld={() => {
          void handleClearOld();
        }}
        onDeleteSelected={handleRequestBulkDelete}
        onMarkAllRead={() => {
          void handleMarkAllRead();
        }}
        onShowAll={handleShowAll}
        onShowUnread={handleShowUnread}
        onSortOrderChange={handleSortOrderChange}
        onToggleBulkSelectionMode={handleToggleBulkSelectionMode}
        onToggleCategory={handleToggleCategory}
      />

      {/* The archive below grows with each page of old mail: past this height the page scrolls,
          rather than the open message shrinking to nothing. */}
      <div className="flex-1 flex gap-0 rounded-xl overflow-hidden border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-800 min-h-72">
        <InboxMessageListPane
          bulkSelectionEnabled={bulkSelectionEnabled}
          filteredMessages={filteredMessages}
          hasSelectedMessage={selectedMessage !== null}
          language={i18n.language}
          selectedMessageId={selectedMessageId}
          selectedMessageIds={selectedMessageIds}
          onRequestDeleteMessage={(message) => {
            handleRequestDeleteMessage(message.id, message.subject);
          }}
          onRequestMarkMessageRead={(messageId) => {
            void handleSelectMessage(messageId);
          }}
          onSelectMessage={(messageId) => {
            void handleSelectMessage(messageId);
          }}
          onToggleMessageSelection={handleToggleMessageSelection}
        />

        <div className="flex-1 flex flex-col min-w-0">
          <InboxMessageDetailPane
            effectFeedback={effectFeedback}
            currentTeamId={currentTeamId}
            currentTeamName={currentTeamName}
            language={i18n.language}
            knowledgeRevision={knowledgeRevision}
            gameRevision={gameState?.revision ?? 0}
            competitions={gameState?.competitions}
            selectedMessage={selectedMessage}
            isActionInFlight={isResolvingAction}
            actionError={actionError}
            onAction={(messageId, actionId, optionId) => {
              void handleAction(messageId, actionId, optionId);
            }}
            onCloseSelectedMessage={handleCloseSelectedMessage}
            onRequestDelete={handleRequestSingleDelete}
            onScoutPlayerClick={handleScoutPlayerClick}
          />
        </div>
      </div>

      <ArchivedMessages />

      <InboxDeleteConfirmModal
        deleteModalState={deleteModalState}
        isDeleting={isDeleting}
        onCancel={handleCloseDeleteModal}
        onConfirm={() => {
          void handleConfirmDelete();
        }}
      />
    </div>
  );
}
