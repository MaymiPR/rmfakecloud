// The safety rules of the action pattern (docs/design/spec.html, The action pattern), kept apart from the component
// so that `pnpm test` can check them without a browser.

// Actions that run only on a press: never queued, never without their dialog.
export const PRESS_ONLY = ["unlink", "unpair", "putBack", "softwareInstall", "slotSwitch", "reboot"];

export const pressOnly = (spec) => PRESS_ONLY.includes(spec.kind);

// What is wrong with a spec, or "" when nothing is. A required tick (`requires`, its words) needs its dialog. An action that restarts the tablet, is dangerous or runs only on
// a press must say what the tablet will do: there is no default line for it, least of all "No restart".
export function specProblem(spec, confirm = true) {
  const careful = spec.restart || spec.danger || pressOnly(spec);
  if (careful && !(typeof spec.tablet === "string" && spec.tablet.trim())) return `"${spec.title || spec.kind}" restarts or is dangerous, so it must say what the tablet will do`;
  if (spec.requires !== undefined && !(typeof spec.requires === "string" && spec.requires.trim())) return `"${spec.title || spec.kind}" has a required tick with no words`;
  if (spec.blocked && typeof spec.blocked.queue === "function" && !(typeof spec.blocked.go === "string" && spec.blocked.go.trim())) return `"${spec.title || spec.kind}" queues when blocked, so its queue button needs its words (blocked.go)`;
  if (confirm === false && spec.requires) return `"${spec.title || spec.kind}" has a required tick, so it always asks first`;
  if (confirm === false && careful) return `"${spec.title || spec.kind}" restarts, is dangerous or runs only on a press, so it always asks first`;
  return "";
}
