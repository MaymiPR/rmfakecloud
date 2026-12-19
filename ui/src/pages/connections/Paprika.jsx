import { useCallback, useEffect, useState } from "react";
import { useHistory, useParams } from "react-router-dom";
import apiService from "../../services/api.service";
import Icon from "../../ui/Icon";
import { Dialog, confirm } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { ago } from "../../ui/time";
import { useLiveReload } from "../../ui/live";
import { Choice, Commands, Group, Guide, IntegrationPage, Monitor, NavRow, NotConnected, Row, StatusCard, Step, TabletField, TABLET_HELP } from "../../ui/integration";
import { RMPAPRIKA, copy, download, useTablet } from "../../ui/clientFiles";
import TabletInstall from "../../ui/TabletInstall";
import { paprikaState } from "./integrationStates";

// The Paprika integration, opened from its row in Integrations. The page says how the sync with Paprika is doing and
// holds the login in one Settings box; the app on the reMarkable and Advanced are folder rows, each a page of its own.

const CONFIG_DIR = "/home/root/.config/rmpaprika";
const APP_DIR = "/home/root/xovi/exthome/appload";
const OPEN_PACES = { 15: "15 s", 30: "30 s", 60: "1 min", 120: "2 min", 300: "5 min", 0: "On refresh" };
const IDLE_PACES = { 300: "5 min", 900: "15 min", 3600: "1 hour", 0: "Never" };

const when = (seconds) => ago(new Date(seconds * 1000).toISOString());

// the folder rows of the front page, each a page of its own
const PAGES = {
  app: "The app on the reMarkable",
  advanced: "Advanced",
};

// How the app stands, in a few words.
const appState = (o) => {
  const st = o.status || {};
  return st.appOpen ? "Works. The app is open."
    : st.appSeen > 0 ? `Works. The app last asked ${when(st.appSeen)}.`
      : o.token ? "A config.qml was made. The app has not asked since this server started." : "Not set up yet.";
};

// A pace that is not one of the choices (set by hand) is shown as it is. "On refresh" asks only when refresh is
// tapped in the app.
function Pace({ label, help, value, options, onChange }) {
  const all = value in options ? options : { ...options, [value]: `${value} s` };
  const order = Object.keys(all).sort((a, b) => (Number(a) || 1e9) - (Number(b) || 1e9));
  return <Choice label={label} help={help} value={String(value)} options={all} order={order} onChange={(v) => onChange(Number(v))} />;
}

// The e-mail address and password of Paprika's cloud sync. The server signs in before it keeps them.
export function PaprikaFields({ form, set }) {
  return (
    <>
      <div className="setup" role="note" aria-label="Connect Paprika">
        <p><strong>Your Paprika pantry and grocery lists on the reMarkable.</strong> The rMPaprika app on the reMarkable shows them; a tick there is a tick in Paprika on your phone a moment later.</p>
        <ol className="setup-steps">
          <li>In a Paprika app, open Settings, then Cloud Sync, and note the account it syncs with.</li>
          <li>Enter that account's e-mail address and password below.</li>
        </ol>
      </div>
      <label className="field">
        <span>Paprika e-mail address</span>
        <input type="email" name="paprikaemail" value={form.paprikaemail} onChange={set} placeholder="you@example.com" autoComplete="off" spellCheck="false" autoFocus />
      </label>
      <label className="field">
        <span>Paprika password</span>
        <input type="password" name="paprikapassword" value={form.paprikapassword} onChange={set} autoComplete="new-password" />
        <small>Kept on this server for your account only, to sign in at Paprika. It is never shown again and never written to the log.</small>
      </label>
    </>
  );
}

function LoginDialog({ email, onClose, onSaved }) {
  const [form, setForm] = useState({ paprikaemail: email || "", paprikapassword: "" });
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.value });
  const save = async () => {
    setBusy(true);
    try {
      await apiService.paprikaConnect(form.paprikaemail.trim(), form.paprikapassword);
      toast.success("Paprika accepted the login");
      onSaved();
    } catch (e) {
      setError(reason(e));
      setBusy(false);
    }
  };
  return (
    <Dialog title="The Paprika login" onClose={onClose} onSubmit={save}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn primary" disabled={busy}>{busy ? "Signing in..." : "Sign in at Paprika"}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      <label className="field">
        <span>Paprika e-mail address</span>
        <input type="email" name="paprikaemail" value={form.paprikaemail} onChange={set} autoComplete="off" spellCheck="false" />
      </label>
      <label className="field">
        <span>Paprika password</span>
        <input type="password" name="paprikapassword" value={form.paprikapassword} onChange={set} autoComplete="new-password" autoFocus />
        <small>Another account replaces the lists of this one on the reMarkable.</small>
      </label>
    </Dialog>
  );
}

function Status({ o }) {
  const st = o.status || {};
  const state = paprikaState(o);
  const lists = st.lists || [];
  const line = `${state.mood === "paused" ? `${state.title}. ` : ""}${st.checked ? `Paprika was asked ${when(st.checked)}.` : "Paprika is read within a few seconds."} ${st.appOpen ? "The app on the reMarkable is open." : "The app on the reMarkable is closed."}`;
  const chips = st.loaded ? [
    [st.pantry, "in the pantry"],
    ...lists.map((l) => [l.toBuy, `to buy on ${l.name}`]),
    ...(st.waiting > 0 ? [[st.waiting, `${st.waiting === 1 ? "change" : "changes"} on the way to Paprika`]] : []),
  ] : [];
  return (
    <StatusCard mood={state.mood} line={line} error={st.error} chips={chips} />
  );
}

// Putting the app on the reMarkable, as a guide: the app's release, its settings file with a token made for it, and
// one block of commands for both. A step is marked done when the server has seen it: a token was made, the app asked.
function AppGuide({ o, onMade }) {
  const [made, setMade] = useState(null);
  const [tablet, setTablet, at] = useTablet();
  const st = o.status || {};
  const has = o.token || !!made;
  const seen = st.appSeen > 0;
  const make = async () => {
    if (has && !await confirm({ title: "Make a new token?", text: "The token made before stops working: the app on the reMarkable then needs the new config.qml.", action: "Make a new token" })) return;
    apiService.paprikaToken().then((r) => {
      setMade(r);
      download("config.qml", r.configQml);
      toast.success("config.qml is downloaded");
      onMade();
    }).catch((e) => toast.error(reason(e)));
  };
  const commands = [
    `tar -xf ${RMPAPRIKA.file}`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR} ${APP_DIR}"`,
    `scp -r rmpaprika ${at}:${APP_DIR}/`,
    `scp config.qml ${at}:${CONFIG_DIR}/config.qml`,
    `ssh ${at} "chmod 600 ${CONFIG_DIR}/config.qml"`,
  ].join("\n");
  const state = made && !seen ? "A config.qml was made. The app has not asked since this server started." : appState(o);
  return (
    <Guide heading="Setup" state={state} done={has && seen}
      intro={<p>The rMPaprika app, for a reMarkable with xovi, shows the lists and sends every tap to this server. It opens from AppLoad, or from its own entry in the sidebar.</p>}>
      <Step n={1} name="Download the app" done={seen} desc={<>rMPaprika {RMPAPRIKA.version}, the release that matches this server. <a href={RMPAPRIKA.page} target="_blank" rel="noopener noreferrer">Release page</a>.</>}>
        <a className="btn" href={RMPAPRIKA.url}><Icon name="download" />Download rMPaprika {RMPAPRIKA.version}</a>
      </Step>
      <Step n={2} name="Download config.qml" done={has} desc="This server's address and a token for the app. A new token stops the old one.">
        <button type="button" className={`btn${has ? "" : " primary"}`} onClick={make}><Icon name="download" />{has ? "Make a new token" : "Download config.qml"}</button>
        {made && (
          <div className="copy-line">
            <pre aria-label="Token">{made.token}</pre>
            <button type="button" className="btn" onClick={() => copy(made.token)}>Copy</button>
          </div>
        )}
        {made && <small className="muted">The new token, shown this once. It is in the config.qml just downloaded.</small>}
      </Step>
      <Step n={3} name="Copy both to the reMarkable" done={seen} desc={TABLET_HELP}>
        <TabletField value={tablet} onChange={setTablet} />
        <Commands text={commands} />
        <small className="muted">On Linux, use <code>unzip {RMPAPRIKA.file}</code> in place of the first line.</small>
        {o.sidebarEntry && (
          <small className="muted" data-sidebar-entry>Without AppLoad: the tablet's setup script (Devices, Other ways to connect, Set up from a computer) offers rMPaprika's sidebar entry, which puts the app on the reMarkable itself. Then only <code>config.qml</code> is copied: the second line and the last two.</small>
        )}
      </Step>
      <Step n={4} name="Open the app" done={seen} desc="Open rMPaprika from AppLoad, or Paprika in the sidebar with the sidebar entry (close it first if it was open): the pantry and the lists appear." />
    </Guide>
  );
}

export default function Paprika() {
  const { page: route = null } = useParams();
  const page = PAGES[route] ? route : null;
  const [o, setO] = useState(null);
  const [login, setLogin] = useState(false);
  const history = useHistory();
  const load = useCallback(() => {
    apiService.paprika().then(setO).catch((e) => toast.error(`Could not load Paprika: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);
  // the status moves by itself: when Paprika was asked, whether the app is open
  useEffect(() => {
    const t = setInterval(load, 10000);
    return () => clearInterval(t);
  }, [load]);

  const go = (p) => { history.push(p ? `/connections/paprika/${p}` : "/connections/paprika"); window.scrollTo(0, 0); };

  if (o === null) return <div className="page"><span className="spinner" /></div>;
  if (!o.connected) return <NotConnected title="Paprika" heading="No Paprika account connected" text="Connect it in Connections: Add a connection, then Paprika." />;
  const change = (patch, done) => apiService.paprikaSettings(patch).then(() => { toast.success(done); load(); }).catch((e) => { toast.error(reason(e)); load(); });
  const check = () => apiService.paprikaCheck().then(() => { toast.success("Paprika was asked just now"); load(); }).catch((e) => { toast.error(reason(e)); load(); });
  const disconnect = async () => {
    if (!await confirm({ title: "Disconnect Paprika?", text: "The app on the reMarkable stops working and this server forgets the Paprika login. Nothing changes in Paprika.", action: "Disconnect", danger: true })) return;
    apiService.paprikaDisconnect().then(() => {
      toast.success("Disconnected");
      history.push("/connections");
    }).catch((e) => toast.error(reason(e)));
  };
  const pages = {
    app: <>
      <TabletInstall action="install-paprika" field="paprika" client="rmpaprika" name="rMPaprika app" desc={o.sidebarEntry ? "The pantry and the lists on the tablet, from AppLoad or the sidebar." : "The pantry and the lists on the tablet. Needs AppLoad."} onDone={load} />
      <AppGuide o={o} onMade={load} />
    </>,
    advanced: (
      <Group>
        <Pace label="While the app is open" help="How often Paprika is asked for changes. Too often, and the server slows down." value={o.interval} options={OPEN_PACES} onChange={(v) => change({ interval: v }, "Saved")} />
        <Pace label="While the app is closed" help="Keeps the lists ready for when the app opens." value={o.idle} options={IDLE_PACES} onChange={(v) => change({ idle: v }, "Saved")} />
        <Monitor label="Call an address after every good check" value={o.heartbeat}
          onSave={(url) => change({ heartbeat: url }, url ? "Saved: it is called after the next good check" : "No address is called")} />
        <Row name="Disconnect" desc="The server forgets the Paprika login and the app's token. Nothing changes in Paprika.">
          <button type="button" className="btn danger" onClick={disconnect}>Disconnect</button>
        </Row>
      </Group>
    ),
  };
  const front = (
    <>
      <Status o={o} />
      <Group heading="Settings">
        <Row name="Account" desc={o.email}>
          <button type="button" className="btn" onClick={() => setLogin(true)}>Change the login</button>
        </Row>
      </Group>
      <Group>
        <NavRow icon="tablet" name={PAGES.app} desc={appState(o)} onOpen={() => go("app")} />
        <NavRow icon="gear" name={PAGES.advanced} desc="How often Paprika is asked, disconnect" onOpen={() => go("advanced")} />
      </Group>
    </>
  );
  return (
    <IntegrationPage title={page ? PAGES[page] : "Paprika"} status={page ? null : paprikaState(o)} onBack={page ? () => go(null) : null}
      trail={page ? [{ to: "/connections/paprika", label: "Paprika" }, { label: PAGES[page] }] : [{ label: "Paprika" }]}
      actions={!page && <button className="btn" onClick={check}><Icon name="refresh" />Check now</button>}>
      {page ? pages[page] : front}
      {login && <LoginDialog email={o.email} onClose={() => setLogin(false)} onSaved={() => { setLogin(false); load(); }} />}
    </IntegrationPage>
  );
}
