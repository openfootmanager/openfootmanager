import { renderHook, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { expect, it, vi } from "vitest";
import { useTransferBudget } from "./useTransferBudget";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

/** Given new loan terms, when the next bill is pending, then the old bill disappears. */
it("only supplies the player bill for the current snapshot", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    snapshot: {
      available_transfer_budget: 2000,
      committed_transfer_fees: 100,
      weekly_wage_spend: 351,
      weekly_player_wages: 51,
      cash_flow: [],
    },
  });
  const { result, rerender } = renderHook(
    (revision: { day: number }) => useTransferBudget("club", revision),
    { initialProps: { day: 1 } },
  );

  await waitFor(() => expect(result.current.current?.weeklyPlayerWages).toBe(51));

  vi.mocked(invoke).mockReturnValueOnce(new Promise(() => {}));
  rerender({ day: 2 });
  expect(result.current.current).toBeNull();
});
