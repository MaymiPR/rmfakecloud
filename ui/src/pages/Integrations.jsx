import { useCallback, useEffect, useState } from "react";
import Select from "../ui/Select";
import { Link, useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useAuthState } from "../common/useAuthContext";
import { IntegrationRow, StatusDot } from "../ui/integration";
import { PaprikaFields } from "./Paprika";
import { modsState, obsidianState, paprikaState } from "./integrationStates";

const providers = {
  webdav: "WebDAV",
  ftp: "FTP",
  smb: "NAS (SMB share)",
  dropbox: "Dropbox",
  google: "Google Drive",
  onedrive: "OneDrive",
  localfs: "Folder on the server",
  slack: "Slack",
  webhook: "Messaging webhook",
  ics: "Calendar (ICS)",
  obsidian: "Obsidian vault",
  paprika: "Paprika (pantry and groceries)",
  mods: "Package manager (tablet mods)",
};

// set up once per account, with a page of their own instead of a name and an Edit button
const own = ["obsidian", "paprika", "mods"];

// A NAS's last check, as a dot and a word: green when it worked, a square when it did not, grey while it is checked
// and before any.
function nasState(check, checking) {
  if (checking) return { mood: "off", title: "Checking the connection", word: "checking" };
  if (!check) return { mood: "off", title: "Not checked yet", word: "not checked yet" };
  return check.ok ? { mood: "ok", title: "Works", word: "works" } : { mood: "warn", title: check.message, word: "cannot connect" };
}

// connected by signing in at the provider, not with fields
const cloud = ["dropbox", "google", "onedrive"];
const cloudEnv = {
  dropbox: ["RM_DROPBOX_APP_KEY", "RM_DROPBOX_APP_SECRET"],
  google: ["RM_GOOGLE_CLIENT_ID", "RM_GOOGLE_CLIENT_SECRET"],
  onedrive: ["RM_ONEDRIVE_CLIENT_ID", "RM_ONEDRIVE_CLIENT_SECRET"],
};
const callbackAddress = () => `${window.location.origin}/ui/api/integrations/oauth/callback`;

// What an administrator does once per provider: register an app there, then put its two keys in .env.
// Each step: the text, and a page to open.
const setup = {
  dropbox: {
    id: "App key",
    secret: "App secret",
    steps: [
      ["Create an app: Scoped access, Full Dropbox, any name.", "https://www.dropbox.com/developers/apps/create", "Open the Dropbox App Console"],
      ["On its Permissions tab, tick files.metadata.read, files.content.read and files.content.write, then Submit."],
      ["On its Settings tab, add the redirect address below under Redirect URIs."],
      ["Copy the App key and App secret from the Settings tab into the boxes below."],
    ],
  },
  google: {
    id: "Client ID",
    secret: "Client secret",
    steps: [
      ["Create a project, then enable the Google Drive API in it.", "https://console.cloud.google.com/apis/library/drive.googleapis.com", "Open the Drive API"],
      ["Open Google Auth Platform and choose Get started: any app name, your email, audience External.", "https://console.cloud.google.com/auth/overview", "Open Google Auth Platform"],
      ["Under Audience, choose Publish app (an app left in testing is signed out after 7 days)."],
      ["Under Clients, create a client of type Web application, with the redirect address below as an authorized redirect URI."],
      ["Copy its Client ID and Client secret into the boxes below."],
    ],
    note: "When you connect, Google says the app is not verified: it is your own app, so choose Advanced, then continue.",
  },
  onedrive: {
    id: "Application (client) ID",
    secret: "Client secret value",
    steps: [
      ["New registration: accounts in any organizational directory and personal Microsoft accounts; redirect URI of type Web, the address below.", "https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade", "Open App registrations"],
      ["Under API permissions, add the delegated Microsoft Graph permissions Files.ReadWrite and offline_access."],
      ["Under Certificates & secrets, add a client secret."],
      ["Copy the Application (client) ID from Overview and the secret's Value into the boxes below."],
    ],
    note: "Microsoft's client secrets expire after 24 months at most: renew it in time.",
  },
};

function Copy({ text, label = "Copy" }) {
  const copy = () => navigator.clipboard.writeText(text)
    .then(() => toast.success("Copied"))
    .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return <button type="button" className="btn" onClick={copy}>{label}</button>;
}

// The setup of a provider the server has no app for yet. The keys typed here only fill in the lines to copy:
// they stay in the browser.
function SetupGuide({ provider }) {
  const { state: { user } } = useAuthState();
  const admin = user && user.Roles && user.Roles[0] === "Admin";
  const [keys, setKeys] = useState({ id: "", secret: "" });
  const name = providers[provider];
  if (!admin) {
    return <div className="notice" role="note">{name} is not set up on this server yet. Ask your server's administrator to set it up.</div>;
  }
  const g = setup[provider];
  const [idVar, secretVar] = cloudEnv[provider];
  const lines = `${idVar}=${keys.id.trim() || "CHANGE_ME"}\n${secretVar}=${keys.secret.trim() || "CHANGE_ME"}`;
  return (
    <div className="setup" role="note" aria-label={`Set up ${name}`}>
      <p><strong>Set up {name} once.</strong> The server needs an app of its own at {name}; then everyone connects their own account.</p>
      <ol className="setup-steps">
        {g.steps.map(([text, href, link], i) => (
          <li key={i}>{text}{href && <> <a href={href} target="_blank" rel="noopener noreferrer">{link}</a></>}</li>
        ))}
      </ol>
      <div className="copy-line">
        <code>{callbackAddress()}</code>
        <Copy text={callbackAddress()} />
      </div>
      <label className="field"><span>{g.id}</span><input type="text" name="setup-id" value={keys.id} onChange={(e) => setKeys({ ...keys, id: e.target.value })} autoComplete="off" spellCheck="false" /></label>
      <label className="field"><span>{g.secret}</span><input type="password" name="setup-secret" value={keys.secret} onChange={(e) => setKeys({ ...keys, secret: e.target.value })} autoComplete="off" /></label>
      <p>Add these lines to the server's <code>.env</code>, then restart it (<code>docker compose up -d</code>) and open this again:</p>
      <div className="copy-line">
        <pre>{lines}</pre>
        <Copy text={lines} label="Copy lines" />
      </div>
      {g.note && <p className="muted">{g.note}</p>}
    </div>
  );
}

// Obsidian connects with Self-hosted LiveSync's setup URI: the vault's address and keys in one line.
function ObsidianFields({ form, set }) {
  return (
    <>
      <div className="setup" role="note" aria-label="Connect an Obsidian vault">
        <p><strong>Your notes and notebooks, kept in step with an Obsidian vault.</strong> The vault must sync with the Self-hosted LiveSync plugin; this server reads and writes it in LiveSync's database.</p>
        <ol className="setup-steps">
          <li>In Obsidian, open Settings, then Self-hosted LiveSync, then Setup.</li>
          <li>Choose <em>Copy current settings as a new setup URI</em> and pick a passphrase for it.</li>
          <li>Paste the URI and that passphrase below.</li>
        </ol>
        <a href="https://github.com/vrtmrz/obsidian-livesync/blob/main/docs/setup_own_server.md" target="_blank" rel="noopener noreferrer">LiveSync's setup guide</a>
      </div>
      <label className="field">
        <span>Setup URI</span>
        <textarea name="setupuri" rows={3} value={form.setupuri} onChange={set} placeholder="obsidian://setuplivesync?settings=..." spellCheck="false" autoComplete="off" autoFocus />
      </label>
      <label className="field">
        <span>Its passphrase</span>
        <input type="password" name="setuppass" value={form.setuppass} onChange={set} autoComplete="off" />
        <small>The one you picked when you copied the URI, not the vault's encryption passphrase. A time-limited URI opens until the end of the week it was made. The vault's own keys are kept on this server for this account.</small>
      </label>
      <details className="field">
        <summary>The database is reached another way from this server</summary>
        <label className="field">
          <span>Database address from this server</span>
          <input type="text" name="setupaddress" value={form.setupaddress} onChange={set} placeholder="http://couchdb:5984" spellCheck="false" autoComplete="off" />
          <small>Leave it empty to use the address in the URI. When the database runs beside this server, for example as another container, its address there.</small>
        </label>
      </details>
    </>
  );
}

function IntegrationDialog({ integration, ready, onClose, onSaved, onRemove, taken, admin }) {
  const editing = !!integration;
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState(() => ({
    name: integration?.Name || "",
    provider: integration?.Provider || "webdav",
    username: integration?.Username || "",
    password: "",
    address: integration?.Address || "",
    activetransfers: !!integration?.ActiveTransfers,
    insecure: !!integration?.Insecure,
    accesstoken: "",
    path: integration?.Path || "",
    endpoint: integration?.Endpoint || "",
    channel: integration?.Channel || "",
    share: integration?.Share || "",
    setupuri: "",
    setuppass: "",
    setupaddress: "",
    paprikaemail: "",
    paprikapassword: "",
  }));
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.type === "checkbox" ? e.target.checked : e.target.value });
  const text = (name, label, extra = {}) => (
    <label className="field">
      <span>{label}</span>
      <input type="text" name={name} value={form[name]} onChange={set} {...extra} />
    </label>
  );
  const save = async () => {
    if (p === "obsidian") return connectObsidian();
    if (p === "paprika") return connectPaprika();
    if (p === "mods") return addMods();
    if (!form.name.trim()) return setError("Give the integration a name. It is shown on the tablet.");
    try {
      if (editing) await apiService.updateintegration({ id: integration.ID, ...form });
      else await apiService.createintegration(form);
      toast.success(editing ? `Saved "${form.name}"` : `Added "${form.name}"`);
      onSaved();
    } catch (e) {
      setError(reason(e));
    }
  };
  const p = form.provider;
  const isCloud = cloud.includes(p);
  const [check, setCheck] = useState(editing ? integration.Check : null);
  const [testing, setTesting] = useState(false);
  // connects with what is typed (the saved password when the box is left empty) and lists the folder
  const testNas = async () => {
    setTesting(true);
    setCheck(null);
    try {
      setCheck(await apiService.smbTest({ ...form, id: editing ? integration.ID : "" }));
    } catch (e) {
      setCheck({ ok: false, message: reason(e) });
    } finally {
      setTesting(false);
    }
  };
  const history = useHistory();
  const connectObsidian = async () => {
    if (!form.setupuri.trim()) return setError("Paste the setup URI from LiveSync.");
    setBusy(true);
    try {
      await apiService.obsidianConnect(form.setupuri.trim(), form.setuppass, form.setupaddress.trim());
      toast.success("Obsidian is connected. Choose what syncs.");
      window.dispatchEvent(new CustomEvent("rmfakecloud:changed", { detail: { kind: "obsidian.connected" } }));
      onClose();
      history.push("/integrations/obsidian");
    } catch (e) {
      setError(reason(e));
      setBusy(false);
    }
  };
  const connectPaprika = async () => {
    if (!form.paprikaemail.trim() || !form.paprikapassword) return setError("Enter the e-mail address and the password of the Paprika account.");
    setBusy(true);
    try {
      await apiService.paprikaConnect(form.paprikaemail.trim(), form.paprikapassword);
      toast.success("Paprika is connected. Now give the app on the reMarkable its settings file.");
      onClose();
      history.push("/integrations/paprika");
    } catch (e) {
      setError(reason(e));
      setBusy(false);
    }
  };
  const addMods = async () => {
    setBusy(true);
    try {
      await apiService.modsAdd();
      toast.success("The package manager is added.");
      onClose();
      history.push("/integrations/mods");
    } catch (e) {
      setError(reason(e));
      setBusy(false);
    }
  };
  // off to the provider's sign-in; it sends the browser back to the integrations page
  const connect = async () => {
    if (!form.name.trim()) return setError("Give the integration a name. It is shown on the tablet.");
    setBusy(true);
    try {
      const { url } = await apiService.startOAuth(p, { name: form.name.trim(), origin: window.location.origin, integration: editing ? integration.ID : "" });
      window.location.assign(url);
    } catch (e) {
      setError(reason(e));
      setBusy(false);
    }
  };
  const onSubmit = p === "obsidian" ? connectObsidian : p === "paprika" ? connectPaprika : p === "mods" ? addMods : isCloud && !editing ? connect : save;
  return (
    <Dialog title={editing ? `Edit "${integration.Name}"` : "Add an integration"} onClose={onClose} onSubmit={onSubmit}
      footer={<>
        {editing && <button type="button" className="btn danger" style={{ marginRight: "auto" }} onClick={onRemove}>Remove</button>}
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        {isCloud && editing && <button type="button" className="btn" onClick={connect} disabled={busy || !ready[p]}>Connect again</button>}
        {p === "smb" && <button type="button" className="btn" onClick={testNas} disabled={testing}>{testing ? "Testing..." : "Test connection"}</button>}
        {p === "obsidian"
          ? <button type="submit" className="btn primary" disabled={busy}>{busy ? "Connecting..." : "Connect the vault"}</button>
          : p === "paprika"
            ? <button type="submit" className="btn primary" disabled={busy}>{busy ? "Signing in..." : "Connect Paprika"}</button>
          : p === "mods"
            ? <button type="submit" className="btn primary" disabled={busy}>Add the package manager</button>
          : isCloud && !editing
            ? <button type="submit" className="btn primary" disabled={busy || !ready[p]}>Connect {providers[p]}</button>
            : <button type="submit" className="btn primary">{editing ? "Save changes" : "Add integration"}</button>}
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      {editing && isCloud ? (
        <div className="field"><span>Kind</span><strong>{providers[p]}</strong></div>
      ) : (
        <div className="field">
          <span>Kind</span>
          <Select name="provider" label="Kind" value={p} onChange={(v) => { setError(""); setForm({ ...form, provider: v }); }}
            options={Object.entries(providers).filter(([id]) => !(own.includes(id) && (editing || taken[id])) && (id !== "mods" || admin)).map(([id, label]) => (
              { value: id, label: cloud.includes(id) && !ready[id] ? `${label} (needs setup)` : label }
            ))} />
        </div>
      )}
      {!own.includes(p) && text("name", "Name")}
      {p === "obsidian" && <ObsidianFields form={form} set={set} />}
      {p === "paprika" && <PaprikaFields form={form} set={set} />}
      {p === "mods" && <p className="muted">Installs, upgrades and removes Vellum's mods on a linked tablet. This server reads Vellum's package list; nothing about your tablets is sent.</p>}
      {p === "ics" && text("address", "Calendar address", { placeholder: "https://example.com/calendar.ics" })}
      {(p === "webdav" || p === "ftp") && text("address", "Server address", { placeholder: p === "ftp" ? "ftp.example.com:21" : "https://example.com/dav" })}
      {(p === "webdav" || p === "ftp") && text("username", "User name", { autoComplete: "off" })}
      {(p === "webdav" || p === "ftp") && text("password", "Password", { type: "password", autoComplete: "new-password", placeholder: editing && integration.PasswordSet ? "Saved. Empty keeps it for this address and user." : "" })}
      {p === "ftp" && (
        <label className="check"><input type="checkbox" name="activetransfers" checked={form.activetransfers} onChange={set} />Use active transfers</label>
      )}
      {(p === "ics" || p === "webdav" || p === "ftp") && (
        <label className="check"><input type="checkbox" name="insecure" checked={form.insecure} onChange={set} />Accept an invalid TLS certificate</label>
      )}
      {p === "localfs" && text("path", "Folder path on the server", { placeholder: "/data/library" })}
      {p === "smb" && <NasFields text={text} saved={editing && integration.PasswordSet} check={check} testing={testing} />}
      {isCloud && editing && (
        <p className="muted">{integration.Connected ? `Connected. ${providers[p]} files show on the tablet under this name.` : "Not connected: choose Connect again."}</p>
      )}
      {isCloud && !editing && ready[p] && (
        <p className="muted">You sign in at {providers[p]} and allow access; then {providers[p]} sends you back here.</p>
      )}
      {isCloud && !ready[p] && <SetupGuide provider={p} />}
      {p === "slack" && text("accesstoken", "Bot token", { type: "password", autoComplete: "off", placeholder: editing && integration.AccesstokenSet ? "Saved. Leave empty to keep it." : "xoxb-..." })}
      {p === "slack" && text("channel", "Channel ID", { placeholder: "C0123456789" })}
      {p === "webhook" && text("endpoint", "Webhook address", { placeholder: "https://automation.example.com/webhook/123" })}
    </Dialog>
  );
}

// The NAS's share and folder, and the account the server signs in with. Its PDF and EPUB files show on the tablet
// under Import files; nothing is written to the NAS.
function NasFields({ text, saved, check, testing }) {
  const state = nasState(check);
  return (
    <>
      {text("address", "NAS address", { placeholder: "nas.example.com or 192.0.2.10", autoComplete: "off" })}
      {text("share", "Share", { placeholder: "books", autoComplete: "off" })}
      {text("path", "Folder in the share", { placeholder: "Leave empty for the whole share", autoComplete: "off" })}
      {text("username", "User name", { autoComplete: "off" })}
      {text("password", "Password", { type: "password", autoComplete: "new-password", placeholder: saved ? "Saved. Empty keeps it for this NAS, share and user." : "" })}
      <p className="muted">Its PDF and EPUB files show on the reMarkable under Import files. Nothing is written to the NAS.</p>
      {!testing && check && (
        <p className="nas-check" role="status"><StatusDot state={state} still /><strong>{check.ok ? "Works" : "Cannot connect"}</strong> {check.message}</p>
      )}
    </>
  );
}

export default function Integrations() {
  const [list, setList] = useState(null);
  const [obsidian, setObsidian] = useState(null);
  const [paprika, setPaprika] = useState(null);
  const [mods, setMods] = useState(null);
  const { state: { user } } = useAuthState();
  const admin = !!user && !!user.Roles && user.Roles[0] === "Admin";
  const [dialog, setDialog] = useState(null);
  const [ready, setReady] = useState({});
  const location = useLocation();
  const history = useHistory();
  // each saved NAS is checked with its saved settings as the list loads (when the page opens and after a save), so
  // its dot says how it is doing without a press on Test connection
  const [checking, setChecking] = useState({});
  const checkNas = useCallback((id) => {
    const put = (check) => setList((l) => l && l.map((x) => (x.ID === id ? { ...x, Check: check } : x)));
    setChecking((c) => ({ ...c, [id]: true }));
    apiService.smbCheck(id).then(put).catch((e) => put({ ok: false, message: reason(e) }))
      .finally(() => setChecking((c) => { const n = { ...c }; delete n[id]; return n; }));
  }, []);
  const load = useCallback(() => {
    apiService.listintegration().then((l) => {
      setList(l || []);
      (l || []).filter((i) => i.Provider === "smb").forEach((i) => checkNas(i.ID));
    }).catch((e) => toast.error(`Could not load the integrations: ${reason(e)}`));
  }, [checkNas]);
  useEffect(load, [load]);
  const loadObsidian = useCallback(() => {
    apiService.obsidian().then(setObsidian).catch(() => setObsidian(null));
  }, []);
  useEffect(loadObsidian, [loadObsidian]);
  useEffect(() => {
    apiService.paprika().then(setPaprika).catch(() => setPaprika(null));
  }, []);
  useEffect(() => {
    if (admin) apiService.mods().then(setMods).catch(() => setMods(null));
  }, [admin]);
  // the tablets' install rows that wait for an update, by integration: a quiet dot on its entry (an admin's only)
  const [waiting, setWaiting] = useState({});
  useEffect(() => {
    apiService.listTabletLinks()
      .then((r) => {
        const count = (field) => r.links.filter((l) => l.linked && !l.unpaired && ["update", "changed"].includes(l.pieces?.[field]?.state)).length;
        setWaiting({ obsidian: count("obsidian"), paprika: count("paprika") });
      })
      .catch(() => setWaiting({}));
  }, []);
  useEffect(() => {
    apiService.oauthProviders().then((r) => setReady(r.providers || {})).catch(() => setReady({}));
  }, []);
  // back from a provider's sign-in
  useEffect(() => {
    const q = new URLSearchParams(location.search);
    if (q.get("connected")) toast.success(`Connected "${q.get("connected")}"`);
    if (q.get("oauth_error")) toast.error(`Could not connect: ${q.get("oauth_error")}`);
    if (q.get("connected") || q.get("oauth_error")) history.replace("/integrations");
  }, [location.search, history]);

  const remove = async (i) => {
    if (!await confirm({ title: `Remove "${i.Name}"?`, text: "It disappears from the tablet. Files at the other end are not touched.", action: "Remove", danger: true })) return;
    apiService.deleteintegration(i.ID)
      .then(() => toast.success(`Removed "${i.Name}"`))
      .catch((e) => toast.error(`Could not remove "${i.Name}": ${reason(e)}`))
      .finally(load);
  };

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Integrations</h1>
          <p>Storage, messaging and calendars for your tablet, and Obsidian and Paprika.</p>
        </div>
        <div className="actions">
          <button className="btn primary" onClick={() => setDialog({})}><Icon name="plus" />Add integration</button>
        </div>
      </div>
      {list && list.length === 0 && !obsidian?.connected && !paprika?.connected && !mods?.added && (
        <div className="empty"><strong>No integrations yet</strong>Add one and it shows up in the tablet's menu.</div>
      )}
      {list && (list.length > 0 || obsidian?.connected || paprika?.connected || mods?.added) && (
        <table className="ruled">
          <thead><tr><th>Name</th><th>Kind</th><th /></tr></thead>
          <tbody>
            {obsidian?.connected && (
              <IntegrationRow to="/integrations/obsidian" icon="folder" name="Obsidian" kind={`Obsidian vault (${obsidian.vault?.database})`}
                state={obsidianState(obsidian)} updates={waiting.obsidian} onOpen={() => history.push("/integrations/obsidian")} />
            )}
            {paprika?.connected && (
              <IntegrationRow className="pk-open" to="/integrations/paprika" icon="plug" name="Paprika" kind={`Paprika pantry and groceries (${paprika.email})`}
                state={paprikaState(paprika)} updates={waiting.paprika} onOpen={() => history.push("/integrations/paprika")} />
            )}
            {mods?.added && (
              <IntegrationRow className="mods-open" to="/integrations/mods" icon="folder" name="Package manager" kind="Vellum's mods for the linked tablets"
                state={modsState(mods)} updates={mods.tablets.reduce((n, t) => n + t.upgrades, 0)} onOpen={() => history.push("/integrations/mods")} />
            )}
            {list.filter((i) => i.Provider !== "obsidianfiles").map((i) => (
              // opens like the rows above: a click on the row, or its name for the keyboard; Remove is inside
              <tr key={i.ID} className="ob-open" onClick={() => setDialog({ integration: i })}>
                <td><button type="button" className="name-cell" onClick={(e) => { e.stopPropagation(); setDialog({ integration: i }); }}><StatusDot state={i.Provider === "smb" ? nasState(i.Check, checking[i.ID]) : cloud.includes(i.Provider) && !i.Connected ? { mood: "off", title: "Not connected" } : { mood: "ok", title: "On" }} /><Icon name="plug" /><span>{i.Name}</span></button></td>
                <td className="num">{providers[i.Provider] || i.Provider}{i.Provider === "smb" && `, ${nasState(i.Check, checking[i.ID]).word}`}
                  {i.Provider === "smb" && !checking[i.ID] && i.Check && !i.Check.ok && <span className="muted nas-reason">: {i.Check.message}</span>}</td>
                <td className="row-actions"><Icon name="right" /></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {dialog && <IntegrationDialog admin={admin} taken={{ obsidian: !!obsidian?.connected, paprika: !!paprika?.connected, mods: !!mods?.added }} integration={dialog.integration} ready={ready} onClose={() => setDialog(null)} onRemove={() => { const i = dialog.integration; setDialog(null); remove(i); }} onSaved={() => { setDialog(null); load(); }} />}
    </div>
  );
}
