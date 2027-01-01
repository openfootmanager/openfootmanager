import { useState } from "react";
import type { GameStateData } from "../../store/gameStore";
import { extractErrorMessage } from "../../utils/errorText";
import { resolveCommandError } from "../../utils/backendI18n";
import { invokeForCareer } from "../../services/careerInvoke";

export interface PressQuestion {
  id: string;
  playerId?: string;
  journalist: string;
  outlet: string;
  question: string;
  responses: PressResponse[];
}

export interface PressResponse {
  id: string;
  tone: string;
  text: string;
  textKey: string;
  textParams?: Record<string, string>;
}

interface AnswerPayload {
  question_id: string;
  response_id: string;
  response_tone: string;
  response_text: string;
  response_text_key: string;
  response_text_params?: Record<string, string>;
  question_text: string;
  player_id?: string;
}

export function usePressConference(
  questions: PressQuestion[],
  onFinish: () => void,
  onGameUpdate?: (game: GameStateData) => void,
) {
  const [currentIdx, setCurrentIdx] = useState(0);
  const [answers, setAnswers] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const currentQ = questions[currentIdx];
  const isLastQuestion = currentIdx === questions.length - 1;
  const hasAnswered = currentQ ? !!answers[currentQ.id] : false;

  const handleAnswer = (responseId: string) => {
    if (!currentQ) return;
    setAnswers((prev) => ({ ...prev, [currentQ.id]: responseId }));
  };

  const submitToBackend = async () => {
    setError(null);
    setSubmitting(true);
    try {
      const payloads: AnswerPayload[] = questions
        .map((q) => {
          const rid = answers[q.id];
          const resp = q.responses.find((r) => r.id === rid);
          return {
            question_id: q.id,
            response_id: rid || "",
            response_tone: resp?.tone || "",
            response_text: resp?.text || "",
            response_text_key: resp?.textKey || "",
            response_text_params: resp?.textParams,
            question_text: q.question,
            player_id: q.playerId || "",
          };
        })
        .filter((p) => p.response_id);

      const result = await invokeForCareer<{
        game: GameStateData;
        morale_delta: number;
      }>("submit_press_conference", {
        answers: payloads,
      });
      if (result.game && onGameUpdate) {
        onGameUpdate(result.game);
      }
    } catch (err) {
      setError(resolveCommandError(err));
      // An unknown answer can be on any page. Keep the answers for a transient failure.
      if (extractErrorMessage(err) === "be.error.liveMatch.unknownPressAnswer") {
        setAnswers({});
        setCurrentIdx(0);
      }
      return;
    } finally {
      setSubmitting(false);
    }
    onFinish();
  };

  const handleNext = () => {
    if (isLastQuestion) {
      submitToBackend();
    } else {
      setCurrentIdx((prev) => prev + 1);
    }
  };

  return {
    currentIdx,
    currentQ,
    isLastQuestion,
    hasAnswered,
    answers,
    error,
    submitting,
    handleAnswer,
    handleNext,
  };
}
