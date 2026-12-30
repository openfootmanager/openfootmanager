import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "../../i18n";
import { KeptCopiesNotice } from "./KeptCopiesNotice";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, isTauri: () => false }));

describe("KeptCopiesNotice", () => {
  beforeEach(async () => {
    invokeMock.mockReset();
    await i18n.changeLanguage("en");
  });

  /**
   * Given a career with copies kept from before it was upgraded
   * When the player is asked to confirm its delete
   * Then the question says that they go too, and how large they are.
   */
  it("says that the copies go too", async () => {
    invokeMock.mockResolvedValue(566 * 1024 * 1024);
    render(<KeptCopiesNotice saveId="save-1" />);

    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "What was kept of it from before an update is deleted too (566 MB).",
      ),
    );
    expect(invokeMock).toHaveBeenCalledWith("get_bytes_kept_from_before_upgrades", {
      saveId: "save-1",
    });
  });

  /**
   * Given a career with no copy
   * When the player is asked to confirm its delete
   * Then nothing is added to the question.
   */
  it("says nothing for a career with no copy", async () => {
    invokeMock.mockResolvedValue(null);
    render(<KeptCopiesNotice saveId="save-1" />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalled());
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });
});
