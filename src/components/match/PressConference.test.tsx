import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps } from "react";
import { expect, it, vi } from "vitest";
import { ThemeContext } from "../../context/ThemeContext";
import { i18nReady } from "../../i18n";
import { makeGameState, makeSnapshot } from "./matchScreenFixtures";
import PressConference from "./PressConference";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key }),
}));

function renderConference(
  match: Pick<ComponentProps<typeof PressConference>, "snapshot" | "userResult"> = {
    snapshot: makeSnapshot(),
    userResult: "win",
  },
) {
  const finish = vi.fn();
  const update = vi.fn();
  render(
    <ThemeContext.Provider value={{ theme: "dark", isDark: true, toggleTheme: vi.fn() }}>
      <PressConference
        {...match}
        userSide="Home"
        gameState={makeGameState()}
        onFinish={finish}
        onGameUpdate={update}
      />
    </ThemeContext.Provider>,
  );
  return { finish, update };
}

function answerQuestions() {
  const { finish, update } = renderConference();
  for (const question of ["result", "playerFocus", "tactics", "fans", "ahead"]) {
    const options = screen.getAllByRole("button", {
      name: new RegExp(`match.press.${question}.responses`),
    });
    fireEvent.click(options[0]);
    fireEvent.click(
      screen.getByRole("button", {
        name: question === "ahead" ? "match.leaveConference" : "match.nextQuestion",
      }),
    );
  }
  return { finish, update };
}

/** Given five answers, when one is refused, then the manager sees the refusal and can answer again. */
it("keeps the conference open after an unknown answer", async () => {
  await i18nReady;
  vi.mocked(invoke).mockRejectedValueOnce("be.error.liveMatch.unknownPressAnswer");
  const { finish, update } = answerQuestions();
  expect(await screen.findByRole("alert")).toHaveTextContent("Unknown press conference answer");
  expect(finish).not.toHaveBeenCalled();
  expect(update).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: /result.responses.win.humble/ })).toBeEnabled();
});

/** Given a submission that fails before the command runs, when the alert appears, then it hides the diagnostic and allows a retry. */
it("shows a translated message when the conference arguments cannot be read", async () => {
  await i18nReady;
  vi.mocked(invoke).mockRejectedValueOnce(
    "invalid args `answers` for command `submit_press_conference`: missing field `response_id`",
  );
  const { finish, update } = answerQuestions();
  expect(await screen.findByRole("alert")).toHaveTextContent(/^Something went wrong$/);
  expect(screen.getByRole("button", { name: "match.leaveConference" })).toBeEnabled();
  expect(finish).not.toHaveBeenCalled();
  expect(update).not.toHaveBeenCalled();
});

/** Given a temporary failure, when the manager retries, then the same answers are sent and the conference finishes once. */
it("retries a failed submission without losing the answers", async () => {
  await i18nReady;
  const game = makeGameState();
  const submit = vi.mocked(invoke).mockClear();
  submit.mockRejectedValueOnce("Connection lost").mockResolvedValueOnce({ game, morale_delta: 2 });
  const { finish, update } = answerQuestions();
  await screen.findByRole("alert");
  fireEvent.click(screen.getByRole("button", { name: "match.leaveConference" }));
  await waitFor(() => expect(finish).toHaveBeenCalledOnce());
  expect(submit).toHaveBeenCalledTimes(2);
  expect(submit).toHaveBeenLastCalledWith(
    "submit_press_conference",
    expect.objectContaining({
      answers: ["humble", "praise", "detailed", "grateful", "focused"].map((response_id) =>
        expect.objectContaining({ response_id }),
      ),
    }),
  );
  expect(submit.mock.calls[1]).toEqual(submit.mock.calls[0]);
  expect(update).toHaveBeenCalledWith(game);
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

/** Given five answers, when the conference succeeds, then the manager leaves with the updated game. */
it("finishes the conference after the answers are accepted", async () => {
  const game = makeGameState();
  vi.mocked(invoke).mockResolvedValueOnce({ game, morale_delta: 2 });
  const { finish, update } = answerQuestions();
  await waitFor(() => expect(finish).toHaveBeenCalledOnce());
  expect(update).toHaveBeenCalledWith(game);
});

/** Given an answer, when every reply is locked, then the chosen one stays marked in grey. */
it("distinguishes the answer after the responses are disabled", async () => {
  await i18nReady;
  renderConference();
  fireEvent.click(screen.getByRole("button", { name: /result.responses.win.humble/ }));
  const answer = screen.getByRole("button", { name: /result.responses.win.humble/, pressed: true });
  const other = screen.getByRole("button", { name: /win.confident/, pressed: false });
  expect(answer).toBeDisabled();
  expect(answer).toHaveClass(
    "forced-colors:disabled:underline",
    "forced-colors:disabled:**:underline",
  );
  expect(other).not.toHaveClass("forced-colors:disabled:underline");
});

/**
 * Given a cup tie drawn 1-1 and settled on penalties, which the backend says the club won, or lost
 * When the press conference opens
 * Then the first question is about that win or defeat and how it came, with the answers that fit it,
 *      and nobody is asked whether the draw was fair
 */
it.each(["win", "loss"] as const)(
  "asks about a %s on penalties, not about a draw",
  (userResult) => {
    const snapshot = {
      ...makeSnapshot(),
      home_score: 1,
      away_score: 1,
      penalty_shootout: {
        home_taken: 5,
        away_taken: 5,
        home_scored: userResult === "win" ? 5 : 3,
        away_scored: 4,
        sudden_death: false,
      },
    };

    renderConference({ snapshot, userResult });

    expect(
      screen.getByText(new RegExp(`match\\.press\\.result\\.questions\\.${userResult}OnPenalties`)),
    ).toBeInTheDocument();
    expect(
      screen.getAllByRole("button", { name: new RegExp(`result\\.responses\\.${userResult}\\.`) }),
    ).toHaveLength(3);
  },
);
