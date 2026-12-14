import { useCallback, useEffect, useState } from "react";
import { Link, useHistory } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
import { useLiveReload } from "../ui/live";

// The Paprika integration, opened from its row in Integrations: how the sync with Paprika is doing, the settings file
// of the rMPaprika app on the reMarkable, the Paprika login, and how often Paprika is asked.

const CONFIG_DIR = "/home/root/.config/rmpaprika";
const APP_URL = "https://github.com/MaymiPR/rMPaprika/releases/latest";
const OPEN_PACES = { 15: "Every 15 seconds", 30: "Every 30 seconds", 60: "Every minute", 120: "Every 2 minutes", 300: "Every 5 minutes", 0: "Only when I tap refresh in the app" };
const IDLE_PACES = { 300: "Every 5 minutes", 900: "Every 15 minutes", 3600: "Every hour", 0: "Never" };

const copy = (text) => navigator.clipboard.writeText(text).then(() => toast.success("Copied")).catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
const when = (seconds) => ago(new Date(seconds * 1000).toISOString());
const clock = (seconds) => new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

function download(name, text) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

function Group({ heading, children }) {
  return (
    <section className="ob-group">
      {heading && <h2>{heading}</h2>}
      <div className="ob-group-rows">{children}</div>
    </section>
  );
}

function Row({ name, desc, children }) {
  return (
    <div className="ob-row">
      <span className="ob-row-text"><strong>{name}</strong>{desc && <small>{desc}</small>}</span>
      {children && <span className="ob-row-control">{children}</span>}
    </div>
  );
}

// A pace that is not one of the choices (set by hand) is shown as it is.
function Pace({ label, help, value, options, onChange }) {
  const all = value in options ? options : { ...options, [value]: `Every ${value} seconds` };
  return (
    <label className="ob-row">
      <span className="ob-row-text"><strong>{label}</strong>{help && <small>{help}</small>}</span>
      <select value={value} aria-label={label} onChange={(e) => onChange(Number(e.target.value))}>
        {Object.entries(all).sort((a, b) => (Number(a[0]) || 1e9) - (Number(b[0]) || 1e9)).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
      </select>
    </label>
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

// One line on how it is doing, for the row in Integrations too.
export function paprikaState(o) {
  const st = o.status;
  if (!st) return "";
  if (st.error) return ", the last check failed";
  if (st.pausedUntil * 1000 > Date.now()) return ", paused by Paprika";
  return st.loaded ? ", running" : ", starting";
}

function Status({ o }) {
  const st = o.status || {};
  const paused = st.pausedUntil * 1000 > Date.now();
  let title = "Starting";
  let mood = "";
  if (st.error && !paused) { title = "The last check failed"; mood = "warn"; }
  else if (paused) { title = `Paprika asked for a pause until ${clock(st.pausedUntil)}`; mood = "paused"; }
  else if (st.loaded) { title = "Running"; mood = "ok"; }
  const lists = st.lists || [];
  return (
    <div className={`ob-status ${mood}`} role="status">
      <div className="ob-status-head">
        <span className="ob-status-icon"><Icon name="sync" /></span>
        <div>
          <strong>{title}</strong>
          <div className="muted">
            {st.checked ? `Paprika was asked ${when(st.checked)}. ` : "Paprika is read within a few seconds. "}
            {st.appOpen ? "The app on the reMarkable is open." : "The app on the reMarkable is closed."}
          </div>
        </div>
      </div>
      {st.error && <div className="notice error">{st.error}</div>}
      {st.loaded && (
        <ul className="ob-chips">
          <li><b>{st.pantry}</b> in the pantry</li>
          {lists.map((l) => <li key={l.name}><b>{l.toBuy}</b> to buy on {l.name}</li>)}
          {st.waiting > 0 && <li><b>{st.waiting}</b> {st.waiting === 1 ? "change" : "changes"} on the way to Paprika</li>}
          {st.toCheck > 0 && <li><b>{st.toCheck}</b> handwritten {st.toCheck === 1 ? "line" : "lines"} to check in the app</li>}
        </ul>
      )}
    </div>
  );
}

// The app's settings file comes from here, with a token made for it; the commands put it on the reMarkable from the
// computer it was downloaded to.
function AppSetup({ o, onMade }) {
  const [made, setMade] = useState(null);
  const [tablet, setTablet] = useState(() => { try { return localStorage.getItem("ob-tablet") || "10.11.99.1"; } catch { return "10.11.99.1"; } });
  useEffect(() => { try { localStorage.setItem("ob-tablet", tablet); } catch { /* the address is only a convenience */ } }, [tablet]);
  const make = async () => {
    if ((made || o.token) && !await confirm({ title: "Make a new token?", text: "The token made before stops working: the app on the reMarkable then needs the new config.qml.", action: "Make a new token" })) return;
    apiService.paprikaToken().then((r) => {
      setMade(r);
      download("config.qml", r.configQml);
      toast.success("config.qml is downloaded");
      onMade();
    }).catch((e) => toast.error(reason(e)));
  };
  const at = `root@${tablet.trim() || "10.11.99.1"}`;
  const commands = [
    `cd ~/Downloads`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR}"`,
    `scp config.qml ${at}:${CONFIG_DIR}/config.qml`,
    `ssh ${at} "chmod 600 ${CONFIG_DIR}/config.qml"`,
  ].join("\n");
  return (
    <Group heading="The app on the reMarkable">
      <p className="ob-text">
        The rMPaprika app (an AppLoad app) draws the lists and sends every tap to this server at <code>{o.url}</code>. It reads that address and a token from its settings file.
      </p>
      <Row name="1. The settings file" desc={o.token || made ? "config.qml holds this server's address and the token. A token is shown once: making a new one stops the old one." : "config.qml holds this server's address and a token made for the app. No token is made yet."}>
        <button type="button" className="btn primary" onClick={make}><Icon name="download" />{o.token || made ? "Make a new token" : "Download config.qml"}</button>
      </Row>
      {made && (
        <div className="ob-row ob-row-block">
          <span className="ob-row-text">
            <strong>The new token</strong>
            <small>It is in the config.qml just downloaded. This is the only time it is shown; the server keeps a fingerprint of it, not the token.</small>
          </span>
          <div className="copy-line">
            <pre aria-label="Token">{made.token}</pre>
            <button type="button" className="btn" onClick={() => copy(made.token)}>Copy</button>
          </div>
        </div>
      )}
      <Row name="2. The reMarkable's address" desc="10.11.99.1 over the USB cable; on Wi-Fi, the address under Settings, Help, About, Copyrights and licenses. The SSH password is shown there too.">
        <input type="text" className="ob-tablet" value={tablet} onChange={(e) => setTablet(e.target.value)} aria-label="The reMarkable's address" spellCheck="false" />
      </Row>
      <div className="ob-row ob-row-block">
        <span className="ob-row-text">
          <strong>3. Put the file in place</strong>
          <small>In a terminal on the computer that downloaded it (on Windows, PowerShell). Each command asks for the reMarkable's SSH password. Change the first line if your downloads go elsewhere.</small>
        </span>
        <div className="copy-line">
          <pre aria-label="Commands">{commands}</pre>
          <button type="button" className="btn" onClick={() => copy(commands)}>Copy</button>
        </div>
      </div>
      <Row name="4. Open the app" desc="Close rMPaprika on the reMarkable and open it again from AppLoad: the pantry and the lists appear. Not installed yet? The app is in rMPaprika's latest release.">
        <a className="btn" href={APP_URL} target="_blank" rel="noopener noreferrer"><Icon name="download" />Get the app</a>
      </Row>
    </Group>
  );
}

// The lists as a document in the library: a switch, and the folder the document is kept in.
function LibraryPage({ o, onChange }) {
  const [on, setOn] = useState(!!o.page);
  const [folder, setFolder] = useState(o.folder || "");
  useEffect(() => setOn(!!o.page), [o.page]);
  useEffect(() => setFolder(o.folder || ""), [o.folder]);
  return (
    <Group heading="A page in the library">
      <label className="ob-row">
        <span className="ob-row-text">
          <strong>Keep the lists as a document</strong>
          <small>The document {o.pageName} holds the pantry and every grocery list, for the pen and without the app. A tick in a box or a line through an item is a tick in Paprika, and a line written under a grocery list is added to it. The page is drawn again when something changes.</small>
        </span>
        <input type="checkbox" className="ob-switch" role="switch" aria-label="Keep the lists as a document" checked={on} onChange={(e) => { setOn(e.target.checked); onChange({ page: e.target.checked }, e.target.checked ? "On: the document is on its way to the reMarkable" : "Off: the document stays where it is and is no longer updated"); }} />
      </label>
      <div className="ob-row ob-row-block">
        <form className="ob-heartbeat" onSubmit={(e) => { e.preventDefault(); onChange({ folder: folder.trim() }, "Saved"); }}>
          <label className="field">
            <span>Folder</span>
            <input name="paprikafolder" value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="Kitchen" spellCheck="false" autoComplete="off" />
            <small>Where a new document is made; the folder is made when it is missing. Empty: the top of the library. A document that exists can be moved on the reMarkable and is still kept up to date.</small>
          </label>
          <button type="submit" className="btn">Save</button>
        </form>
      </div>
    </Group>
  );
}

// An address called after every good check: an Uptime Kuma push monitor, for example.
function Heartbeat({ value, onSave }) {
  const [url, setUrl] = useState(value || "");
  useEffect(() => setUrl(value || ""), [value]);
  return (
    <form className="ob-heartbeat" onSubmit={(e) => { e.preventDefault(); onSave(url.trim()); }}>
      <label className="field">
        <span>Call an address after every good check</span>
        <input type="url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://status.example.com/api/push/CHANGE_ME?status=up&msg=OK" spellCheck="false" autoComplete="off" />
        <small>At most once a minute, for a monitor that warns when the calls stop (an Uptime Kuma push monitor, for example). With the pace below set to Never, calls stop while the app is closed. Empty: none.</small>
      </label>
      <button type="submit" className="btn">Save</button>
    </form>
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
  if (!o.connected) {
    return (
      <div className="page narrow">
        <p className="crumbs"><Link to="/integrations">Integrations</Link></p>
        <h1>Paprika</h1>
        <div className="empty">
          <strong>No Paprika account connected</strong>
          Connect it in Integrations: Add integration, then Paprika.
          <div style={{ marginTop: "1rem" }}><Link className="btn primary" to="/integrations">Go to Integrations</Link></div>
        </div>
      </div>
    );
  }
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
    <div className="page ob">
      <p className="crumbs">
        <Link to="/integrations">Integrations</Link>
        <Icon name="right" />
        <span>Paprika</span>
      </p>
      <div className="page-head">
        <div>
          <h1>Paprika</h1>
          <p>The pantry and grocery lists of your Paprika account, in the rMPaprika app on the reMarkable. A tick there is a tick in Paprika, and the other way round.</p>
        </div>
        <div className="actions">
          <button className="btn" onClick={check}><Icon name="refresh" />Check now</button>
        </div>
      </div>
      <Status o={o} />
      <AppSetup o={o} onMade={load} />
      <Group heading="Paprika">
        <Row name="Account" desc={`${o.email}. The password is kept on this server for your account only.`}>
          <button type="button" className="btn" onClick={() => setLogin(true)}>Change the login</button>
        </Row>
        <Pace label="While the app is open" help="How often Paprika is asked whether something changed on a phone. Paprika refuses clients that ask too often; the server then slows down by itself." value={o.interval} options={OPEN_PACES} onChange={(v) => change({ interval: v }, "Saved")} />
        <Pace label="While the app is closed" help="Keeps the lists ready for the moment the app opens. The app also asks Paprika when it opens." value={o.idle} options={IDLE_PACES} onChange={(v) => change({ idle: v }, "Saved")} />
        <Row name="Items written with the pen" desc={o.handwriting
          ? "Read with the server's MyScript keys, the ones the reMarkable's own handwriting conversion uses. A line that cannot be read with confidence waits in the app under Check these."
          : "Off: this server has no MyScript keys (RMAPI_HWR_APPLICATIONKEY and RMAPI_HWR_HMAC). Items can still be typed in the app."} />
      </Group>
      <LibraryPage o={o} onChange={change} />
      <Group heading="The connection">
        <div className="ob-row ob-row-block"><Heartbeat value={o.heartbeat} onSave={(url) => change({ heartbeat: url }, url ? "Saved: it is called after the next good check" : "No address is called")} /></div>
        <Row name="Disconnect" desc="The server forgets the Paprika login and the app's token. Nothing changes in Paprika.">
          <button type="button" className="btn danger" onClick={disconnect}>Disconnect</button>
        </Row>
      </Group>
      {login && <LoginDialog email={o.email} onClose={() => setLogin(false)} onSaved={() => { setLogin(false); load(); }} />}
    </div>
  );
}
