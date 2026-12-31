// Opting out preserves the theme's shadows too. Remove them and let ticks, icons and counts
// inherit the same system colour as the label, even when they have their own text token.
const OPTION =
  "forced-colors:forced-color-adjust-none forced-colors:transition-none forced-colors:[box-shadow:none]! forced-colors:**:text-inherit! forced-colors:[&_svg]:forced-color-adjust-none";

export const CONTRAST_CHOSEN = `${OPTION} forced-colors:bg-[Highlight] forced-colors:text-[HighlightText]`;
export const CONTRAST_IDLE = `${OPTION} forced-colors:bg-[ButtonFace] forced-colors:text-[ButtonText] forced-colors:hover:bg-[ButtonFace] forced-colors:enabled:hover:text-[ButtonText]`;

// Keep the outline on the same surface as the label so its ink works on either fill.
export const CONTRAST_FOCUS = "forced-colors:focus-visible:outline-current";

// The pointer can remain on another row after an arrow key moves the active descendant.
export function listboxOptionContrast(active: boolean) {
  return active
    ? `${CONTRAST_CHOSEN} forced-colors:hover:bg-[Highlight]`
    : `${CONTRAST_IDLE} forced-colors:disabled:text-[GrayText] forced-colors:disabled:opacity-100`;
}

// A border stays inside the fixed track height. The fill takes the remaining content height.
export const CONTRAST_TRACK =
  "forced-colors:forced-color-adjust-none forced-colors:border forced-colors:border-[ButtonText] forced-colors:bg-[ButtonFace] forced-colors:ring-0";
export const CONTRAST_FILL = "forced-colors:h-full forced-colors:bg-[Highlight]";

// A forced SVG fill would reduce each flag to the same solid rectangle.
export const CONTRAST_FLAG =
  "forced-colors:forced-color-adjust-none forced-colors:[box-shadow:none]!";

// Keep the browser's palette for badges, flags and meters inside a chosen row.
export const CONTRAST_ROW =
  "forced-colors:outline-2 forced-colors:outline-solid forced-colors:outline-[Highlight] forced-colors:-outline-offset-2";

// A pitch token sits inside the button that takes focus, and the browser draws that focus as one
// line in the same colour. A double line says "chosen" even while focus is on another player.
export const CONTRAST_TOKEN =
  "forced-colors:outline-4 forced-colors:outline-double forced-colors:outline-[Highlight] forced-colors:-outline-offset-4";

// Each chart takes focus as one drawing, whose own focus ring vanishes on a dark contrast theme.
export const CONTRAST_CHART_FOCUS =
  "forced-colors:[&_svg:focus-visible]:outline-2 forced-colors:[&_svg:focus-visible]:outline-solid forced-colors:[&_svg:focus-visible]:outline-[Highlight] forced-colors:[&_svg:focus-visible]:-outline-offset-2";

// These buttons can clip an outer focus ring. Their counts and icons must share the label's
// background too, including when a dark-theme hover rule or a badge supplies its own.
export function choiceContrast(chosen: boolean) {
  const state = chosen
    ? `${CONTRAST_CHOSEN} forced-colors:hover:bg-[Highlight]! forced-colors:active:bg-[Highlight]! forced-colors:disabled:underline forced-colors:disabled:**:underline`
    : `${CONTRAST_IDLE} forced-colors:hover:bg-[ButtonFace]! forced-colors:hover:text-[ButtonText]!`;
  return `${state} ${CONTRAST_FOCUS} forced-colors:border-current! forced-colors:**:bg-inherit! forced-colors:**:[box-shadow:none]! forced-colors:focus-visible:outline-solid forced-colors:focus-visible:outline-2 forced-colors:focus-visible:-outline-offset-3! forced-colors:disabled:bg-[ButtonFace]! forced-colors:disabled:text-[GrayText]! forced-colors:disabled:opacity-100`;
}

// The booking is a background-only rectangle. Keep its shape even against a token border.
export const CONTRAST_BOOKING =
  "forced-colors:forced-color-adjust-none forced-colors:bg-[CanvasText] forced-colors:border forced-colors:border-[Canvas]";

// A row that is itself a button needs its outline free for keyboard focus.
export const CONTRAST_ROW_EDGE = "forced-colors:border-l-4 forced-colors:border-l-[Highlight]";

// A small square or dot is enough to show the choice on cards with their own artwork.
export const CONTRAST_INDICATOR =
  "forced-colors:forced-color-adjust-none forced-colors:transition-none forced-colors:bg-[Highlight] forced-colors:border-[ButtonText]";
export const CONTRAST_MARK = "forced-colors:bg-[HighlightText]";

// Leave the outlines of the season bars visible even for a zero with the minimum height.
export function seasonBarContrast(chosen: boolean) {
  const fill = chosen ? "forced-colors:fill-[Highlight]" : "forced-colors:fill-[Canvas]";
  return `forced-colors:forced-color-adjust-none forced-colors:stroke-[CanvasText] ${fill}`;
}
