import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { i18nReady } from "../i18n";
import SimLab from "./SimLab";

const invokeMock = vi.fn((_command: string, _args?: unknown) => new Promise(() => undefined));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args?: unknown) => invokeMock(command, args),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: { games?: number }) => `${key}:${options?.games ?? ""}`,
  }),
}));

describe("SimLab", () => {
  /** Given a rejected formation, when a batch fails, then the lab shows its translated error. */
  it("explains a refused formation in the manager's language", async () => {
    await i18nReady;
    invokeMock.mockRejectedValueOnce("be.error.customTactic.invalidFormation");
    render(<SimLab />);
    fireEvent.click(screen.getByRole("button", { name: /Run/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That formation isn't one the game knows.",
    );
  });

  /** Given a blank seed, when a batch finishes, then Benchmark shows the seed without autofilling. */
  it("shows the returned seed and lets the user replay it manually", async () => {
    const seed = "18446744073709551615";
    invokeMock.mockResolvedValueOnce({
      seed,
      games: 1000,
      home_wins: 400,
      draws: 300,
      away_wins: 300,
      home_win_pct: 40,
      draw_pct: 30,
      away_win_pct: 30,
      goals_per_game: 1,
      home_goals_per_game: 0.6,
      away_goals_per_game: 0.4,
      clean_sheet_home_pct: 40,
      btts_pct: 20,
      goals_per_game_hist: [0.2, 0.6, 0.2],
      total_time_secs: 2,
      games_per_sec: 500,
    });
    render(<SimLab />);
    const input = screen.getByLabelText(/Seed/);
    const run = screen.getByRole("button", { name: /Run/ });
    fireEvent.click(run);
    expect(invokeMock).toHaveBeenLastCalledWith("run_sim_batch", {
      config: expect.objectContaining({ seed: null }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Benchmark" }));
    expect(screen.getByText(seed)).toBeVisible();
    expect(input).toHaveDisplayValue("");
    fireEvent.change(input, { target: { value: seed } });
    fireEvent.click(run);
    expect(invokeMock).toHaveBeenLastCalledWith("run_sim_batch", {
      config: expect.objectContaining({ seed }),
    });
  });

  /** Given a valid decimal seed, when submitted, then it is neither rounded nor treated as blank. */
  it.each(["0", "9007199254740993"])("submits the exact seed %s", (seed) => {
    render(<SimLab />);
    fireEvent.change(screen.getByLabelText(/Seed/), { target: { value: seed } });
    fireEvent.click(screen.getByRole("button", { name: /Run/ }));
    expect(invokeMock).toHaveBeenLastCalledWith("run_sim_batch", {
      config: expect.objectContaining({ seed }),
    });
  });

  /** Given an invalid seed, when edited, then Run stays disabled until the input is valid. */
  it.each(["-1", "+1", "1.2", "1e3", " 2", "18446744073709551616"])(
    "blocks invalid seed %s",
    (seed) => {
      render(<SimLab />);
      const input = screen.getByLabelText(/Seed/);
      const run = screen.getByRole("button", { name: /Run/ });
      fireEvent.change(input, { target: { value: seed } });
      expect(input).toBeInvalid();
      expect(run).toBeDisabled();
      fireEvent.change(input, { target: { value: "" } });
      expect(run).toBeEnabled();
    },
  );

  /**
   * Given a batch submitted for 1,000 games
   * When the games field is changed to 5,000 while it still runs
   * Then the status announces the submitted 1,000, not the edited 5,000.
   */
  it("announces the game count the running batch was submitted with", async () => {
    render(<SimLab />);

    fireEvent.click(screen.getByRole("button", { name: /Run/ }));

    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent("simLab.simulatingGames:1000"),
    );
    expect(invokeMock).toHaveBeenCalledWith(
      "run_sim_batch",
      expect.objectContaining({ config: expect.objectContaining({ games: 1000 }) }),
    );

    fireEvent.change(screen.getByLabelText(/Games/), { target: { value: "5000" } });

    expect(screen.getByRole("status")).toHaveTextContent("simLab.simulatingGames:1000");
  });
});
