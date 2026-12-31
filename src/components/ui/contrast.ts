// Opting out preserves the theme's shadows too. Remove them and let ticks, icons and counts
// inherit the same system colour as the label, even when they have their own text token.
const OPTION =
  "forced-colors:forced-color-adjust-none forced-colors:transition-none forced-colors:[box-shadow:none]! forced-colors:**:text-inherit! forced-colors:[&_svg]:forced-color-adjust-none";

export const CONTRAST_CHOSEN = `${OPTION} forced-colors:bg-[Highlight] forced-colors:text-[HighlightText]`;
export const CONTRAST_IDLE = `${OPTION} forced-colors:bg-[ButtonFace] forced-colors:text-[ButtonText] forced-colors:hover:bg-[ButtonFace] forced-colors:enabled:hover:text-[ButtonText]`;

// Keep the outline on the same surface as the label so its ink works on either fill.
export const CONTRAST_FOCUS = "forced-colors:focus-visible:outline-current";
