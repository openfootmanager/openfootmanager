import { useState } from "react";
import { useTranslation } from "react-i18next";
import { invokeForCareer } from "../../services/careerInvoke";
import { resolveBackendError } from "../../utils/backendI18n";
import { extractErrorMessage } from "../../utils/errorText";
import type { TeamTalkTone } from "./types";

interface Reaction {
  player_id: string;
  player_name: string;
  old_morale: number;
  new_morale: number;
  delta: number;
}

export function useTeamTalk() {
  const { t } = useTranslation();
  const [selectedTalk, setSelectedTalk] = useState<TeamTalkTone | null>(null);
  const [talkPending, setTalkPending] = useState(false);
  const [talkError, setTalkError] = useState<string | null>(null);
  const [reactions, setReactions] = useState<Reaction[] | null>(null);

  const handleDeliverTalk = async () => {
    if (!selectedTalk || talkPending) return;
    setTalkPending(true);
    setTalkError(null);
    try {
      const results = await invokeForCareer<Reaction[]>("apply_team_talk", { tone: selectedTalk });
      setReactions(results);
    } catch (error) {
      const message = extractErrorMessage(error);
      setTalkError(
        message.startsWith("be.error.") ? resolveBackendError(message) : t("match.teamTalkFailed"),
      );
    } finally {
      setTalkPending(false);
    }
  };

  return {
    selectedTalk,
    setSelectedTalk,
    talkPending,
    talkError,
    handleDeliverTalk,
    // A refusal leaves the moment available, even when a successful talk would have no reactions.
    talkDelivered: reactions !== null,
    talkResults: reactions ?? [],
  };
}
