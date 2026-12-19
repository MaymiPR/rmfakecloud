// The Keep awake row of the Tools tab: the tablet's own mod, rmKeepAwake. Installed, a switch shows what the tablet
// says, with what holds it awake; not installed, the row says what it does and opens the Mods tab to install it; after
// a software update that broke its service, the row offers Repair. The switch is the tablet's answer, read after the
// command, never what was asked.
import { useEffect, useState } from "react";
import { Action } from "../../ui/action";
import { Button, LinkButton, Row, Status, Switch } from "../../ui/kit";
import { toast, reason } from "../../ui/toast";
import { tabletPath } from "../../routes";
import { keepAwake, repairKeepAwake, setKeepAwake } from "../../services/keepawake.api";

const BATTERY = "The tablet stays unlocked and uses battery while this is on.";
const WHAT = "Keeps the tablet from sleeping, for reading or while a timer runs.";
const HOLDERS = { paprika: "a Paprika timer" };

const clock = (unix) => new Date(unix * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// What holds it awake, in words: "On" for the switch, else the holders and when the last timed hold ends
export function holdWords(s) {
  if (!s.holding) return s.switch === "on" ? "On, but not holding it now: its service is not running." : "Off.";
  const reasons = s.reasons || [];
  if (reasons.includes("switch")) return "On.";
  const who = reasons.map((r) => HOLDERS[r] || r).join(" and ") || "something on the tablet";
  return `Held by ${who}${s.until > 0 ? ` until ${clock(s.until)}` : ""}.`;
}

export default function KeepAwake({ device, busy, name }) {
  const id = device.id;
  const [s, setS] = useState(null);
  const [failed, setFailed] = useState("");
  const [asking, setAsking] = useState(false);
  const read = () => keepAwake(id).then((r) => { setS(r); setFailed(""); }).catch((e) => setFailed(reason(e)));
  useEffect(() => { read(); }, [id]); // eslint-disable-line react-hooks/exhaustive-deps

  const flip = async (on) => {
    setAsking(true);
    try {
      const now = await setKeepAwake(id, on);
      setS(now);
      if ((now.switch === "on") !== on) toast.error(`${name} still says Keep awake is ${now.switch}.`);
    } catch (e) {
      toast.error(`Keep awake stays ${on ? "off" : "on"}: ${reason(e)}`);
    } finally {
      setAsking(false);
    }
  };

  if (failed) {
    return (
      <Row icon="sun" title="Keep awake" sub={`Could not read it: ${failed}`}>
        <Button small variant="quiet" onClick={read}>Try again</Button>
      </Row>
    );
  }
  if (!s) return <Row icon="sun" title="Keep awake" sub="Reading the tablet." />;
  if (!s.installed) {
    return (
      <Row icon="sun" title="Keep awake" sub={`${WHAT} Install Keep awake to use this.`} meta={<Status mood="none">Not installed</Status>}>
        <LinkButton to={`${tabletPath(id, "mods")}?add=rmkeepawake`} small>Install</LinkButton>
      </Row>
    );
  }
  if (s.repair) {
    return (
      <Row icon="sun" title="Keep awake" sub="A software update took its service away. Repair sets it up again." meta={<Status mood="warn">Needs a repair</Status>}>
        <Action spec={{
          title: "Repair Keep awake?", does: "Sets its service up again on the tablet. The switch keeps its setting.",
          tablet: "No restart. A few seconds.", go: "Repair", steps: ["Repairing Keep awake"],
          run: () => repairKeepAwake(id).then(read).then(() => ({ done: "Keep awake repaired" })),
        }}>
          {(press) => <Button small disabled={busy} onClick={press}>Repair</Button>}
        </Action>
      </Row>
    );
  }
  return (
    <Row icon="sun" title="Keep awake" sub={`${holdWords(s)} ${BATTERY}`} meta={<Status mood={s.holding ? "ok" : "none"}>{s.holding ? "Awake" : "Off"}</Status>}>
      <Switch label="Keep awake" checked={s.switch === "on"} disabled={busy || asking} onChange={flip} />
    </Row>
  );
}
