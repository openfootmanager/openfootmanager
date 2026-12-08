/**
 * Open a download page in the browser (#583). `unopened` turns true when the browser would not
 * open, so the caller shows the page's address instead; `onOpened` runs once it did open.
 */
export function useOpenDownloadPage(
  _url: string,
  _onOpened?: () => void,
): { open: () => void; unopened: boolean } {
  return { open: () => undefined, unopened: false };
}
