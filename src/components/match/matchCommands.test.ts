import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import {
  matchCommandsAnswered,
  resetMatchCommands,
  sendMatchCommand,
  sendPlayerMove,
  sendPlayerPlacement,
} from "./matchCommands";
import type { MatchSnapshot } from "./types";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);
const snapshot = (label: string) => ({ label }) as unknown as MatchSnapshot;

const deferred = <T>() => {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

describe("sendMatchCommand", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given two commands sent back to back, the first slow
   * When the first is still in flight
   * Then the second is not sent yet, so the engine sees them in the order they were given and the
   *      snapshots come back in that order, the last one being the second command's.
   */
  it("sends commands one at a time, in order, so the newest snapshot is the last", async () => {
    const first = deferred<MatchSnapshot>();
    const second = deferred<MatchSnapshot>();
    mockedInvoke.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    const seen: string[] = [];

    const a = sendMatchCommand({ ChangePlayStyle: { side: "Home", play_style: "A" } }).then((s) =>
      seen.push((s as unknown as { label: string }).label),
    );
    const b = sendMatchCommand({ ChangePlayStyle: { side: "Home", play_style: "B" } }).then((s) =>
      seen.push((s as unknown as { label: string }).label),
    );
    await Promise.resolve();
    expect(mockedInvoke).toHaveBeenCalledTimes(1);

    first.resolve(snapshot("first"));
    await a;
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
    second.resolve(snapshot("second"));
    await b;

    expect(seen).toEqual(["first", "second"]);
  });

  /**
   * Given the first command is refused
   * When a second one is sent behind it
   * Then the second still goes out, and the first's refusal reaches only the first caller.
   */
  it("keeps going after a refused command", async () => {
    mockedInvoke
      .mockRejectedValueOnce("be.error.roleNotValidForPosition")
      .mockResolvedValueOnce(snapshot("second"));

    const first = sendMatchCommand({ ChangePlayerRole: {} });
    const second = sendMatchCommand({ ChangePlayStyle: {} });

    await expect(first).rejects.toBe("be.error.roleNotValidForPosition");
    await expect(second).resolves.toEqual(snapshot("second"));
  });

  /**
   * Given a command in match A whose invoke never answers
   * When a new live session begins for match B
   * Then B's first command goes out at once instead of waiting behind A's.
   */
  it("does not let a hung command in one match block the next match", async () => {
    mockedInvoke.mockReturnValueOnce(new Promise(() => {})).mockResolvedValueOnce(snapshot("b"));
    void sendMatchCommand({ ChangePlayStyle: { side: "Home", play_style: "A" } });

    resetMatchCommands();
    const inMatchB = sendMatchCommand({ ChangePlayStyle: { side: "Home", play_style: "B" } });

    await expect(inMatchB).resolves.toEqual(snapshot("b"));
  });

  /**
   * Given a command queued behind a slow one in career 7, and the screen then showing career 8
   * When the queued command's turn comes
   * Then it goes out with career 7's token, the one it was asked in.
   */
  it("sends the token of the career a command was asked in, not the one showing at its turn", async () => {
    const first = deferred<MatchSnapshot>();
    mockedInvoke.mockReturnValueOnce(first.promise).mockResolvedValue(snapshot("queued"));
    useGameStore.setState({ gameState: { career_token: 7 } as unknown as GameStateData });

    const slow = sendMatchCommand({ ChangePlayStyle: { side: "Home", play_style: "A" } });
    const queued = sendMatchCommand({ ChangeFormation: { side: "Home", formation: "4-3-3" } });
    useGameStore.setState({ gameState: { career_token: 8 } as unknown as GameStateData });
    first.resolve(snapshot("slow"));
    await Promise.all([slow, queued]);

    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "apply_match_command", {
      command: { ChangeFormation: { side: "Home", formation: "4-3-3" } },
      careerToken: 7,
    });
  });
});

describe("sendPlayerPlacement", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    resetMatchCommands();
    // The career on screen: its token rides with every write.
    useGameStore.setState({ gameState: { career_token: 3 } as unknown as GameStateData });
  });

  /**
   * Given a swap still in flight
   * When a player is stood at a spot straight after it
   * Then the placement waits for the swap's answer and is then sent to place_live_match_player
   *      with the player, the spot and the career's token: the two reach the match in the order
   *      they were made, so the later snapshot is the placement's.
   */
  it("sends a placement after the commands before it, to the placement command", async () => {
    const swap = deferred<MatchSnapshot>();
    mockedInvoke.mockReturnValueOnce(swap.promise).mockResolvedValueOnce(snapshot("placed"));

    const swapped = sendMatchCommand({
      SwapStarters: { side: "Home", player_a_id: "a", player_b_id: "b" },
    });
    const placed = sendPlayerPlacement("a", { depth: 68, lateral: 37 });
    await Promise.resolve();
    expect(mockedInvoke).toHaveBeenCalledTimes(1);

    swap.resolve(snapshot("swapped"));
    await swapped;
    expect((await placed) as unknown as { label: string }).toEqual({ label: "placed" });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "place_live_match_player", {
      careerToken: 3,
      playerId: "a",
      spot: { depth: 68, lateral: 37 },
    });
  });

  /**
   * Given a player stood somewhere for this match
   * When he is put back where his slot is drawn
   * Then the placement command is asked with no spot.
   */
  it("puts a player back by sending no spot", async () => {
    mockedInvoke.mockResolvedValue(snapshot("put back"));

    await sendPlayerPlacement("a", null);

    expect(mockedInvoke).toHaveBeenCalledWith("place_live_match_player", {
      careerToken: 3,
      playerId: "a",
      spot: null,
    });
  });
});

describe("sendPlayerMove", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    resetMatchCommands();
    useGameStore.setState({ gameState: { career_token: 3 } as unknown as GameStateData });
  });

  /**
   * Given the away side's manager let one starter go on another
   * When the move is sent
   * Then the match is given the one swap command, for the away side, naming both players.
   */
  it("sends a swap as the swap-starters match command for the manager's side", async () => {
    mockedInvoke.mockResolvedValue(snapshot("swapped"));

    await sendPlayerMove("Away", "a", { kind: "swap", withPlayerId: "b" });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(mockedInvoke).toHaveBeenCalledWith("apply_match_command", {
      careerToken: 3,
      command: { SwapStarters: { side: "Away", player_a_id: "a", player_b_id: "b" } },
    });
  });

  /**
   * Given a manager let a starter go on open pitch
   * When the move is sent
   * Then the match is asked to stand him at that spot, through the placement command.
   */
  it("sends a placement as the placement command", async () => {
    mockedInvoke.mockResolvedValue(snapshot("placed"));

    await sendPlayerMove("Home", "a", { kind: "place", spot: { depth: 80, lateral: 50 } });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(mockedInvoke).toHaveBeenCalledWith("place_live_match_player", {
      careerToken: 3,
      playerId: "a",
      spot: { depth: 80, lateral: 50 },
    });
  });
});

describe("matchCommandsAnswered", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    resetMatchCommands();
    useGameStore.setState({ gameState: { career_token: 5 } as unknown as GameStateData });
  });

  /**
   * Given two commands sent back to back, neither answered
   * When the screen waits for the commands to be answered
   * Then the wait is over only once the second has been answered too, not after the first.
   */
  it("waits until every command asked so far has been answered", async () => {
    const first = deferred<MatchSnapshot>();
    const second = deferred<MatchSnapshot>();
    mockedInvoke.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    void sendMatchCommand({ ChangeFormation: { side: "Home", formation: "4-3-3" } });
    void sendPlayerPlacement("p1", { depth: 60, lateral: 40 });
    let answered = false;
    void matchCommandsAnswered().then(() => {
      answered = true;
    });

    first.resolve(snapshot("first"));
    await Promise.resolve();
    await Promise.resolve();
    expect(answered).toBe(false);

    second.resolve(snapshot("second"));
    await vi.waitFor(() => expect(answered).toBe(true));
  });

  /**
   * Given a command the match refuses
   * When the screen waits for the commands to be answered
   * Then the wait is over once it is refused: a refusal is an answer, and the wait does not fail.
   */
  it("counts a refused command as answered", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.liveMatch.preMatchSwapTooLate");
    const refused = sendMatchCommand({ ChangeFormation: { side: "Home", formation: "4-3-3" } });

    await expect(matchCommandsAnswered()).resolves.toBeUndefined();
    await expect(refused).rejects.toBe("be.error.liveMatch.preMatchSwapTooLate");
  });

  /**
   * Given no command on its way
   * When the screen waits for the commands to be answered
   * Then the wait is over at once.
   */
  it("is over at once when nothing is on its way", async () => {
    await expect(matchCommandsAnswered()).resolves.toBeUndefined();
  });
});
