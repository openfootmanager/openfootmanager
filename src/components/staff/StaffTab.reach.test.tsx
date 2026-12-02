import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import {
  createGameState,
  createStaff,
  makeStaffSlice,
  setListView,
} from "../../test-utils/staffFixtures";
import StaffTab from "./StaffTab";

/**
 * The Staff page and the best tier a club's reputation can sign: a candidate the backend marks
 * out of reach (its row carries the reason, a translation key) cannot be hired, says why, and
 * follows the club's reputation as the game moves. Real i18n.
 */

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

const S_TIER_REASON = "Only clubs in the top 10% by reputation can sign an S-tier staff member.";

describe("StaffTab and the best tier a club's reputation can sign", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  beforeEach(() => {
    invokeMock.mockReset();
  });

  const star = () =>
    createStaff({
      id: "star",
      display_name: "Sam Star",
      first_name: "Sam",
      last_name: "Star",
      role: "Scout",
      team_id: null,
    });
  const journeyman = () =>
    createStaff({
      id: "journeyman",
      display_name: "Jo Journeyman",
      first_name: "Jo",
      last_name: "Journeyman",
      role: "Scout",
      team_id: null,
    });

  /** The backend's answer to the staff slice, which a test changes as the game moves. */
  let outOfReach: Record<string, string>;

  function renderMarket(revision = 1) {
    const candidates = [star(), journeyman()];
    outOfReach = { star: "be.error.staffTierOutOfReachS" };
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_staff") return makeStaffSlice(candidates, { refusals: outOfReach });
      return createGameState(candidates);
    });
    const game = (at: number) => ({ ...createGameState(candidates), revision: at });
    const view = render(<StaffTab gameState={game(revision)} onGameUpdate={() => {}} />);
    return {
      rerenderAt: (at: number) =>
        view.rerender(<StaffTab gameState={game(at)} onGameUpdate={() => {}} />),
    };
  }

  /**
   * Given an S-tier candidate the club's reputation puts out of reach (the backend's row carries
   *       the reason) and another it can sign, on the hiring market as cards
   * When the Available list is drawn
   * Then the first card says why in the player's language and its hire button is disabled and
   *      never asks the backend; the other card hires as always.
   */
  it("disables the hire of a candidate out of reach and says why", async () => {
    setListView("cards");
    renderMarket();

    fireEvent.click(await screen.findByRole("button", { name: /Available \(2\)/i }));

    const starCard = screen.getByTestId("staff-card-star");
    expect(starCard).toHaveTextContent(S_TIER_REASON);
    const starHire = within(starCard).getByTitle("Hire staff member");
    expect(starHire).toBeDisabled();
    fireEvent.click(starHire);
    expect(invokeMock).not.toHaveBeenCalledWith("hire_staff", expect.anything());
    expect(
      within(screen.getByTestId("staff-card-journeyman")).getByTitle("Hire staff member"),
    ).toBeEnabled();
  });

  /**
   * Given the same market as a table
   * When the Available list is drawn and the out-of-reach row's actions are opened
   * Then the row is marked out of reach, with the reason in words for a screen reader and as the
   *      badge's tooltip for a sighted player, and the menu's Hire is disabled; the other row's
   *      Hire is not.
   */
  it("marks an out-of-reach row in the table and disables its Hire", async () => {
    setListView("table");
    renderMarket();

    fireEvent.click(await screen.findByRole("button", { name: /Available \(2\)/i }));

    const starRow = screen.getByRole("row", { name: /Sam Star/ });
    const badge = within(starRow).getByText("Out of reach");
    expect(badge).toBeInTheDocument();
    expect(starRow).toHaveTextContent(S_TIER_REASON);
    expect(badge.closest("[title]")).toHaveAttribute("title", S_TIER_REASON);
    fireEvent.click(screen.getByRole("button", { name: "Staff actions for Sam Star" }));
    expect(
      within(screen.getByRole("menu")).getByRole("menuitem", { name: "Hire staff member" }),
    ).toBeDisabled();
    fireEvent.keyDown(document.body, { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Staff actions for Jo Journeyman" }));
    expect(
      within(screen.getByRole("menu")).getByRole("menuitem", { name: "Hire staff member" }),
    ).toBeEnabled();
  });

  /**
   * Given the market drawn with an S-tier candidate out of reach
   * When the game moves on (a new revision of the same club's game) and the club's reputation now
   *      reaches the S tier, so the backend's slice no longer refuses him
   * Then the candidate's Hire is enabled without the page being left and reopened: the page asks
   *      for the slice again, not trusting the answer it cached for the old reputation.
   */
  it("lets a candidate be hired once the club's reputation has reached his tier", async () => {
    setListView("cards");
    const market = renderMarket(1);
    fireEvent.click(await screen.findByRole("button", { name: /Available \(2\)/i }));
    expect(
      within(screen.getByTestId("staff-card-star")).getByTitle("Hire staff member"),
    ).toBeDisabled();

    outOfReach = {};
    market.rerenderAt(2);

    await waitFor(() =>
      expect(
        within(screen.getByTestId("staff-card-star")).getByTitle("Hire staff member"),
      ).toBeEnabled(),
    );
    expect(screen.getByTestId("staff-card-star")).not.toHaveTextContent(S_TIER_REASON);
  });
});
