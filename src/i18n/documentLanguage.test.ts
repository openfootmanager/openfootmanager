import { expect, it, vi } from "vitest";

/** Given a Brazilian browser, when translations are ready for the first render, then the page already says pt-BR. */
it("sets the page language before the first render", async () => {
  const language = vi.spyOn(navigator, "language", "get").mockReturnValue("pt-BR");
  try {
    document.documentElement.lang = "en";
    const { i18nReady } = await import("./index");
    await i18nReady;
    expect(document.documentElement.lang).toBe("pt-BR");
  } finally {
    language.mockRestore();
  }
});
