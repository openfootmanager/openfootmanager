const RING =
  "focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2";

export const PANEL_FOCUS_RING = `${RING} focus-visible:ring-offset-panel`;
export const SUNKEN_FOCUS_RING = `${RING} focus-visible:ring-offset-sunken`;
export const PAGE_FOCUS_RING = `${RING} focus-visible:ring-offset-page`;
export const CHROME_FOCUS_RING = `${RING} focus-visible:ring-offset-chrome`;

/**
 * For a control inside a box that clips: a scrolling list, a table, a menu. The ring is drawn
 * inside, and so is the outline that Windows contrast themes show in its place.
 */
export const INSET_FOCUS_RING =
  "focus:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus forced-colors:focus:-outline-offset-2";
