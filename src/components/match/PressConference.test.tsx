import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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

function answerQuestions() {
  const finish = vi.fn();
  const update = vi.fn();
  render(
    <ThemeContext.Provider value={{ theme: "dark", isDark: true, toggleTheme: vi.fn() }}>
      <PressConference
        snapshot={makeSnapshot()}
        userSide="Home"
        gameState={makeGameState()}
        onFinish={finish}
        onGameUpdate={update}
      />
    </ThemeContext.Provider>,
  );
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

/** Given five answers, when the conference succeeds, then the manager leaves with the updated game. */
it("finishes the conference after the answers are accepted", async () => {
  const game = makeGameState();
  vi.mocked(invoke).mockResolvedValueOnce({ game, morale_delta: 2 });
  const { finish, update } = answerQuestions();
  await waitFor(() => expect(finish).toHaveBeenCalledOnce());
  expect(update).toHaveBeenCalledWith(game);
});
