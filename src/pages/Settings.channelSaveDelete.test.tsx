import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PlayedOnThere } from "../store/generated/PlayedOnThere";
import { CareersPlayedOnThereSetting } from "./Settings.channelSaveDelete";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, isTauri: () => false }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, values?: Record<string, unknown>) =>
      values ? `${key} ${JSON.stringify(values)}` : key,
    i18n: { language: "en" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

const TREBLE: PlayedOnThere = {
  save_id: "save-treble",
  name: "Treble",
  manager_name: "Ada Lovelace",
  team_name: "London FC",
  last_played_here: "2099-01-10T18:00:00+00:00",
  last_played_there: "2099-03-01T18:00:00+00:00",
};

/** The backend: `careers` are further along in `there`, and a delete ends in `outcome`. */
function backend({
  there = "nightly",
  careers = [TREBLE],
  outcome = "deleted",
  refusal,
  copies = async () => 24 * 1024 * 1024,
}: {
  there?: "nightly" | "stable";
  careers?: PlayedOnThere[];
  outcome?: string;
  /** The error the delete command rejects with, instead of answering. */
  refusal?: string;
  /** The answer about the copies kept from before an update. */
  copies?: () => Promise<number | null>;
} = {}) {
  let listed = careers;
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "careers_played_on_there") return { there, careers: listed };
    if (command === "get_bytes_kept_from_before_upgrades") return copies();
    if (command === "delete_career_played_on_there") {
      if (refusal !== undefined) throw refusal;
      if (outcome === "deleted" || outcome === "missing") listed = [];
      return outcome;
    }
    return undefined;
  });
}

/** The dialog's delete button, once it can be pressed. */
async function confirmButton() {
  const button = within(screen.getByRole("dialog")).getByRole("button", {
    name: "channelSaveDelete.confirmDelete",
  });
  await waitFor(() => expect(button).toBeEnabled());
  return button;
}

beforeEach(() => {
  invokeMock.mockReset();
});

describe("Settings: careers further along in the other build", () => {
  /**
   * Given the stable build, with a career the player has played on in the nightly since it was
   * copied
   * When Settings opens
   * Then the section names the nightly and lists the career, with when it was last played on
   * each side.
   */
  it("lists a career played on in the nightly, naming the nightly", async () => {
    backend();
    render(<CareersPlayedOnThereSetting />);

    expect(await screen.findByText("channelSaveDelete.labelNightly")).toBeVisible();
    expect(screen.getByText("channelSaveDelete.descNightly")).toBeVisible();
    const row = screen.getByRole("listitem");
    expect(row).toHaveTextContent("Treble");
    expect(row).toHaveTextContent("channelSaveDelete.playedOn");
    expect(row).toHaveTextContent("2099");
  });

  /**
   * Given the nightly, with a career the player has played on in the stable build since
   * When Settings opens
   * Then the section names the stable build.
   */
  it("names the stable build on the nightly", async () => {
    backend({ there: "stable" });
    render(<CareersPlayedOnThereSetting />);

    expect(await screen.findByText("channelSaveDelete.labelStable")).toBeVisible();
    expect(screen.queryByText("channelSaveDelete.labelNightly")).toBeNull();
  });

  /**
   * Given no career further along in the other build, or no other build on this machine
   * When Settings opens
   * Then there is no section.
   */
  it("has no section when no career is further along there", async () => {
    backend({ careers: [] });
    const { container, unmount } = render(<CareersPlayedOnThereSetting />);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("careers_played_on_there"));
    expect(container).toBeEmptyDOMElement();
    unmount();

    invokeMock.mockResolvedValue(null);
    const second = render(<CareersPlayedOnThereSetting />);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(2));
    expect(second.container).toBeEmptyDOMElement();
  });

  /**
   * Given a career further along in the nightly
   * When the player asks to delete it here, and confirms
   * Then the backend deletes it by id, the player is told, and the list is read again.
   */
  it("deletes a career here once the player confirms", async () => {
    backend();
    render(<CareersPlayedOnThereSetting />);

    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    const confirm = screen.getByRole("dialog");
    expect(confirm).toHaveTextContent("channelSaveDelete.confirm");
    // With what is kept of the career from before it was upgraded (#1704).
    await waitFor(() => expect(confirm).toHaveTextContent("menu.deleteKeptToo {"));
    expect(invokeMock).toHaveBeenCalledWith("get_bytes_kept_from_before_upgrades", {
      saveId: "save-treble",
    });
    fireEvent.click(
      within(confirm).getByRole("button", { name: "channelSaveDelete.confirmDelete" }),
    );

    expect(await screen.findByRole("status")).toHaveTextContent("channelSaveDelete.deleted");
    expect(invokeMock).toHaveBeenCalledWith("delete_career_played_on_there", {
      saveId: "save-treble",
    });
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.filter(([command]) => command === "careers_played_on_there"),
      ).toHaveLength(2),
    );
  });

  /**
   * Given a career whose kept copies take a while to look up
   * When the player confirms the delete before the answer is there, and again after it
   * Then only the second press deletes (#1704).
   */
  it("waits to know about kept copies before it deletes", async () => {
    let answer: (bytes: number) => void = () => {};
    const looked = new Promise<number>((resolve) => {
      answer = resolve;
    });
    backend({ copies: () => looked });
    render(<CareersPlayedOnThereSetting />);
    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    const button = within(screen.getByRole("dialog")).getByRole("button", {
      name: "channelSaveDelete.confirmDelete",
    });
    const deletes = () =>
      invokeMock.mock.calls.filter(([command]) => command === "delete_career_played_on_there");

    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(deletes()).toHaveLength(0);

    await act(async () => answer(24 * 1024 * 1024));
    expect(screen.getByRole("dialog")).toHaveTextContent("menu.deleteKeptToo {");
    fireEvent.click(button);
    expect(deletes()).toHaveLength(1);
    expect(await screen.findByRole("status")).toHaveTextContent("channelSaveDelete.deleted");
  });

  /**
   * Given a career whose kept copies cannot be looked up
   * When the player asks to delete it here
   * Then the question says that any copies go too, and the delete goes ahead (#1704).
   */
  it("deletes a career whose kept copies are not known, and says that any go too", async () => {
    backend({ copies: () => Promise.reject("be.error.saveIndex.loadFailed") });
    render(<CareersPlayedOnThereSetting />);
    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));

    const button = await confirmButton();
    expect(screen.getByRole("dialog")).toHaveTextContent("menu.deleteKeptTooUnknown");
    fireEvent.click(button);

    expect(await screen.findByRole("status")).toHaveTextContent("channelSaveDelete.deleted");
  });

  /**
   * Given a career further along in the nightly
   * When the player asks to delete it here, then cancels
   * Then nothing is deleted.
   */
  it("deletes nothing when the player cancels", async () => {
    backend();
    render(<CareersPlayedOnThereSetting />);

    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "common.cancel" }),
    );

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalledWith("delete_career_played_on_there", expect.anything());
  });

  /**
   * Given a career that, checked again at delete time, is open in this window or no longer
   * behind the other build
   * When the player confirms the delete
   * Then the player is told why it stays.
   */
  it.each([
    ["still_open", "channelSaveDelete.stillOpen"],
    ["not_played_on_there", "channelSaveDelete.notPlayedOnThere"],
  ])("says why a career stays when the backend answers %s", async (outcome, message) => {
    backend({ outcome });
    render(<CareersPlayedOnThereSetting />);

    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    fireEvent.click(await confirmButton());

    expect(await screen.findByRole("status")).toHaveTextContent(message);
  });

  /** Given an old offer, when another window has deleted the career, then it is reported missing by name. */
  it("says a career deleted elsewhere is missing here", async () => {
    backend({ outcome: "missing" });
    render(<CareersPlayedOnThereSetting />);
    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    fireEvent.click(await confirmButton());

    expect(await screen.findByRole("status")).toHaveTextContent(
      'be.error.saveNotFound {"saveId":"Treble"}',
    );
    await waitFor(() => expect(screen.queryByRole("listitem")).toBeNull());
  });

  /**
   * Given a career further along in the nightly, and a delete the backend refuses (another
   * window of this build copying careers)
   * When the player confirms the delete
   * Then the player is told why in words, not a key, and the career is still listed.
   */
  it("reports a refused delete and keeps the career listed", async () => {
    backend({ refusal: "be.error.saveCopy.busy" });
    render(<CareersPlayedOnThereSetting />);

    fireEvent.click(await screen.findByRole("button", { name: /channelSaveDelete.deleteLabel/ }));
    fireEvent.click(await confirmButton());

    const status = await screen.findByRole("status");
    expect(status).not.toBeEmptyDOMElement();
    expect(status).not.toHaveTextContent("be.error");
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.filter(([command]) => command === "careers_played_on_there"),
      ).toHaveLength(2),
    );
    expect(screen.getByRole("button", { name: /channelSaveDelete.deleteLabel/ })).toBeVisible();
  });
});
