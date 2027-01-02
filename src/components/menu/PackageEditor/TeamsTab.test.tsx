import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installScrollGeometry } from "../../../test-utils/scrollGeometry";

import { TeamsTab } from "./TeamsTab";
import { emptyTeam } from "./helpers";
import type { TeamDef } from "./types";

// jsdom lays nothing out: the fixture gives the scroller a viewport and puts the list below a toolbar,
// moving the list's top with the scroll as a browser does, so a scroll test can fail.
const LIST_OFFSET = 120;
let restoreGeometry: () => void;
beforeEach(() => {
  restoreGeometry = installScrollGeometry({ viewportHeight: 640, listOffset: LIST_OFFSET });
});
afterEach(() => restoreGeometry());

const useAssetDataUrl = vi.fn(() => null);

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../../hooks/useAssetDataUrl", () => ({
  useAssetDataUrl: (...args: unknown[]) => useAssetDataUrl(...(args as [])),
  evictAssetDataUrl: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: string | Record<string, string | number>) => {
      if (opts && typeof opts === "object") {
        const parts = Object.entries(opts)
          .filter(([name]) => name !== "defaultValue")
          .map(([name, value]) => `${name}=${value}`);
        return parts.length > 0 ? `${key} ${parts.join(" ")}` : key;
      }
      return typeof opts === "string" ? opts : key;
    },
    i18n: { language: "en" },
  }),
}));

function teams(count: number, overrides: (i: number) => Partial<TeamDef> = () => ({})): TeamDef[] {
  return Array.from({ length: count }, (_, i) => ({
    ...emptyTeam(),
    id: `t${i}`,
    name: `Team ${i}`,
    ...overrides(i),
  }));
}

function renderTab(props: Partial<React.ComponentProps<typeof TeamsTab>> = {}) {
  const onEdit = vi.fn();
  render(
    <div data-testid="scroller" data-scroll-container="">
      <TeamsTab
        teams={teams(500)}
        onAdd={() => {}}
        onEdit={onEdit}
        onDelete={() => {}}
        {...props}
      />
    </div>,
  );
  return { onEdit };
}

/** Two teams of a package still to be repaired: the searches below match a name, never the id. */
const sameIdTeams = () =>
  ["Alpha FC", "Beta FC"].map((name) => ({ ...emptyTeam(), id: "shared", name }));

/** The list over records it can really lose, as the editor owns them. */
function OwnedTeamsTab({ initial }: { initial: TeamDef[] }) {
  const [owned, setOwned] = useState(initial);
  return (
    <div data-scroll-container="">
      <TeamsTab
        teams={owned}
        onAdd={() => {}}
        onEdit={() => {}}
        onDelete={(index) => setOwned((now) => now.filter((_, i) => i !== index))}
      />
    </div>
  );
}

function editButtons() {
  return screen.queryAllByRole("button", { name: "worldEditor.editTeam" });
}

describe("TeamsTab", () => {
  /** Given a club with just an id, when the list opens, then its row has a visible title. */
  it("shows the id of an unnamed club", () => {
    renderTab({ teams: [{ ...emptyTeam(), id: "unnamed-fc" }] });
    expect(screen.getByText("unnamed-fc")).toBeInTheDocument();
  });

  it("renders a window of rows rather than every team", () => {
    renderTab();

    expect(editButtons().length).toBeGreaterThan(5);
    expect(editButtons().length).toBeLessThan(40);
    expect(screen.getByText("common.nResults count=500")).toBeInTheDocument();
  });

  it("offers no Load more: the rest of the list is a scroll away", () => {
    renderTab();

    expect(screen.queryByRole("button", { name: "common.loadMore" })).not.toBeInTheDocument();
  });

  it("still addresses a row it scrolled to by its index in the whole list", async () => {
    const { onEdit } = renderTab();
    const scroller = screen.getByTestId("scroller");

    scroller.scrollTop = LIST_OFFSET + 300 * 72;
    fireEvent.scroll(scroller);
    await waitFor(() => expect(screen.getByText("Team 300")).toBeInTheDocument());
    const row = screen.getByText("Team 300").closest('[role="listitem"]') as HTMLElement;
    fireEvent.click(row.querySelector('[title="worldEditor.editTeam"]') as HTMLElement);

    expect(onEdit).toHaveBeenCalledWith(300);
  });

  it("says so when a search matches nothing, instead of going blank", () => {
    renderTab();

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchTeams" }), {
      target: { value: "no such club" },
    });

    expect(editButtons()).toHaveLength(0);
    expect(screen.getByText("common.noResults")).toBeInTheDocument();
  });

  it("reads only the crests of the rows in the window on mount", () => {
    useAssetDataUrl.mockClear();
    renderTab({ teams: teams(500, () => ({ logo: "logos/a.png" })), projectDir: "/pkg" });

    expect(useAssetDataUrl.mock.calls.length).toBeLessThanOrEqual(40);
  });

  it("leaves a short list uncapped", () => {
    renderTab({ teams: teams(4) });

    expect(editButtons()).toHaveLength(4);
  });

  /**
   * Given two teams with the same id, and a delete asked of the first
   * When a search hides the first and shows the second
   * Then nothing asks to be confirmed: the question was about the first
   */
  it("does not carry a delete question over to another team with the same id", () => {
    renderTab({ teams: sameIdTeams() });
    const search = (text: string) =>
      fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchTeams" }), {
        target: { value: text },
      });

    search("alpha");
    fireEvent.click(screen.getByRole("button", { name: "worldEditor.deleteTeam" }));
    expect(screen.getByRole("button", { name: "common.confirmDelete" })).toBeInTheDocument();
    search("beta");

    expect(screen.getByRole("group", { name: "Beta FC" })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Alpha FC" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.confirmDelete" })).not.toBeInTheDocument();
  });

  /**
   * Given two teams with the same id, both listed
   * When the arrow key moves down from the first
   * Then focus is on the second: each is a row of its own
   */
  it("moves between two teams with the same id with the arrow keys", () => {
    renderTab({ teams: sameIdTeams() });
    const [first, second] = screen.getAllByRole("listitem");
    first.focus();

    fireEvent.keyDown(first, { key: "ArrowDown" });

    expect(within(second).getByRole("group", { name: "Beta FC" })).toBeInTheDocument();
    expect(second).toHaveFocus();
  });

  /**
   * Given a list of one team
   * When it is deleted from its row
   * Then no row is left and focus is on Add, not lost
   */
  it("moves focus to Add when the last team is deleted", () => {
    render(<OwnedTeamsTab initial={teams(1)} />);

    fireEvent.click(screen.getByRole("button", { name: "worldEditor.deleteTeam" }));
    fireEvent.click(screen.getByRole("button", { name: "common.confirmDelete" }));

    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
    expect(screen.getByRole("button", { name: "worldEditor.addTeam" })).toHaveFocus();
  });
});
