// `pnpm test`: the safety rules of the action pattern (docs/design/spec.html, The action pattern).
//  1. specProblem refuses an action that restarts, is dangerous or runs only on a press without its line on what the
//     tablet will do, or with confirm={false}.
//     A required tick has words and always gets its dialog. waitOn names the tablet and the queue's action.
//  3. blockerOf turns the tablet's readiness into the dialog's why and queue button, and never a queue for a press.
//  2. No <Action> in the source sets confirm={false} on Unlink, Unpair, Put back, a software install, a slot switch
//     or a reboot.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { blockerOf, PRESS_ONLY, specProblem } from "../src/ui/actionRules.js";

let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  if (!ok) failed += 1;
};

check(specProblem({ title: "Back up now?", tablet: "No restart · about 2 minutes" }) === "", "a plain action with its line passes");
check(specProblem({ title: "Sync now?" }, false) === "", "an action that restarts nothing may skip its dialog");
check(specProblem({ title: "Restart its app?", restart: true }) !== "", "an action that restarts must say what the tablet will do");
check(specProblem({ title: "Restart its app?", restart: true, tablet: "  " }) !== "", "a blank line counts as none");
check(specProblem({ title: "Remove it?", danger: true }) !== "", "a dangerous action must say what the tablet will do");
for (const kind of PRESS_ONLY) {
  check(specProblem({ kind }) !== "", `${kind} must say what the tablet will do`);
  check(specProblem({ kind, tablet: "Restarts the tablet" }, false) !== "", `${kind} always asks first`);
}
check(specProblem({ title: "Restart its app?", restart: true, tablet: "Restarts its app" }, false) !== "", "an action that restarts always asks first");
check(specProblem({ title: "Put it back?", requires: "Replaces the documents" }, false) !== "", "an action with a required tick always asks first");
check(specProblem({ title: "Put it back?", requires: " " }) !== "", "a required tick has words");
check(specProblem({ title: "Put it back?", requires: "Replaces the documents" }) === "", "a required tick with words passes");
check(specProblem({ title: "Back up now?", blocked: { why: "It is away.", queue: () => {} } }) !== "", "a queue button needs its words");
check(specProblem({ title: "Back up now?", blocked: { why: "It is away.", go: "Run when it is back", queue: () => {} } }) === "", "a queue with its words passes");
check(specProblem({ title: "Back up now?", blocked: { why: "It is away." } }) === "", "blocked with no queue is allowed: it only says why");

const WORDS = new RegExp(`kind:\\s*["'](${PRESS_ONLY.join("|")})["']|unlink|unpair|put back|install|slot|reboot`, "i");
const src = join(fileURLToPath(new URL(".", import.meta.url)), "..", "src");
const files = (dir) => readdirSync(dir).flatMap((n) => {
  const p = join(dir, n);
  return statSync(p).isDirectory() ? files(p) : /\.(jsx?|tsx?)$/.test(n) ? [p] : [];
});
const bad = [];
for (const file of files(src)) {
  const text = readFileSync(file, "utf8");
  for (let at = text.indexOf("confirm={false}"); at !== -1; at = text.indexOf("confirm={false}", at + 1)) {
    const open = text.lastIndexOf("<Action", at);
    if (open === -1) continue;
    const ends = [text.indexOf("</Action>", at), text.indexOf("/>", at)].filter((i) => i !== -1);
    const element = text.slice(open, ends.length ? Math.min(...ends) : at);
    if (WORDS.test(element)) bad.push(`${relative(src, file)}:${text.slice(0, at).split("\n").length}`);
  }
}
check(bad.length === 0, `no confirm={false} on an action that runs only on a press${bad.length ? `: ${bad.join(", ")}` : ""}`);

// 3. Safe to do now: what the readiness of the tablet makes of an action
const R = { reachable: true, goodTime: true, reason: "Now is a good time.", busy: null, restarts: { count: 0, windowMin: 10, nextOkAt: null } };
check(specProblem({ title: "Restart?", waitOn: { device: "", action: "restart" } }) !== "", "waitOn names its tablet");
check(specProblem({ title: "Restart?", waitOn: { device: "d", action: "restart" } }) === "", "a waitOn with its tablet and action passes");
check(blockerOf(R, true) === null && blockerOf(null, true) === null, "a tablet that can take it now, or one not read yet, blocks nothing");
const away = blockerOf({ ...R, reachable: false, goodTime: false, reason: "Not now: the tablet is asleep or off the network." }, false);
check(away && away.when === "back" && away.go === "Run when it is back" && /asleep or away/.test(away.why), "an asleep tablet queues the action for when it is back");
const busy = blockerOf({ ...R, goodTime: false, busy: { what: "a backup" }, reason: "Not now" }, false);
check(busy && busy.go === "Run when it is free" && busy.why.startsWith("A backup runs"), "a busy tablet names what runs and queues for when it ends");
const relink = blockerOf({ ...R, reachable: false, goodTime: false, reason: "Not now: the link to the tablet needs Link again." }, false);
check(relink && !relink.go && !relink.when, "a link that needs Link again is said, and nothing is queued");
const starts = { ...R, goodTime: false, restarts: { count: 3, windowMin: 10, nextOkAt: "2030-01-01T14:32:00Z" }, reason: "Not now for anything that restarts" };
check(blockerOf(starts, false) === null && /^Run it at /.test(blockerOf(starts, true).go), "the start limit holds only an action that restarts the interface");
const held = blockerOf({ ...R, reachable: false, goodTime: false, reason: "Not now: asleep." }, false, true);
check(held && held.why === "Not now: asleep." && !held.go, "a press-only action gets the reason only, never a queue");

if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
