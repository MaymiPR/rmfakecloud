// What the Connections pages share: the back link to Connections, a line to copy, a section head, and the row of what
// this server put on a linked tablet. Their styles are in connections.css.
import { Action } from "../../ui/action";
import { BackLink, Button, LinkButton, Row, Status } from "../../ui/kit";
import { tabletPath } from "../../routes";
import apiService from "../../services/api.service";
import { reason, toast } from "../../ui/toast";
import "./connections.css";

export const Back = ({ to = "/connections", children = "Connections" }) => <BackLink to={to}>{children}</BackLink>;

export function Copy({ text, label = "Copy" }) {
  const copy = () => navigator.clipboard.writeText(text)
    .then(() => toast.success("Copied"))
    .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return <Button small onClick={copy}>{label}</Button>;
}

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
          waitOn: { device: l.device, action: "repair-config", args: { client } },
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
