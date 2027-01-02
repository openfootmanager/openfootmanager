import { act, renderHook, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { type GameStateData, useGameStore } from "../../store/gameStore";
import { useTacticsLibrary } from "./useTacticsLibrary";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
// One `t` for every render, as the real hook gives: a new one each render would re-run the effects
// keyed on it, and repair what a test is after.
vi.mock("react-i18next", () => {
  const translation = {
    t: (key: string, fallback?: unknown) => (typeof fallback === "string" ? fallback : key),
    i18n: { language: "en" },
  };
  return {
    initReactI18next: { type: "3rdParty", init: () => {} },
    useTranslation: () => translation,
  };
});

const mockedInvoke = vi.mocked(invoke);

/** A promise settled by hand, so a test decides which reply arrives when. */
function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const career = (managerId: string, careerToken = 0) =>
  ({
    clock: { current_date: "2026-08-01", start_date: "2026-08-01" },
    career_token: careerToken,
    teams: [],
    players: [],
    competitions: [],
    manager: { id: managerId, team_id: null },
  }) as unknown as GameStateData;

const wire = (id: string, name = id) => ({
  id,
  name,
  description: "",
  formation: "4-4-2",
  playStyle: "Balanced",
});

// The picker lists a tactic where its name sorts, and a made tactic's name carries its random id, so
// a test compares the set of ids, not their order.
const customIds = (result: { current: ReturnType<typeof useTacticsLibrary> }) =>
  result.current.tacticLibrary.filter((entry) => entry.type === "custom").map((entry) => entry.id);

const callsTo = (command: string) => mockedInvoke.mock.calls.filter(([c]) => c === command);

function mount(initialGame = career("mgr1")) {
  return renderHook(
    ({ game, formation = "4-4-2" }: { game: GameStateData; formation?: string }) =>
      useTacticsLibrary({
        gameState: game,
        formation,
        activePlayStyle: "Balanced",
        initialPreset: null,
        onApplyPreset: vi.fn(),
        onKeepInstructions: vi.fn(),
        onGameUpdate: vi.fn(),
        onWriteError: vi.fn(),
        onWriteSaved: vi.fn(),
      }),
    { initialProps: { game: initialGame } as { game: GameStateData; formation?: string } },
  );
}

describe("useCustomTacticStore timing (#1438)", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    useGameStore.getState().setGameActive(true);
  });

  /**
   * Given two tactics made one after the other, the first one's save still out
   * When the first save's reply arrives (the whole list as the save has it, so without the second)
   * Then the picker still holds the second tactic and it is still the active one: a reply that
   *      predates it must not drop what the manager just made. Its own reply then lists both.
   */
  it("keeps a tactic made after an earlier save's reply was asked for", async () => {
    const replies: Array<ReturnType<typeof deferred<unknown[]>>> = [];
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") return [];
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const reply = deferred<unknown[]>();
        replies.push(reply);
        return reply.promise;
      }
      return { modified: false };
    });
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));

    act(() => result.current.handleCreateCustomTactic());
    const first = result.current.activeTactic.id;
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    act(() => result.current.handleCreateCustomTactic());
    const second = result.current.activeTactic.id;
    expect(second).not.toBe(first);
    expect([...customIds(result)].sort()).toEqual([first, second].sort());

    await act(async () => replies[0].resolve([wire(first)]));

    expect([...customIds(result)].sort()).toEqual([first, second].sort());
    expect(result.current.activeTactic.id).toBe(second);
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(2));
    await act(async () => replies[1].resolve([wire(second), wire(first)]));
    expect([...customIds(result)].sort()).toEqual([first, second].sort());
    expect(result.current.activeTactic.id).toBe(second);
  });

  /**
   * Given the save's list answered but the question whether the old browser library is still to be
   *       imported was refused
   * When the load settles
   * Then the library shows the tactics the save listed (and Save is on): a failed step after the list
   *      must not leave the player with an empty library.
   */
  it("shows the list it read when the import bookkeeping fails", async () => {
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") return [wire("a", "Away")];
      if (command === "legacy_tactics_import_pending") throw new Error("the save is busy");
      return { modified: false };
    });

    const { result } = mount();

    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    expect(customIds(result)).toEqual(["a"]);
  });

  /**
   * Given career A's library on screen, and another career opened whose list is still out
   * When the new career's load has not answered
   * Then A's tactics are gone from the picker (they are not this career's), and the new career's
   *      list replaces them when it answers.
   */
  it("does not show the old career's tactics while the new career's load is out", async () => {
    const newList = deferred<unknown[]>();
    let lists = 0;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") {
        lists += 1;
        return lists === 1 ? [wire("a", "Away")] : newList.promise;
      }
      if (command === "legacy_tactics_import_pending") return false;
      return { modified: false };
    });
    const { result, rerender } = mount(career("mgr1"));
    await waitFor(() => expect(customIds(result)).toEqual(["a"]));

    rerender({ game: career("mgr2") });
    act(() => useGameStore.getState().setGameActive(true));

    await waitFor(() => expect(callsTo("list_custom_tactics")).toHaveLength(2));
    expect(customIds(result)).toEqual([]);
    await act(async () => newList.resolve([wire("b", "Home")]));
    expect(customIds(result)).toEqual(["b"]);
  });

  /**
   * Given a library on screen, and the same career reloaded under a new career token (its list out)
   * When the reload has not answered
   * Then the tactics stay on screen: it is the same career's library, and emptying it would drop the
   *      active tactic to a preset for the length of the call.
   */
  it("keeps the library on screen while the same career reloads under a new token", async () => {
    const reload = deferred<unknown[]>();
    let lists = 0;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") {
        lists += 1;
        return lists === 1 ? [wire("a", "Away")] : reload.promise;
      }
      if (command === "legacy_tactics_import_pending") return false;
      return { modified: false };
    });
    const { result, rerender } = mount(career("mgr1", 0));
    await waitFor(() => expect(customIds(result)).toEqual(["a"]));

    rerender({ game: career("mgr1", 1) });

    await waitFor(() => expect(callsTo("list_custom_tactics")).toHaveLength(2));
    expect(customIds(result)).toEqual(["a"]);
    await act(async () => reload.resolve([wire("a", "Away")]));
    expect(customIds(result)).toEqual(["a"]);
  });

  /**
   * Given two tactics made, the first one's save still out, and the second then deleted
   * When the first save's reply arrives (a list without the second)
   * Then the deleted tactic stays out of the picker, while its own save and its delete are still
   *      waiting, and after the delete has answered: a pending delete is not undone by an older reply.
   */
  it("keeps a deleted tactic out of the picker while earlier saves answer", async () => {
    const saves: Array<ReturnType<typeof deferred<unknown[]>>> = [];
    const deleteReply = deferred<unknown[]>();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") return [];
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const reply = deferred<unknown[]>();
        saves.push(reply);
        return reply.promise;
      }
      if (command === "delete_custom_tactic") return deleteReply.promise;
      return { modified: false };
    });
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    act(() => result.current.handleCreateCustomTactic());
    const first = result.current.activeTactic.id;
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    act(() => result.current.handleCreateCustomTactic());
    const second = result.current.activeTactic.id;
    await waitFor(() => expect(result.current.canDeleteTactic).toBe(true));
    act(() => result.current.handleDeleteTactic());
    expect(customIds(result)).toEqual([first]);

    await act(async () => saves[0].resolve([wire(first)]));
    expect(customIds(result)).toEqual([first]);

    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(2));
    await act(async () => saves[1].resolve([wire(second), wire(first)]));
    expect(customIds(result)).toEqual([first]);

    await waitFor(() => expect(callsTo("delete_custom_tactic")).toHaveLength(1));
    expect(customIds(result)).toEqual([first]);
    await act(async () => deleteReply.resolve([wire(first)]));
    expect(customIds(result)).toEqual([first]);
  });

  /**
   * Given a saved tactic saved twice in a row, the setup changed in between, and the first save's
   *       reply still out (it carries the tactic as it was first saved)
   * When the first save's reply arrives
   * Then the picker keeps the newer save's optimistic tactic: an older answer must not put back the
   *      older fields, nor clear what the newer save still waits for.
   */
  it("keeps the newer save's fields when an older save of the same tactic answers", async () => {
    const saves: Array<ReturnType<typeof deferred<unknown[]>>> = [];
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_custom_tactics") return [];
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const reply = deferred<unknown[]>();
        saves.push(reply);
        return reply.promise;
      }
      return { modified: false };
    });
    const { result, rerender } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    act(() => result.current.handleCreateCustomTactic());
    const id = result.current.activeTactic.id;
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    await act(async () => saves[0].resolve([{ ...wire(id), formation: "4-4-2" }]));
    await waitFor(() => expect(result.current.canDeleteTactic).toBe(true));

    // Two saves of the same tactic: the first under 4-4-2 (held), then the setup moves to 4-3-3.
    await act(async () => {
      void result.current.handleSaveTactic();
    });
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(2));
    rerender({ game: career("mgr1"), formation: "4-3-3" });
    await act(async () => {
      void result.current.handleSaveTactic();
    });
    const shownFormation = () =>
      result.current.tacticLibrary.find((entry) => entry.id === id)?.formation;
    expect(shownFormation()).toBe("4-3-3");

    await act(async () => saves[1].resolve([{ ...wire(id), formation: "4-4-2" }]));

    expect(shownFormation()).toBe("4-3-3");
  });

  /**
   * A backend faithful to `current_tactic`: what a save stores is the team's formation as it
   * stands when the save arrives, whatever the draft says. `teamFormation` is what the team has;
   * a manual write changes it only when the write lands.
   */
  function faithfulSaveMock(existing: unknown[]) {
    let teamFormation = "4-4-2";
    const order: string[] = [];
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "list_custom_tactics") return existing;
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        order.push("save");
        const draft = (args as { tactic: { id: string; name: string } }).tactic;
        return [{ ...wire(draft.id, draft.name), formation: teamFormation }];
      }
      return { modified: false };
    });
    return {
      order,
      /** The manual write lands: the team has the new formation from this moment. */
      lands: () => {
        teamFormation = "4-3-3";
        order.push("manual");
      },
    };
  }

  /** A manual formation write still out, landed by hand through `lands`. */
  function heldManualWrite(result: ReturnType<typeof mount>["result"], lands: () => void) {
    const manual = deferred<boolean>();
    act(() => {
      void result.current.runAfterApplies(() =>
        manual.promise.then(() => {
          lands();
          return true;
        }),
      );
    });
    return manual;
  }

  const shownFormationOf = (
    result: ReturnType<typeof mount>["result"],
    id: string,
  ): string | undefined => result.current.tacticLibrary.find((entry) => entry.id === id)?.formation;

  /**
   * Given a manual formation write still out when Save is pressed for a new tactic
   * When the write lands
   * Then the save reaches the backend only after it, and the saved tactic shows the formation
   *      the team then has (4-3-3), not the one the screen showed before the write (#1462)
   */
  it("saves a new tactic behind a manual write still out", async () => {
    const backend = faithfulSaveMock([]);
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    const manual = heldManualWrite(result, backend.lands);

    act(() => {
      void result.current.handleSaveTactic();
    });
    const savedId = result.current.activeTactic.id;
    // Flush the save's queued step: still nothing reaches the backend while the write is out.
    await act(async () => {});
    expect(callsTo("save_current_tactic")).toHaveLength(0);

    await act(async () => manual.resolve(true));

    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    expect(backend.order).toEqual(["manual", "save"]);
    await waitFor(() => expect(shownFormationOf(result, savedId)).toBe("4-3-3"));
  });

  /**
   * Given a manual formation write still out when an already-saved tactic is saved again
   * When the write lands
   * Then the save reaches the backend only after it, and the tactic shows 4-3-3 (#1462)
   */
  it("saves an existing tactic behind a manual write still out", async () => {
    const backend = faithfulSaveMock([wire("existing")]);
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    // The screen opens on the preset this setup matches; put the saved tactic itself on the team.
    const existingEntry = result.current.tacticLibrary.find((entry) => entry.id === "existing");
    await act(async () => {
      await result.current.applyTacticSelection(existingEntry!);
    });
    expect(result.current.activeTactic.id).toBe("existing");
    const manual = heldManualWrite(result, backend.lands);

    act(() => {
      void result.current.handleSaveTactic();
    });
    await act(async () => {});
    expect(callsTo("save_current_tactic")).toHaveLength(0);

    await act(async () => manual.resolve(true));

    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    expect(backend.order).toEqual(["manual", "save"]);
    await waitFor(() => expect(shownFormationOf(result, "existing")).toBe("4-3-3"));
  });

  /**
   * Given a manual formation write still out when Duplicate is pressed
   * When the write lands
   * Then the duplicate's save reaches the backend only after it, and the copy shows the
   *      formation the team then has (4-3-3), not the setup from before the edit (#1462)
   */
  it("duplicates its tactic behind a manual write still out", async () => {
    const backend = faithfulSaveMock([]);
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    const manual = heldManualWrite(result, backend.lands);

    act(() => result.current.handleDuplicateTactic());
    const copyId = result.current.activeTactic.id;
    await act(async () => {});
    expect(callsTo("save_current_tactic")).toHaveLength(0);

    await act(async () => manual.resolve(true));

    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    expect(backend.order).toEqual(["manual", "save"]);
    await waitFor(() => expect(shownFormationOf(result, copyId)).toBe("4-3-3"));
  });

  /**
   * Given a manual formation write still out when Create is pressed
   * When the write lands
   * Then the new tactic's save reaches the backend only after it, and the made tactic shows the
   *      formation the team then has (4-3-3), not the setup from before the edit (#1462)
   */
  it("creates its tactic behind a manual write still out", async () => {
    const backend = faithfulSaveMock([]);
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    const manual = heldManualWrite(result, backend.lands);

    act(() => result.current.handleCreateCustomTactic());
    const madeId = result.current.activeTactic.id;
    await act(async () => {});
    expect(callsTo("save_current_tactic")).toHaveLength(0);

    await act(async () => manual.resolve(true));

    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    expect(backend.order).toEqual(["manual", "save"]);
    await waitFor(() => expect(shownFormationOf(result, madeId)).toBe("4-3-3"));
  });

  /**
   * Given a manual write still out and Save pressed behind it
   * When the career changes before the write lands
   * Then the waiting save never reaches the backend: the queue's career guard skips it, and
   *      Save reports failure rather than storing into the career that left (#1462)
   */
  it("sends no save when the career changes while it waits", async () => {
    const backend = faithfulSaveMock([]);
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    const manual = heldManualWrite(result, backend.lands);

    let saving: Promise<boolean> | undefined;
    act(() => {
      saving = result.current.handleSaveTactic();
    });
    await act(async () => {});
    expect(callsTo("save_current_tactic")).toHaveLength(0);

    act(() => useGameStore.getState().setGameActive(true));
    await act(async () => manual.resolve(true));

    await expect(saving).resolves.toBe(false);
    expect(callsTo("save_current_tactic")).toHaveLength(0);
  });

  /**
   * Given a manual formation write still out, then Save, then a second manual edit, asked in that
   *       order
   * When the first write lands and the save reply is held
   * Then the save reaches the backend with the first edit's formation, and the second edit does
   *      not start until the save has answered (#1462)
   */
  it("keeps a manual edit asked after Save behind the save", async () => {
    const order: string[] = [];
    let teamFormation = "4-4-2";
    const saveReply = deferred<unknown[]>();
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "list_custom_tactics") return [];
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const reachedFormation = teamFormation;
        order.push(`save:${reachedFormation}`);
        const draft = (args as { tactic: { id: string; name: string } }).tactic;
        return saveReply.promise.then(() => [
          { ...wire(draft.id, draft.name), formation: reachedFormation },
        ]);
      }
      return { modified: false };
    });
    const firstEdit = deferred<boolean>();
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));

    act(() => {
      void result.current.runAfterApplies(async () => {
        await firstEdit.promise;
        teamFormation = "4-3-3";
        order.push("manual-1");
        return true;
      });
      void result.current.handleSaveTactic();
      void result.current.runAfterApplies(async () => {
        order.push("manual-2");
        teamFormation = "3-5-2";
        return true;
      });
    });
    const savedId = result.current.activeTactic.id;

    await act(async () => firstEdit.resolve(true));
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    expect(order).toEqual(["manual-1", "save:4-3-3"]);
    // The save's reply is held: the later edit must still be waiting behind it.
    await act(async () => {});
    expect(order).not.toContain("manual-2");

    await act(async () => saveReply.resolve([]));
    await waitFor(() => expect(order).toEqual(["manual-1", "save:4-3-3", "manual-2"]));
    await waitFor(() => expect(shownFormationOf(result, savedId)).toBe("4-3-3"));
    expect(teamFormation).toBe("3-5-2");
  });

  /**
   * Given a tactic save still awaiting its backend reply
   * When Save is pressed again and then a manual formation edit is asked
   * Then the second save takes its apply-queue place ahead of the later edit, runs after the first
   *      reply, and records the pre-edit formation; the edit starts only once the save answers
   *      (#1462)
   */
  it("keeps a save asked behind an earlier reply ahead of a later manual edit", async () => {
    const order: string[] = [];
    let teamFormation = "4-4-2";
    const replies: Array<ReturnType<typeof deferred<unknown[]>>> = [];
    const savedFormations: string[] = [];
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "list_custom_tactics") return [];
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const reachedFormation = teamFormation;
        order.push(`save:${reachedFormation}`);
        const draft = (args as { tactic: { id: string; name: string } }).tactic;
        const reply = deferred<unknown[]>();
        replies.push(reply);
        return reply.promise.then(() => {
          savedFormations.push(reachedFormation);
          return [{ ...wire(draft.id, draft.name), formation: reachedFormation }];
        });
      }
      return { modified: false };
    });
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    act(() => result.current.handleCreateCustomTactic());
    const id = result.current.activeTactic.id;
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));

    // Press Save again while the first reply is held, then ask for the formation edit.
    let saving: Promise<boolean> | undefined;
    act(() => {
      saving = result.current.handleSaveTactic();
      void result.current.runAfterApplies(async () => {
        order.push("manual");
        teamFormation = "4-3-3";
        return true;
      });
    });
    await act(async () => {});
    expect(order).toEqual(["save:4-4-2"]);

    await act(async () => replies[0].resolve([]));
    await waitFor(() => expect(order).toEqual(["save:4-4-2", "save:4-4-2"]));
    // The second save's reply is held: the manual edit asked after Save has not started yet.
    await act(async () => {});
    expect(order).toEqual(["save:4-4-2", "save:4-4-2"]);
    expect(teamFormation).toBe("4-4-2");

    await act(async () => replies[1].resolve([]));
    await waitFor(() => expect(order).toEqual(["save:4-4-2", "save:4-4-2", "manual"]));
    await act(async () => {
      await saving;
    });
    expect(savedFormations).toEqual(["4-4-2", "4-4-2"]);
    expect(teamFormation).toBe("4-3-3");
    await waitFor(() => expect(shownFormationOf(result, id)).toBe("4-4-2"));
  });

  /**
   * Given a tactic made and saved, and a delete of it that the save refuses
   * When the refusal arrives (the save's list still holds the tactic)
   * Then the tactic is back in the picker: a delete that the save refused must not stay applied, and
   *      its pending delete must not hide the tactic from the list that follows.
   */
  it.each([
    ["the save lists it again", false],
    ["the list cannot be read either", true],
  ] as const)("puts a tactic back when its delete is refused and %s", async (_name, listFails) => {
    const deleteReply = deferred<unknown[]>();
    const kept: unknown[] = [];
    let listing = false;
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "list_custom_tactics") {
        if (listing && listFails) throw new Error("the save is busy");
        return [...kept];
      }
      if (command === "legacy_tactics_import_pending") return false;
      if (command === "save_current_tactic") {
        const tactic = (args as { tactic: { id: string } }).tactic;
        const saved = kept.findIndex((entry) => (entry as { id: string }).id === tactic.id);
        if (saved >= 0) kept[saved] = tactic;
        else kept.push(tactic);
        return [...kept];
      }
      if (command === "delete_custom_tactic") {
        listing = true;
        return deleteReply.promise;
      }
      return { modified: false };
    });
    const { result } = mount();
    await waitFor(() => expect(result.current.libraryLoaded).toBe(true));
    act(() => result.current.handleCreateCustomTactic());
    const id = result.current.activeTactic.id;
    await waitFor(() => expect(callsTo("save_current_tactic")).toHaveLength(1));
    await waitFor(() => expect(result.current.canDeleteTactic).toBe(true));

    act(() => result.current.handleDeleteTactic());
    expect(customIds(result)).toEqual([]);
    await waitFor(() => expect(callsTo("delete_custom_tactic")).toHaveLength(1));
    await act(async () => deleteReply.reject("be.error.customTactic.notFound"));

    await waitFor(() => expect(customIds(result)).toEqual([id]));
  });
});
