// Paprika (docs/design/spec.html; the prototype's #paprika): how the sync with Paprika is doing, the app on each
// linked tablet, the app without a linked tablet, how often Paprika is asked, and the account. One page; the old
// addresses of its sub-pages open it too.
import { useCallback, useEffect, useRef, useState } from "react";
import { useHistory } from "react-router-dom";
import apiService from "../../services/api.service";
import { Action } from "../../ui/action";
import { Dialog } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { ago } from "../../ui/time";
import { useLiveReload } from "../../ui/live";
import useWhileVisible from "../../ui/useWhileVisible";
import { RMPAPRIKA, download, useTablet } from "../../ui/clientFiles";
import { Button, Empty, ErrorBox, Fold, Group, LinkButton, Loading, Notice, PageHead, Row, Select, Status } from "../../ui/kit";
import { tabletPath } from "../../routes";
import { paprikaState } from "./integrationStates";
import { Back, Copy, Field, Section, Step, Steps } from "./parts";

const CONFIG_DIR = "/home/root/.config/rmpaprika";
const APP_DIR = "/home/root/xovi/exthome/appload";
const OPEN_PACES = { 15: "Every 15 seconds", 30: "Every 30 seconds", 60: "Every minute", 120: "Every 2 minutes", 300: "Every 5 minutes", 0: "Only on refresh" };
const IDLE_PACES = { 300: "Every 5 minutes", 900: "Every 15 minutes", 3600: "Every hour", 0: "Never" };

const when = (seconds) => ago(new Date(seconds * 1000).toISOString());
const clock = (seconds) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

// A pace as the one select; a pace set by hand that is none of the choices is offered as it is.
function Pace({ label, value, options, onChange }) {
  const all = String(value) in options ? options : { ...options, [value]: `Every ${value} seconds` };
  const order = Object.keys(all).sort((a, b) => (Number(a) || 1e9) - (Number(b) || 1e9));
  return <Select name={label} label={label} value={String(value)} options={order.map((v) => ({ value: v, label: all[v] }))} onChange={(v) => onChange(Number(v))} />;
}

// What was read, in one line: when, the pantry, each list, what waits to go to Paprika.
function readLine(st) {
  if (!st.loaded) return st.checked ? `Asked ${when(st.checked)}` : "Paprika is read within a few seconds";
  const parts = [st.checked ? `Read ${when(st.checked)}` : "Read", `${st.pantry} in the pantry`, ...(st.lists || []).map((l) => `${l.toBuy} to buy on ${l.name}`)];
  if (st.waiting > 0) parts.push(`${st.waiting} ${st.waiting === 1 ? "change" : "changes"} on the way to Paprika`);
  return parts.join(" · ");
}

// The app on one linked tablet: its state as a word, and Repair when its key no longer works.
const PIECE = { none: ["", "Not installed"], current: ["ok", "Installed"], update: ["warn", "Update waits"], changed: ["warn", "Changed on the tablet"] };
const BROKEN = { refused: "Its key no longer works.", lately: "It still sends an older key.", address: "It calls another address." };

function TabletApp({ l, count, onDone }) {
  const piece = l.pieces?.paprika;
  const config = l.configs?.rmpaprika?.state;
  const broken = (piece?.state === "current" || piece?.state === "changed") && BROKEN[config];
  const [mood, word] = broken ? ["bad", "App stopped"] : PIECE[piece?.state] || ["", "Not read yet"];
  const name = l.product || "the tablet";
  const sub = broken || (piece?.state === "current" && piece.installed ? `Version ${piece.installed}.` : piece?.state === "update" ? "Update it from the tablet's Tools." : piece?.state === "none" ? "Install it from the tablet's Tools." : "");
  return (
    <Row icon="tablet" title={count > 1 ? `The app on ${name}` : "The app on the tablet"} sub={sub} meta={<Status mood={mood}>{word}</Status>}>
      {broken ? (
        <Action label="Repair" variant="primary" small spec={{
          title: `Repair the app on ${name}?`, go: "Repair", restart: true, steps: ["Writing its settings", "Restarting its app"],
          does: "Writes the app's config.qml again with a new key.",
          tablet: `${name} restarts its app once, about a minute. Open documents stay open.`,
          failed: (e) => `Could not repair it: ${reason(e)}`,
          run: async (report) => { report(0); await apiService.repairTabletConfig(l.device, "rmpaprika"); onDone(); return { done: "Repaired: the app works again" }; },
        }} />
      ) : (
        <LinkButton small variant="quiet" to={tabletPath(l.device, "tools")}>Open Tools</LinkButton>
      )}
    </Row>
  );
}

// The key the app signs in with, made here: config.qml downloads with it, and it shows once. A key that exists is only
// replaced, after a question, because the app on the tablet stops until it gets the new file.
function KeyAction({ has, onMade, label }) {
  return (
    <Action label={label} variant={has ? "quiet" : "primary"} small confirm={has} spec={{
      title: "Make a new key?", go: "Make a new key", steps: ["Making a key"],
      does: "config.qml downloads with the new key. The old key stops working at once.",
      tablet: "The app on the tablet stops showing the lists until it gets the new config.qml. Repair does that for a linked tablet.",
      failed: (e) => reason(e),
      run: async () => {
        const r = await apiService.paprikaToken();
        download("config.qml", r.configQml);
        onMade();
        return {
          done: "config.qml is downloaded", sub: "The key in it, shown this once:",
          next: <div className="cn-copy cn-key"><pre aria-label="Key">{r.token}</pre><Copy text={r.token} /></div>,
        };
      },
    }} />
  );
}

// Putting the app on a tablet that is not linked: the release, config.qml, the commands that copy both.
function ByHand({ o, onMade }) {
  const [tablet, setTablet, at] = useTablet();
  // a key made here stays shown with its result after the page reads that a key exists
  const [first] = useState(!o.token);
  const commands = [
    `tar -xf ${RMPAPRIKA.file}`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR} ${APP_DIR}"`,
    `scp -r rmpaprika ${at}:${APP_DIR}/`,
    `scp config.qml ${at}:${CONFIG_DIR}/config.qml`,
    `ssh ${at} "chmod 600 ${CONFIG_DIR}/config.qml"`,
  ].join("\n");
  return (
    <Steps>
      <Step title="Download the app">
        <p className="muted">rMPaprika {RMPAPRIKA.version}, for a tablet with xovi and AppLoad. <a href={RMPAPRIKA.page} target="_blank" rel="noopener noreferrer">Release page</a></p>
        <a className="btn small" href={RMPAPRIKA.url}>Download rMPaprika {RMPAPRIKA.version}</a>
      </Step>
      <Step title="Download config.qml">
        <p className="muted">This server's address and a key for the app.</p>
        {o.token && !first ? <p className="faint">Made already. Make a new key below for a new file.</p> : <KeyAction has={false} label="Download config.qml" onMade={onMade} />}
      </Step>
      <Step title="Copy both to the tablet">
        <Field label="The tablet's address" help="10.11.99.1 over USB. On Wi-Fi: Settings, Help, About, Copyrights and licenses.">
          <input type="text" value={tablet} onChange={(e) => setTablet(e.target.value)} spellCheck="false" autoComplete="off" />
        </Field>
        <p className="faint">In a terminal (PowerShell on Windows), in the folder of the downloads:</p>
        <div className="cn-copy"><pre aria-label="Commands">{commands}</pre><Copy text={commands} /></div>
        <p className="faint">On Linux, <code>unzip {RMPAPRIKA.file}</code> in place of the first line.</p>
      </Step>
      <Step title="Open it">
        <p className="muted">From AppLoad, or Paprika in the sidebar where the sidebar entry is installed. The pantry and the lists appear.</p>
      </Step>
    </Steps>
  );
}

function HeartbeatDialog({ value, onClose, onSave }) {
  const [url, setUrl] = useState(value || "");
  return (
    <Dialog title="Call an address after every good check" onClose={onClose} onSubmit={() => onSave(url.trim())}
      footer={<><Button onClick={onClose}>Cancel</Button><Button type="submit" variant="primary">Save</Button></>}>
      <p className="sheet-text">At most once a minute, for a monitor that warns when the checks stop. Empty: none is called.</p>
      <Field label="Address"><input type="url" name="heartbeat" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://status.example.com/api/push/CHANGE_ME" spellCheck="false" autoComplete="off" autoFocus /></Field>
    </Dialog>
  );
}

function LoginDialog({ email, onClose, onSaved }) {
  const [form, setForm] = useState({ email: email || "", password: "" });
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.value });
  return (
    <Dialog title="Change the Paprika login" onClose={onClose}
      footer={<>
        <Button onClick={onClose}>Cancel</Button>
        <Action label="Sign in at Paprika" variant="primary" confirm={false} spec={{
          title: "Sign in at Paprika", go: "Sign in", steps: ["Signing in at Paprika"], failed: (e) => reason(e),
          run: async () => {
            if (!form.email.trim() || !form.password) throw new Error("Enter the email and the password of the Paprika account.");
            await apiService.paprikaConnect(form.email.trim(), form.password);
            onSaved();
            return { done: "Paprika accepted the login" };
          },
        }} />
      </>}>
      <p className="sheet-text">Another account replaces these lists on the tablet.</p>
      <Field label="Paprika email"><input type="email" name="email" value={form.email} onChange={set} autoComplete="off" spellCheck="false" /></Field>
      <Field label="Paprika password"><input type="password" name="password" value={form.password} onChange={set} autoComplete="new-password" autoFocus /></Field>
    </Dialog>
  );
}

export default function Paprika() {
  const [o, setO] = useState(null);
  const [failed, setFailed] = useState("");
  const [links, setLinks] = useState(null);
  const [dialog, setDialog] = useState(null);
  // the way by hand starts open when there is no key yet, and stays as it is when one is made
  const byHand = useRef(null);
  const history = useHistory();
  const load = useCallback(() => {
    apiService.paprika().then((r) => { setO(r); setFailed(""); }).catch((e) => setFailed(reason(e)));
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);
  // the status moves by itself: when Paprika was asked, whether the app is open
  useEffect(() => {
    const t = setInterval(load, 10000);
    return () => clearInterval(t);
  }, [load]);
  const loadLinks = useCallback(() => {
    apiService.listTabletLinks().then((r) => setLinks(r.links.filter((l) => l.linked && !l.unpaired))).catch(() => setLinks([]));
  }, []);
  useWhileVisible(loadLinks, 30000);

  const head = (lead) => <><Back /><PageHead title="Paprika" lead={lead} /></>;
  if (failed && !o) return <div className="page narrow cn-page">{head()}<ErrorBox what="Paprika" why={`${failed}. The login and the lists are safe.`} onRetry={load} /></div>;
  if (!o) return <div className="page narrow cn-page">{head()}<Loading rows={3} label="Loading Paprika" /></div>;
  if (!o.connected) {
    return (
      <div className="page narrow cn-page">
        <Back />
        <Group>
          <Empty icon="recipe" title="No Paprika account connected" action={<LinkButton to="/connections/add/paprika" variant="primary">Connect Paprika</LinkButton>}>
            Bring your pantry and grocery lists to the tablet.
          </Empty>
        </Group>
      </div>
    );
  }
  if (byHand.current === null) byHand.current = !o.token;
  const st = o.status || {};
  const state = paprikaState(o);
  const paused = state.mood === "paused";
  const change = (patch, done) => apiService.paprikaSettings(patch).then(() => { toast.success(done); load(); }).catch((e) => { toast.error(reason(e)); load(); });
  const linked = links || [];
  const tools = linked.find((l) => l.current);
  return (
    <div className="page narrow cn-page">
      {head("Your pantry and grocery lists on the reMarkable.")}
      {st.error && !paused && <Notice kind="bad"><b>The last check failed.</b> {st.error}</Notice>}
      {paused && <Notice kind="info">Paprika asked for a pause until {clock(st.pausedUntil)}. The lists are read again then.</Notice>}
      <Group className="pk-status">
        <Row icon="recipe" title={o.email} sub={readLine(st)} meta={<Status mood={state.mood === "ok" ? "ok" : state.mood === "warn" ? "warn" : ""}>{state.mood === "ok" ? (st.appOpen ? "The app is open" : "Works") : state.title}</Status>}>
          <Action label="Check now" small confirm={false} spec={{
            title: "Check Paprika now", go: "Check now", steps: ["Asking Paprika"], toast: false, failed: (e) => reason(e),
            run: async () => { await apiService.paprikaCheck(); load(); return { done: "Read just now" }; },
          }} />
        </Row>
        {linked.map((l) => <TabletApp key={l.device} l={l} count={linked.length} onDone={() => { load(); loadLinks(); }} />)}
      </Group>

      <Section>The app on the tablet</Section>
      <Group>
        {tools ? (
          <Row title="Installed as an extra" sub="Install, update and repair it from the tablet's Tools.">
            <LinkButton small to={tabletPath(tools.device, "tools")}>Open Tools</LinkButton>
          </Row>
        ) : (
          <Row title="No linked tablet" sub="Link a tablet in Devices to install the app from here, or put it on by hand below.">
            <LinkButton small to="/settings/devices">Devices</LinkButton>
          </Row>
        )}
        <Fold title="Without a linked tablet" sub="Download the app and its settings file" open={!tools && byHand.current}>
          <ByHand o={o} onMade={load} />
        </Fold>
        {o.token && (
          <Row title="Make a new key" sub="The old one stops working at once.">
            <KeyAction has label="New key" onMade={load} />
          </Row>
        )}
      </Group>

      <Section>How often</Section>
      <Group>
        <Row title="While the app is open" sub="Too often slows the server down.">
          <Pace label="While the app is open" value={o.interval} options={OPEN_PACES} onChange={(v) => change({ interval: v }, "Saved")} />
        </Row>
        <Row title="While the app is closed" sub="Keeps the lists ready.">
          <Pace label="While the app is closed" value={o.idle} options={IDLE_PACES} onChange={(v) => change({ idle: v }, "Saved")} />
        </Row>
        <Row title="Call an address after every good check" sub={o.heartbeat || "None is called."}>
          <Button small variant="quiet" onClick={() => setDialog("heartbeat")}>{o.heartbeat ? "Change" : "Set"}</Button>
        </Row>
      </Group>

      <Section>Account</Section>
      <Group>
        <Row title="Change the login" sub="Another account replaces these lists on the tablet.">
          <Button small variant="quiet" onClick={() => setDialog("login")}>Change</Button>
        </Row>
        <Row title="Disconnect Paprika" sub="The server forgets the login and the app's key. Nothing changes in Paprika.">
          <Action label="Disconnect" variant="danger" small spec={{
            title: "Disconnect Paprika?", go: "Disconnect", danger: true, steps: ["Disconnecting"], failed: (e) => reason(e),
            does: "The server forgets the login and the app's key. Nothing changes in Paprika.",
            tablet: "Nothing restarts. The app on the tablet stops showing the lists until Paprika is connected again.",
            run: async () => { await apiService.paprikaDisconnect(); history.push("/connections"); return { done: "Disconnected" }; },
          }} />
        </Row>
      </Group>

      {dialog === "heartbeat" && (
        <HeartbeatDialog value={o.heartbeat} onClose={() => setDialog(null)}
          onSave={(url) => { setDialog(null); change({ heartbeat: url }, url ? "Saved: it is called after the next good check" : "No address is called"); }} />
      )}
      {dialog === "login" && <LoginDialog email={o.email} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); load(); }} />}
    </div>
  );
}
