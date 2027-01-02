import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const openUrl = vi.fn();
const logError = vi.fn();

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (url: string) => openUrl(url) }));
vi.mock("../lib/logger", () => ({ logError: (message: string) => logError(message) }));

import { useOpenDownloadPage } from "./useOpenDownloadPage";

const PAGE = "https://github.com/openfootmanager/openfootmanager/releases";

describe("useOpenDownloadPage", () => {
  beforeEach(() => {
    openUrl.mockReset().mockResolvedValue(undefined);
    logError.mockReset();
  });

  /**
   * Given a download page the browser opens
   * When the player asks for it
   * Then that page opens, the caller hears it opened, and no address is shown.
   */
  it("opens the page and says so", async () => {
    const onOpened = vi.fn();
    const { result } = renderHook(() => useOpenDownloadPage(PAGE, onOpened));

    act(() => result.current.open());

    await waitFor(() => expect(onOpened).toHaveBeenCalledTimes(1));
    expect(openUrl).toHaveBeenCalledWith(PAGE);
    expect(result.current.unopened).toBe(false);
  });

  /**
   * Given a browser that will not open
   * When the player asks for the page
   * Then the failure is logged, the caller is not told it opened, and the hook says the address
   *      must be shown instead.
   */
  it("says when the browser would not open", async () => {
    openUrl.mockRejectedValue(new Error("no browser"));
    const onOpened = vi.fn();
    const { result } = renderHook(() => useOpenDownloadPage(PAGE, onOpened));

    act(() => result.current.open());

    await waitFor(() => expect(result.current.unopened).toBe(true));
    expect(onOpened).not.toHaveBeenCalled();
    expect(logError).toHaveBeenCalledWith(expect.stringContaining(PAGE));
  });
});
