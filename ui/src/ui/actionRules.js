// The safety rules of the action pattern (docs/design/spec.html, The action pattern), kept apart from the component
// so that `pnpm test` can check them without a browser.

// Actions that run only on a press: never queued, never without their dialog.
export const PRESS_ONLY = ["unlink", "forget", "unpair", "putBack", "softwareInstall", "slotSwitch", "reboot"];

export const pressOnly = (spec) => PRESS_ONLY.includes(spec.kind);

// What is wrong with a spec, or "" when nothing is. A required tick (`requires`, its words) needs its dialog. An action that restarts the tablet, is dangerous or runs only on
// a press must say what the tablet will do: there is no default line for it, least of all "No restart".
export function specProblem(spec, confirm = true) {
  const careful = spec.restart || spec.danger || pressOnly(spec);
  if (careful && !(typeof spec.tablet === "string" && spec.tablet.trim())) return `"${spec.title || spec.kind}" restarts or is dangerous, so it must say what the tablet will do`;
  if (spec.requires !== undefined && !(typeof spec.requires === "string" && spec.requires.trim())) return `"${spec.title || spec.kind}" has a required tick with no words`;
  if (spec.blocked && typeof spec.blocked.queue === "function" && !(typeof spec.blocked.go === "string" && spec.blocked.go.trim())) return `"${spec.title || spec.kind}" queues when blocked, so its queue button needs its words (blocked.go)`;
  if (spec.waitOn !== undefined && !(spec.waitOn && typeof spec.waitOn.device === "string" && spec.waitOn.device && typeof spec.waitOn.action === "string" && spec.waitOn.action)) return `"${spec.title || spec.kind}" waits on a tablet, so waitOn names the tablet and the queue's action`;
  if (confirm === false && spec.requires) return `"${spec.title || spec.kind}" has a required tick, so it always asks first`;
  if (confirm === false && careful) return `"${spec.title || spec.kind}" restarts, is dangerous or runs only on a press, so it always asks first`;
  return "";
}

const time = (iso) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// What stops an action now, from the tablet's readiness, as the action pattern's `blocked` without its queue:
// { why, go, when, whenWords } to wait on the server, { why } when it can only wait for a press, or null when the
// tablet can take it now. `restarts`: the action starts the tablet's interface.
export function blockerOf(r, restarts, onlyPress = false) {
  if (onlyPress && r && !r.goodTime) return { why: r.reason };
  if (!r || r.goodTime) return null;
  if (r.busy) {
    const what = r.busy.what.charAt(0).toUpperCase() + r.busy.what.slice(1);
    return { why: `${what} runs on the tablet. This runs by itself when it ends.`, go: "Run when it is free", when: "back", whenWords: "when the tablet is free" };
  }
  if (!r.reachable) {
    if (/link again/i.test(r.reason)) return { why: "The tablet's link needs Link again before anything runs on it." };
    return { why: "The tablet is asleep or away. This runs by itself when it is back.", go: "Run when it is back", when: "back", whenWords: "when it is back" };
  }
  if (restarts && r.restarts?.nextOkAt) {
    const at = time(r.restarts.nextOkAt);
    return { why: `Its interface was started ${r.restarts.count} times in ${r.restarts.windowMin} minutes, so it waits until ${at} to stay safe. You can leave it queued.`,
      go: `Run it at ${at}`, when: "back", whenWords: `at ${at}` };
  }
  return null;
}
