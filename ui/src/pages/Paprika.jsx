import { useCallback, useEffect, useId, useState } from "react";
import { useHistory } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
import { useLiveReload } from "../ui/live";
import { Advanced, Commands, Group, Guide, Hint, IntegrationPage, Monitor, More, NotConnected, Row, StatusCard, Step, TabletField, TextSetting, Toggle, TABLET_HELP, TERMINAL_HELP } from "../ui/integration";
import { RMPAPRIKA, copy, download, useTablet } from "../ui/clientFiles";
import { paprikaState } from "./integrationStates";

// The Paprika integration, opened from its row in Integrations. The page says how the sync with Paprika is doing,
// walks through putting the rMPaprika app on the reMarkable until the app has asked, then holds the lists as a
// document and the login. How often Paprika is asked, the monitor and disconnecting wait under Advanced.

const CONFIG_DIR = "/home/root/.config/rmpaprika";
const APP_DIR = "/home/root/xovi/exthome/appload";
const OPEN_PACES = { 15: "Every 15 seconds", 30: "Every 30 seconds", 60: "Every minute", 120: "Every 2 minutes", 300: "Every 5 minutes", 0: "Only when I tap refresh in the app" };
const IDLE_PACES = { 300: "Every 5 minutes", 900: "Every 15 minutes", 3600: "Every hour", 0: "Never" };

const when = (seconds) => ago(new Date(seconds * 1000).toISOString());

// A pace that is not one of the choices (set by hand) is shown as it is.
function Pace({ label, help, more, value, options, onChange }) {
  const id = useId();
  const all = value in options ? options : { ...options, [value]: `Every ${value} seconds` };
  return (
    <div className="ob-row">
      <span className="ob-row-text">
        <label htmlFor={id}><strong>{label}</strong></label>
        <Hint desc={help} more={more} />
      </span>
      <select id={id} value={value} aria-label={label} onChange={(e) => onChange(Number(e.target.value))}>
        {Object.entries(all).sort((a, b) => (Number(a[0]) || 1e9) - (Number(b[0]) || 1e9)).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
      </select>
    </div>
  );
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
  const line = `${st.checked ? `Paprika was asked ${when(st.checked)}.` : "Paprika is read within a few seconds."} ${st.appOpen ? "The app on the reMarkable is open." : "The app on the reMarkable is closed."}`;
  const chips = st.loaded ? [
    [st.pantry, "in the pantry"],
    ...lists.map((l) => [l.toBuy, `to buy on ${l.name}`]),
    ...(st.waiting > 0 ? [[st.waiting, `${st.waiting === 1 ? "change" : "changes"} on the way to Paprika`]] : []),
    ...(st.toCheck > 0 ? [[st.toCheck, `handwritten ${st.toCheck === 1 ? "line" : "lines"} to check in the app`]] : []),
  ] : [];
  return (
    <StatusCard mood={state.mood} title={state.title} line={line} error={st.error} chips={chips}>
      <More label="How it works">The pantry and grocery lists of your Paprika account show in the rMPaprika app on the reMarkable. A tick there is a tick in Paprika, and the other way round.</More>
    </StatusCard>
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
    `cd ~/Downloads`,
    `tar -xf ${RMPAPRIKA.file}`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR} ${APP_DIR}"`,
    `scp -r rmpaprika ${at}:${APP_DIR}/`,
    `scp config.qml ${at}:${CONFIG_DIR}/config.qml`,
    `ssh ${at} "chmod 600 ${CONFIG_DIR}/config.qml"`,
  ].join("\n");
  const state = st.appOpen ? "Works. The app is open."
    : seen ? `Works. The app last asked ${when(st.appSeen)}.`
      : has ? "A config.qml was made. The app has not asked since this server started." : "Not set up yet.";
  return (
    <Guide heading="The app on the reMarkable" state={state} done={has && seen} open={!o.token || !!made}
      intro={<>
        <p>The rMPaprika app draws the lists and sends every tap to this server.</p>
        <More label="What it needs">
          <p>A reMarkable with xovi and AppLoad: rMPaprika is an AppLoad app. It reads this server's address, <code>{o.url}</code>, and a token from its settings file.</p>
          <p>Steps 3 and 4 can be done again with the files you have. A new token stops the old one.</p>
        </More>
      </>}>
      <Step n={1} name="Download the app" done={seen} desc={`rMPaprika ${RMPAPRIKA.version}, into your downloads folder.`}
        more={<p>This is the release of rMPaprika whose app speaks this server's Paprika API, so the two cannot drift apart. Its notes and checksums are on <a href={RMPAPRIKA.page} target="_blank" rel="noopener noreferrer">the release's page</a>.</p>}>
        <a className="btn" href={RMPAPRIKA.url}><Icon name="download" />Download rMPaprika {RMPAPRIKA.version}</a>
      </Step>
      <Step n={2} name="Download config.qml" done={has} desc="The app's settings file: this server's address and a token made for the app."
        more="A token is shown once: making a new one stops the old one. The server keeps a fingerprint of it, not the token.">
        <button type="button" className={`btn${has ? "" : " primary"}`} onClick={make}><Icon name="download" />{has ? "Make a new token" : "Download config.qml"}</button>
        {made && (
          <div className="copy-line">
            <pre aria-label="Token">{made.token}</pre>
            <button type="button" className="btn" onClick={() => copy(made.token)}>Copy</button>
          </div>
        )}
        {made && <small className="muted">The new token, shown this once. It is in the config.qml just downloaded.</small>}
      </Step>
      <Step n={3} name="Copy both to the reMarkable" done={seen} desc="Set the reMarkable's address, then run the commands in a terminal."
        more={<><p>{TABLET_HELP}</p><p>{TERMINAL_HELP}</p><p>On Linux, use <code>unzip {RMPAPRIKA.file}</code> in place of the second line.</p></>}>
        <TabletField value={tablet} onChange={setTablet} />
        <Commands text={commands} />
      </Step>
      <Step n={4} name="Open the app" done={seen} desc="Open rMPaprika from AppLoad on the reMarkable: the pantry and the lists appear."
        more="If the app was open, close it and open it again so it reads the new settings file." />
    </Guide>
  );
}

// The lists as a document in the library: a switch, and the folder the document is kept in.
function LibraryPage({ o, onChange }) {
  return (
    <Group heading="In the library">
      <Toggle label="Keep the lists as a document" help="The pantry and every grocery list as one document, for the pen and without the app." checked={!!o.page}
        more={`The document is named ${o.pageName}. A tick in a box or a line through an item is a tick in Paprika, and a line written under a grocery list is added to it. The page is drawn again when something changes.`}
        onChange={(v) => onChange({ page: v }, v ? "On: the document is on its way to the reMarkable" : "Off: the document stays where it is and is no longer updated")} />
      <TextSetting label="Folder for the document" name="paprikafolder" placeholder="Kitchen" value={o.folder} desc="Empty: the top of the library."
        more="Where a new document is made. The folder is made when it is missing. A document that exists can be moved on the reMarkable and is still kept up to date."
        onSave={(folder) => onChange({ folder }, "Saved")} />
    </Group>
  );
}

export default function Paprika() {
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

  if (o === null) return <div className="page"><span className="spinner" /></div>;
  if (!o.connected) return <NotConnected title="Paprika" heading="No Paprika account connected" text="Connect it in Integrations: Add integration, then Paprika." />;
  const change = (patch, done) => apiService.paprikaSettings(patch).then(() => { toast.success(done); load(); }).catch((e) => { toast.error(reason(e)); load(); });
  const check = () => apiService.paprikaCheck().then(() => { toast.success("Paprika was asked just now"); load(); }).catch((e) => { toast.error(reason(e)); load(); });
  const disconnect = async () => {
    if (!await confirm({ title: "Disconnect Paprika?", text: "The app on the reMarkable stops working and this server forgets the Paprika login. Nothing changes in Paprika.", action: "Disconnect", danger: true })) return;
    apiService.paprikaDisconnect().then(() => {
      toast.success("Disconnected");
      history.push("/integrations");
    }).catch((e) => toast.error(reason(e)));
  };
  return (
    <IntegrationPage title="Paprika" trail={[{ label: "Paprika" }]}
      actions={<button className="btn" onClick={check}><Icon name="refresh" />Check now</button>}>
      <Status o={o} />
      <AppGuide o={o} onMade={load} />
      <LibraryPage o={o} onChange={change} />
      <Group heading="Paprika">
        <Row name="Account" desc={o.email} more="The password is kept on this server for your account only.">
          <button type="button" className="btn" onClick={() => setLogin(true)}>Change the login</button>
        </Row>
      </Group>
      <Advanced state="How often Paprika is asked, items written with the pen, a monitor, disconnect">
        <Pace label="While the app is open" help="How often Paprika is asked whether something changed on a phone." more="Paprika refuses clients that ask too often. The server then slows down by itself." value={o.interval} options={OPEN_PACES} onChange={(v) => change({ interval: v }, "Saved")} />
        <Pace label="While the app is closed" help="Keeps the lists ready for the moment the app opens." more="The app also asks Paprika when it opens." value={o.idle} options={IDLE_PACES} onChange={(v) => change({ idle: v }, "Saved")} />
        <Row name="Items written with the pen" desc={o.handwriting ? "On: read with the server's MyScript keys." : "Off: this server has no MyScript keys."}
          more={o.handwriting
            ? "The keys are the ones the reMarkable's own handwriting conversion uses. A line that cannot be read with confidence waits in the app under Check these."
            : "The keys are RMAPI_HWR_APPLICATIONKEY and RMAPI_HWR_HMAC in the server's settings. Items can still be typed in the app."} />
        <Monitor label="Call an address after every good check" value={o.heartbeat}
          more="At most once a minute, for a monitor that warns when the calls stop (an Uptime Kuma push monitor, for example). With the pace while the app is closed set to Never, calls stop while the app is closed."
          onSave={(url) => change({ heartbeat: url }, url ? "Saved: it is called after the next good check" : "No address is called")} />
        <Row name="Disconnect" desc="The server forgets the Paprika login and the app's token. Nothing changes in Paprika.">
          <button type="button" className="btn danger" onClick={disconnect}>Disconnect</button>
        </Row>
      </Advanced>
      {login && <LoginDialog email={o.email} onClose={() => setLogin(false)} onSaved={() => { setLogin(false); load(); }} />}
    </IntegrationPage>
  );
}
