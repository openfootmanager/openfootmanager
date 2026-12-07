import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ThemeProvider } from "../../context/ThemeContext";
import { makeGameState, makeSnapshot } from "./matchScreenFixtures";
import PressConference from "./PressConference";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const invokeMock = vi.mocked(invoke);

Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({ t: (key: string) => key }),
}));

interface SentAnswer {
  question_id: string;
  response_id: string;
  response_text_key: string;
}

// The fixture is a 2-1 home win with no goal events, so the manager of the home side is asked the
// five questions in this order, each with the "win" responses where the result changes them.
const RESULT = "match.press.result.responses.win";
const LATER_QUESTIONS = [
  "match.press.playerFocus.responses.praise",
  "match.press.tactics.responses.detailed",
  "match.press.fans.responses.win.grateful",
];
const LAST_QUESTION = "match.press.ahead.responses";

function responseButton(responseKey: string, state: { pressed?: boolean } = {}) {
  // A response's accessible name is its tone badge followed by its quoted text.
  const name = new RegExp(`${responseKey.replace(/\./g, "\\.")}\\.text`);
  return screen.getByRole("button", { name, ...state });
}

function pick(responseKey: string) {
  fireEvent.click(responseButton(responseKey));
}

function moveOn() {
  fireEvent.click(screen.getByRole("button", { name: "match.nextQuestion" }));
}

function renderConference() {
  const onFinish = vi.fn();
  render(
    <ThemeProvider>
      <PressConference
        snapshot={makeSnapshot()}
        gameState={makeGameState()}
        userSide="Home"
        onFinish={onFinish}
      />
    </ThemeProvider>,
  );
  return { onFinish };
}

/** Answers every question after the first and stops on the last one, answered but not sent. */
function answerTheRemainingQuestions() {
  for (const responseKey of LATER_QUESTIONS) {
    pick(responseKey);
    moveOn();
  }
  pick(`${LAST_QUESTION}.focused`);
}

describe("PressConference", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  /**
   * Given the manager has picked a response to the question in front of them
   * When they pick a different response before moving on
   * Then the other responses were still open to them, and the choice moves to the new one.
   */
  it("lets the manager pick a different response before moving on", () => {
    renderConference();

    pick(`${RESULT}.humble`);
    expect(responseButton(`${RESULT}.confident`)).toBeEnabled();
    expect(responseButton(`${RESULT}.deflect`)).toBeEnabled();

    pick(`${RESULT}.confident`);

    expect(responseButton(`${RESULT}.confident`, { pressed: true })).toBeInTheDocument();
    expect(responseButton(`${RESULT}.humble`, { pressed: false })).toBeInTheDocument();
    expect(responseButton(`${RESULT}.deflect`, { pressed: false })).toBeInTheDocument();
  });

  /**
   * Given the manager changed their mind on a question before moving on
   * When they answer the rest and leave the conference
   * Then the backend is sent the response they settled on for that question, once, and not the
   * one they picked first: the morale and the article follow what they meant to say.
   */
  it("sends the response the manager settled on, not the first one picked", async () => {
    invokeMock.mockResolvedValue({ game: null, morale_delta: 0 });
    const { onFinish } = renderConference();

    pick(`${RESULT}.humble`);
    pick(`${RESULT}.confident`);
    moveOn();
    answerTheRemainingQuestions();
    fireEvent.click(screen.getByRole("button", { name: "match.leaveConference" }));

    await waitFor(() => expect(onFinish).toHaveBeenCalledTimes(1));
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock.mock.calls[0]?.[0]).toBe("submit_press_conference");
    const sent = invokeMock.mock.calls[0]?.[1] as { answers: SentAnswer[] };
    expect(sent.answers.filter((answer) => answer.question_id === "result")).toEqual([
      expect.objectContaining({
        response_id: "confident",
        response_text_key: `${RESULT}.confident.text`,
      }),
    ]);
  });

  /**
   * Given the manager has left the conference and the answers are on their way to the backend
   * When the screen is still showing the last question
   * Then its responses can no longer be changed: what is shown stays what was sent.
   */
  it("holds the responses still while the answers are being sent", () => {
    invokeMock.mockReturnValue(new Promise(() => {}));
    renderConference();

    pick(`${RESULT}.humble`);
    moveOn();
    answerTheRemainingQuestions();
    fireEvent.click(screen.getByRole("button", { name: "match.leaveConference" }));

    expect(responseButton(`${LAST_QUESTION}.focused`, { pressed: true })).toBeDisabled();
    expect(responseButton(`${LAST_QUESTION}.ambitious`)).toBeDisabled();
    expect(responseButton(`${LAST_QUESTION}.curt`)).toBeDisabled();
  });
});
