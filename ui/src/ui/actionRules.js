// The safety rules of the action pattern (docs/design/spec.html, The action pattern), kept apart from the component
// so that `pnpm test` can check them without a browser.

// Actions that run only on a press: never queued, never without their dialog.
export const PRESS_ONLY = ["unlink", "unpair", "putBack", "softwareInstall", "slotSwitch", "reboot"];

export const pressOnly = (spec) => PRESS_ONLY.includes(spec.kind);

// What is wrong with a spec, or "" when nothing is. An action that restarts the tablet, is dangerous or runs only on
// a press must say what the tablet will do: there is no default line for it, least of all "No restart".
export function specProblem(spec, confirm = true) {
  const careful = spec.restart || spec.danger || pressOnly(spec);
  if (careful && !(typeof spec.tablet === "string" && spec.tablet.trim())) return `"${spec.title || spec.kind}" restarts or is dangerous, so it must say what the tablet will do`;
  if (confirm === false && careful) return `"${spec.title || spec.kind}" restarts, is dangerous or runs only on a press, so it always asks first`;
  return "";
}
