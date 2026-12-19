// What the Connections pages share: the back link to Connections, a line to copy, a section head, and the row of what
// this server put on a linked tablet. Their styles are in connections.css.
import { Action } from "../../ui/action";
import { BackLink, Button, LinkButton, Row, Status } from "../../ui/kit";
import { tabletPath } from "../../routes";
import apiService from "../../services/api.service";
import { reason, toast } from "../../ui/toast";
import { writeClipboard } from "../../ui/clientFiles";
import "./connections.css";

export const Back = ({ to = "/connections", children = "Connections" }) => <BackLink to={to}>{children}</BackLink>;

export function Copy({ text, label = "Copy" }) {
  const copy = () => writeClipboard(text)
    .then(() => toast.success("Copied"))
    .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return <Button small onClick={copy}>{label}</Button>;
}

// A section head inside a page.
export const Section = ({ children }) => <h2 className="cn-h2">{children}</h2>;

// What this server put on one linked tablet (an app, menu entries): its state in a word; Install or Update on a tablet
// whose software it was tested on, and Repair when its key no longer works. Each restarts the tablet's interface, so
// it asks first, and waits for the tablet when it can not take it now. Anything else is on the tablet's Tools.
const PIECE = { none: ["", "Not installed"], current: ["ok", "Installed"], update: ["warn", "Update waits"], changed: ["warn", "Changed on the tablet"] };
const BROKEN = { refused: "Its key no longer works.", lately: "It still sends an older key.", address: "It calls another address." };

export function TabletPiece({ l, count, field, client, what, onDone }) {
  const piece = l.pieces?.[field];
  const config = l.configs?.[client]?.state;
  const broken = (piece?.state === "current" || piece?.state === "changed") && BROKEN[config];
  const [mood, word] = broken ? ["bad", "Stopped"] : PIECE[piece?.state] || ["", "Not read yet"];
  const name = l.product || "the tablet";
  const action = `install-${field}`;
  const install = !broken && l.current && l.tested !== false && (piece?.state === "none" || piece?.state === "update");
  const sub = broken || (piece?.state === "current" && piece.installed ? `Version ${piece.installed}.`
    : piece?.state === "update" ? (install ? `Version ${piece.pinned} waits.` : "Update it from the tablet's Tools.")
      : piece?.state === "none" ? (install ? "" : "Install it from the tablet's Tools.") : "");
  const go = piece?.state === "update" ? "Update" : "Install";
  return (
    <Row icon="tablet" title={count > 1 ? `${what} on ${name}` : `${what} on the tablet`} sub={sub} meta={<Status mood={mood}>{word}</Status>}>
      {broken ? (
        <Action label="Repair" variant="primary" small spec={{
          title: `Repair it on ${name}?`, go: "Repair", restart: true, steps: ["Writing its settings", "Restarting the interface"],
          waitOn: { device: l.device, action: "repair-config", args: { client } },
          does: "Writes its config.qml again with a new key.",
          tablet: `${name} restarts its interface once, about a minute. The open document closes; nothing is lost.`,
          failed: (e) => `Could not repair it: ${reason(e)}`,
          run: async (report) => { report(0); await apiService.repairTabletConfig(l.device, client); onDone(); return { done: "Repaired: it works again" }; },
        }} />
      ) : install ? (
        <Action label={go} variant="primary" small spec={{
          title: `${go} it on ${name}?`, go, restart: true, steps: [go === "Update" ? "Updating it" : "Installing it", "Restarting the interface"],
          waitOn: { device: l.device, action, args: {} },
          does: go === "Update" ? `Puts version ${piece.pinned} on the tablet, with this server's address and a key.` : "Puts it on the tablet, with this server's address and a key.",
          tablet: `${name} restarts its interface once, about a minute. The open document closes; nothing is lost.`,
          failed: (e) => `Could not ${go.toLowerCase()} it: ${reason(e)}`,
          run: async (report) => { report(0); await apiService.runTabletAction(l.device, action); onDone(); return { done: go === "Update" ? "Updated" : "Installed" }; },
        }} />
      ) : (
        <LinkButton small variant="quiet" to={tabletPath(l.device, "tools")}>Open Tools</LinkButton>
      )}
    </Row>
  );
}
