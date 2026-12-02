// Small helpers over WebDriver. The app is driven by what a player sees (the English labels, the
// roles the app already declares) and by the ids and data-testid attributes it already has. A
// step that cannot be driven that way is a request for a new test id, made to the frontend owner
// first, not a CSS selector against the styling.
const SECOND = 1000;

export const xpathLiteral = (text) => (text.includes('"') ? `'${text}'` : `"${text}"`);

export function buttonNamed(name) {
  return $(`//button[normalize-space(.)=${xpathLiteral(name)}]`);
}

/**
 * The combobox a control declares by its accessible name, whatever the case of the label: the app's
 * own labels change capitals between screens ("Play style" here, "Play Style" there), and the role
 * is what makes it the control.
 */
export function comboboxNamed(name) {
  const lower = "abcdefghijklmnopqrstuvwxyz";
  const upper = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
  return $(
    `//button[@role="combobox"][translate(@aria-label, "${upper}", "${lower}")=translate(${xpathLiteral(name)}, "${upper}", "${lower}")]`,
  );
}

export async function clickWhenReady(element, timeout = 30 * SECOND) {
  await element.waitForClickable({ timeout });
  await element.click();
}

export async function waitForRoute(fragment, timeout = 120 * SECOND) {
  await browser.waitUntil(async () => (await browser.getUrl()).includes(fragment), {
    timeout,
    timeoutMsg: `the app never reached ${fragment}`,
  });
}

export async function typeInto(element, text) {
  await element.waitForDisplayed({ timeout: 30 * SECOND });
  await element.setValue(text);
}
