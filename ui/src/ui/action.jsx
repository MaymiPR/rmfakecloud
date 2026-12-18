// The action pattern of docs/design/spec.html: every action that changes a tablet, a connection or data goes the same
// way.
//  1. Ask: a dialog with the question, one line on what it does, and a grey line on what the tablet will do.
//  2. Safe to do now? When the tablet can not do it now, the grey line says why and when, and the button queues it
//     ("Run when it is back") instead of refusing.
//  3. Progress in place, where the button was.
//  4. A result line that stays, with the next step; a failure says what failed and offers Try again.
//
// <Action label="Back up now" spec={{
//   title: "Back up Paper Pro Move now?", does: "Copies its documents and settings to this server.",
//   tablet: "No restart · about 2 minutes", restart: false, go: "Back up",
//   blocked: { why: "It is away. This runs by itself when it is back.", go: "Run when it is back", queue: () => api... },
//   steps: ["Reading the tablet", "Copying documents"],
//   run: async (report) => { report(0); ...; report(1, 40); ...; return { done: "Backed up", sub: "1,280 documents" }; },
// }} />
import { useState } from "react";
import { Dialog } from "./Dialog";
import { Button, Progress, Result, What } from "./kit";
import { toast, reason } from "./toast";

export function Action({ spec, label, variant, small, icon, confirm = true, children }) {
  const [phase, setPhase] = useState("idle"); // idle, asking, running, done, failed, queued
  const [step, setStep] = useState({ at: 0, pct: undefined });
  const [out, setOut] = useState(null);
  const steps = spec.steps || [spec.going || "Working"];

  const start = async () => {
    setPhase("running");
    setStep({ at: 0, pct: undefined });
    const report = (at, pct) => setStep({ at: typeof at === "number" ? at : Math.max(0, steps.indexOf(at)), pct });
    try {
      const r = (await spec.run(report)) || {};
      setOut({ title: r.done || spec.done || "Done", sub: r.sub, next: r.next });
      setPhase("done");
      if (spec.toast !== false) toast.success(r.done || spec.done || "Done");
    } catch (e) {
      setOut({ title: spec.failed ? spec.failed(e) : `Could not ${(spec.go || label).toLowerCase()}: ${reason(e)}` });
      setPhase("failed");
      toast.error(spec.failed ? spec.failed(e) : reason(e));
    }
  };
  const queue = async () => {
    setPhase("running");
    try {
      const q = (await spec.blocked.queue()) || {};
      setOut({ title: `Queued: runs ${q.when || spec.blocked.when || "when it can"}`, id: q.id });
      setPhase("queued");
      toast.info(`Queued: runs ${q.when || spec.blocked.when || "when it can"}`);
    } catch (e) {
      setOut({ title: `Could not queue it: ${reason(e)}` });
      setPhase("failed");
    }
  };
  const cancel = async () => {
    try {
      if (spec.blocked && spec.blocked.cancel) await spec.blocked.cancel(out && out.id);
      setPhase("idle");
      toast.info("Cancelled");
    } catch (e) {
      toast.error(reason(e));
    }
  };
  const press = () => (confirm === false && !spec.blocked ? start() : setPhase("asking"));

  if (phase === "running") return <Progress step={steps[step.at] || steps[0]} pct={step.pct} steps={steps} at={step.at} detail={spec.detail} />;
  if (phase === "done") return <Result title={out.title} sub={out.sub}>{out.next}</Result>;
  if (phase === "failed") return <Result failed title={out.title}><Button small onClick={press}>Try again</Button></Result>;
  if (phase === "queued") return <Result title={out.title} sub="Kept on this server. Cancel it any time."><Button small variant="quiet" onClick={cancel}>Cancel</Button></Result>;

  const b = spec.blocked;
  return (
    <>
      {children ? children(press) : <Button variant={variant} small={small} icon={icon} onClick={press}>{label}</Button>}
      {phase === "asking" && (
        <Dialog title={spec.title} onClose={() => setPhase("idle")} onSubmit={() => (b ? queue() : start())}
          footer={<>
            <Button onClick={() => setPhase("idle")}>Cancel</Button>
            {b
              ? <Button type="submit" variant="primary" autoFocus>{b.go}</Button>
              : <Button type="submit" variant={spec.danger ? "danger" : "primary"} solid={spec.danger} autoFocus>{spec.go || label}</Button>}
          </>}>
          {spec.does && <p className="sheet-text">{spec.does}</p>}
          <What icon={spec.restart ? "power" : "tablet"}>{spec.tablet || "No restart"}</What>
          {b && <What icon="clock" warn>{b.why}</What>}
          {spec.extra}
        </Dialog>
      )}
    </>
  );
}
