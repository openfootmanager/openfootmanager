import { renderHook, act } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { sendMatchCommand } from "./matchCommands";
import type { MatchSnapshot } from "./types";
import { useShapeChanges } from "./useShapeChanges";

vi.mock("./matchCommands", () => ({ sendMatchCommand: vi.fn() }));
const mockedSend = vi.mocked(sendMatchCommand);

const SNAPSHOT = { phase: "FirstHalf" } as unknown as MatchSnapshot;

beforeEach(() => {
  mockedSend.mockReset();
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useShapeChanges", () => {
  /**
   * Given the engine refuses a formation change with a translation key
   * When the manager changes the formation
   * Then the snapshot is not taken, and the refusal is kept to be shown.
   */
  it("keeps the engine's refusal of a formation change", async () => {
    mockedSend.mockRejectedValue("be.error.liveMatch.unknownFormation");
    const onSnapshot = vi.fn();
    const { result } = renderHook(() => useShapeChanges("Home", onSnapshot));

    await act(() => result.current.changeFormation("9-9-9"));

    expect(result.current.failure).toBe("be.error.liveMatch.unknownFormation");
    expect(onSnapshot).not.toHaveBeenCalled();
  });

  /**
   * Given the engine refuses a play style
   * When the manager changes the play style
   * Then the refusal is kept, exactly as for a formation.
   */
  it("keeps the engine's refusal of a play style change", async () => {
    mockedSend.mockRejectedValue("be.error.liveMatch.unknownPlayStyle");
    const { result } = renderHook(() => useShapeChanges("Home", vi.fn()));

    await act(() => result.current.changePlayStyle("Nonsense"));

    expect(result.current.failure).toBe("be.error.liveMatch.unknownPlayStyle");
  });

  /**
   * Given a refusal showing
   * When the next change is taken
   * Then the refusal goes, and the engine's snapshot is passed on.
   */
  it("clears the refusal when the next change works", async () => {
    mockedSend.mockRejectedValueOnce("be.error.liveMatch.unknownFormation");
    mockedSend.mockResolvedValueOnce(SNAPSHOT);
    const onSnapshot = vi.fn();
    const { result } = renderHook(() => useShapeChanges("Home", onSnapshot));
    await act(() => result.current.changeFormation("9-9-9"));

    await act(() => result.current.changeFormation("4-3-3"));

    expect(result.current.failure).toBeNull();
    expect(onSnapshot).toHaveBeenCalledWith(SNAPSHOT);
    expect(mockedSend).toHaveBeenLastCalledWith({
      ChangeFormation: { side: "Home", formation: "4-3-3" },
    });
  });

  /**
   * Given the engine's refusal reaching the screen as an Error rather than a bare string
   * When the manager changes the formation
   * Then the kept refusal is the message itself, so it still resolves to its translation.
   */
  it("keeps the message of a refusal that arrives as an Error", async () => {
    mockedSend.mockRejectedValue(new Error("be.error.liveMatch.unknownFormation"));
    const { result } = renderHook(() => useShapeChanges("Home", vi.fn()));

    await act(() => result.current.changeFormation("9-9-9"));

    expect(result.current.failure).toBe("be.error.liveMatch.unknownFormation");
  });

  /**
   * Given a spectator (no side)
   * When a change is asked for
   * Then nothing is sent and nothing is shown.
   */
  it("sends nothing for a spectator", async () => {
    const { result } = renderHook(() => useShapeChanges(null, vi.fn()));

    await act(() => result.current.changeFormation("4-3-3"));

    expect(mockedSend).not.toHaveBeenCalled();
    expect(result.current.failure).toBeNull();
  });

  /**
   * Given a formation change sent and not yet answered
   * When the engine then answers it
   * Then it is pending until the answer's snapshot has been passed on, and not after.
   */
  it("says a formation change is pending until it is answered", async () => {
    let answer: (next: MatchSnapshot) => void = () => undefined;
    mockedSend.mockReturnValue(new Promise<MatchSnapshot>((resolve) => (answer = resolve)));
    const onSnapshot = vi.fn();
    const { result } = renderHook(() => useShapeChanges("Home", onSnapshot));

    act(() => void result.current.changeFormation("5-3-2"));
    expect(result.current.formationPending).toBe(true);

    await act(async () => answer(SNAPSHOT));

    expect(result.current.formationPending).toBe(false);
    expect(onSnapshot).toHaveBeenCalledWith(SNAPSHOT);
  });

  /**
   * Given a formation change the engine refuses
   * When the refusal comes back
   * Then nothing is left pending.
   */
  it("is no longer pending after a refused formation change", async () => {
    mockedSend.mockRejectedValue("be.error.liveMatch.unknownFormation");
    const { result } = renderHook(() => useShapeChanges("Home", vi.fn()));

    await act(() => result.current.changeFormation("9-9-9"));

    expect(result.current.formationPending).toBe(false);
  });
});
