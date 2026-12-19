// What the Connections pages share and the ui kit does not have yet: the back link, a field, a line to copy, and the
// numbered steps of a setup. Their styles are in connections.css.
import { Link } from "react-router-dom";
import Icon from "../../ui/Icon";
import { Action } from "../../ui/action";
import { Button, LinkButton, Row, Status } from "../../ui/kit";
import { tabletPath } from "../../routes";
import apiService from "../../services/api.service";
import { reason } from "../../ui/toast";
import { toast } from "../../ui/toast";
import "./connections.css";

export function Back({ to = "/connections", children = "Connections" }) {
  return <Link className="cn-back" to={to}><Icon name="left" />{children}</Link>;
}

// A field: label above, help below.
export function Field({ label, help, children }) {
  return <label className="field"><span>{label}</span>{children}{help && <small>{help}</small>}</label>;
}

export function Copy({ text, label = "Copy" }) {
  const copy = () => navigator.clipboard.writeText(text)
    .then(() => toast.success("Copied"))
    .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return <Button small onClick={copy}>{label}</Button>;
}

// The numbered steps of a setup page.
export const Steps = ({ children }) => <ol className="cn-steps">{children}</ol>;
export const Step = ({ title, children }) => <li><h3>{title}</h3>{children}</li>;

// A section head inside a page.
export const Section = ({ children }) => <h2 className="cn-h2">{children}</h2>;

// What this server put on one linked tablet (an app, menu entries): its state in a word, and Repair when its key no
// longer works. Repair writes config.qml again, which restarts the tablet's interface, so it asks first.
const PIECE = { none: ["", "Not installed"], current: ["ok", "Installed"], update: ["warn", "Update waits"], changed: ["warn", "Changed on the tablet"] };
const BROKEN = { refused: "Its key no longer works.", lately: "It still sends an older key.", address: "It calls another address." };

export function TabletPiece({ l, count, field, client, what, onDone }) {
  const piece = l.pieces?.[field];
  const config = l.configs?.[client]?.state;
  const broken = (piece?.state === "current" || piece?.state === "changed") && BROKEN[config];
  const [mood, word] = broken ? ["bad", "Stopped"] : PIECE[piece?.state] || ["", "Not read yet"];
  const name = l.product || "the tablet";
  const sub = broken || (piece?.state === "current" && piece.installed ? `Version ${piece.installed}.` : piece?.state === "update" ? "Update it from the tablet's Tools." : piece?.state === "none" ? "Install it from the tablet's Tools." : "");
  return (
    <Row icon="tablet" title={count > 1 ? `${what} on ${name}` : `${what} on the tablet`} sub={sub} meta={<Status mood={mood}>{word}</Status>}>
      {broken ? (
        <Action label="Repair" variant="primary" small spec={{
          title: `Repair it on ${name}?`, go: "Repair", restart: true, steps: ["Writing its settings", "Restarting the interface"],
          does: "Writes its config.qml again with a new key.",
          tablet: `${name} restarts its interface once, about a minute. Open documents stay open.`,
          failed: (e) => `Could not repair it: ${reason(e)}`,
          run: async (report) => { report(0); await apiService.repairTabletConfig(l.device, client); onDone(); return { done: "Repaired: it works again" }; },
        }} />
      ) : (
        <LinkButton small variant="quiet" to={tabletPath(l.device, "tools")}>Open Tools</LinkButton>
      )}
    </Row>
  );
}
