import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installScrollGeometry } from "../../../test-utils/scrollGeometry";

import { StaffTab } from "./StaffTab";
import { emptyStaff, emptyTeam } from "./helpers";
import type { StaffDef, TeamDef } from "./types";

// jsdom lays nothing out: the fixture gives the scroller a viewport and puts the list below a toolbar,
// moving the list's top with the scroll as a browser does, so a scroll test can fail.
const LIST_OFFSET = 120;
let restoreGeometry: () => void;
beforeEach(() => {
  restoreGeometry = installScrollGeometry({ viewportHeight: 640, listOffset: LIST_OFFSET });
});
afterEach(() => restoreGeometry());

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

function staffList(
  count: number,
  overrides: (i: number) => Partial<StaffDef> = () => ({}),
): StaffDef[] {
  return Array.from({ length: count }, (_, i) => ({
    ...emptyStaff(),
    id: `s${i}`,
    firstName: "Staff",
    lastName: `${i}`,
    ...overrides(i),
  }));
}

function renderTab(props: Partial<React.ComponentProps<typeof StaffTab>> = {}) {
  const onEdit = vi.fn();
  render(
    <div data-testid="scroller" data-scroll-container="">
      <StaffTab
        staff={staffList(500)}
        onAdd={() => {}}
        onEdit={onEdit}
        onDelete={() => {}}
        {...props}
      />
    </div>,
  );
  return { onEdit };
}

/** Two staff of a package still to be repaired: the searches below match a name, never the id. */
const sameIdStaff = () => [
  { ...emptyStaff(), id: "shared", firstName: "Ana", lastName: "Alves" },
  { ...emptyStaff(), id: "shared", firstName: "Bo", lastName: "Berg" },
];

/** The list over records it can really lose, as the editor owns them. */
function OwnedStaffTab({ initial }: { initial: StaffDef[] }) {
  const [owned, setOwned] = useState(initial);
  return (
    <div data-scroll-container="">
      <StaffTab
        staff={owned}
        onAdd={() => {}}
        onEdit={() => {}}
        onDelete={(index) => setOwned((now) => now.filter((_, i) => i !== index))}
      />
    </div>
  );
}

function editButtons() {
  return screen.queryAllByRole("button", { name: "worldEditor.editStaff" });
}

describe("StaffTab", () => {
  it("renders a window of rows rather than every staff member", () => {
    renderTab();

    expect(editButtons().length).toBeGreaterThan(5);
    expect(editButtons().length).toBeLessThan(40);
    expect(screen.getByText("common.nResults count=500")).toBeInTheDocument();
  });

  it("still addresses a row it scrolled to by its index in the whole list", async () => {
    const { onEdit } = renderTab();
    const scroller = screen.getByTestId("scroller");

    scroller.scrollTop = LIST_OFFSET + 300 * 72;
    fireEvent.scroll(scroller);
    await waitFor(() => expect(screen.getByText("Staff 300")).toBeInTheDocument());
    const row = screen.getByText("Staff 300").closest('[role="listitem"]') as HTMLElement;
    fireEvent.click(row.querySelector('[title="worldEditor.editStaff"]') as HTMLElement);

    expect(onEdit).toHaveBeenCalledWith(300);
  });

  it("says so when a search matches nothing, instead of going blank", () => {
    renderTab();

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchStaff" }), {
      target: { value: "nobody" },
    });

    expect(editButtons()).toHaveLength(0);
    expect(screen.getByText("common.noResults")).toBeInTheDocument();
  });

  it("names a staff member's club rather than printing its id", () => {
    const teams: TeamDef[] = [{ ...emptyTeam(), id: "nsfc", name: "Northshire FC" }];
    renderTab({ staff: staffList(1, () => ({ club: "nsfc" })), teams });

    expect(screen.getByText(/Northshire FC/)).toBeInTheDocument();
  });

  it("finds a staff member by the club name shown in the row", () => {
    const teams: TeamDef[] = [{ ...emptyTeam(), id: "nsfc", name: "Northshire FC" }];
    const { onEdit } = renderTab({
      staff: staffList(3, (i) => (i === 2 ? { club: "nsfc" } : {})),
      teams,
    });

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchStaff" }), {
      target: { value: "northshire" },
    });
    fireEvent.click(editButtons()[0]);

    expect(onEdit).toHaveBeenCalledWith(2);
  });

  /**
   * Given two staff members with the same id, and a delete asked of the first
   * When a search hides the first and shows the second
   * Then nothing asks to be confirmed: the question was about the first
   */
  it("does not carry a delete question over to another staff member with the same id", () => {
    renderTab({ staff: sameIdStaff() });
    const search = (text: string) =>
      fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchStaff" }), {
        target: { value: text },
      });

    search("ana");
    fireEvent.click(screen.getByRole("button", { name: "worldEditor.deleteStaff" }));
    expect(screen.getByRole("button", { name: "common.confirmDelete" })).toBeInTheDocument();
    search("bo");

    expect(screen.getByRole("group", { name: "Bo Berg" })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Ana Alves" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.confirmDelete" })).not.toBeInTheDocument();
  });

  /**
   * Given two staff members with the same id, both listed
   * When the arrow key moves down from the first
   * Then focus is on the second: each is a row of its own
   */
  it("moves between two staff members with the same id with the arrow keys", () => {
    renderTab({ staff: sameIdStaff() });
    const [first, second] = screen.getAllByRole("listitem");
    first.focus();

    fireEvent.keyDown(first, { key: "ArrowDown" });

    expect(within(second).getByRole("group", { name: "Bo Berg" })).toBeInTheDocument();
    expect(second).toHaveFocus();
  });

  /**
   * Given a list of one staff member
   * When it is deleted from its row
   * Then no row is left and focus is on Add, not lost
   */
  it("moves focus to Add when the last staff member is deleted", () => {
    render(<OwnedStaffTab initial={staffList(1)} />);

    fireEvent.click(screen.getByRole("button", { name: "worldEditor.deleteStaff" }));
    fireEvent.click(screen.getByRole("button", { name: "common.confirmDelete" }));

    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
    expect(screen.getByRole("button", { name: "worldEditor.addStaff" })).toHaveFocus();
  });
});
