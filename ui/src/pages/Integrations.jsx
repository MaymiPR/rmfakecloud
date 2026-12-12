import { useCallback, useEffect, useState } from "react";
import { useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";

const providers = {
  webdav: "WebDAV",
  ftp: "FTP",
  dropbox: "Dropbox",
  google: "Google Drive",
  onedrive: "OneDrive",
  localfs: "Folder on the server",
  slack: "Slack",
  webhook: "Messaging webhook",
  ics: "Calendar (ICS)",
};

// connected by signing in at the provider, not with fields
const cloud = ["dropbox", "google", "onedrive"];
const cloudEnv = {
  dropbox: ["RM_DROPBOX_APP_KEY", "RM_DROPBOX_APP_SECRET"],
  google: ["RM_GOOGLE_CLIENT_ID", "RM_GOOGLE_CLIENT_SECRET"],
  onedrive: ["RM_ONEDRIVE_CLIENT_ID", "RM_ONEDRIVE_CLIENT_SECRET"],
};
const callbackAddress = () => `${window.location.origin}/ui/api/integrations/oauth/callback`;

function IntegrationDialog({ integration, ready, onClose, onSaved }) {
  const editing = !!integration;
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState(() => ({
    name: integration?.Name || "",
    provider: integration?.Provider || "webdav",
    username: integration?.Username || "",
    password: integration?.Password || "",
    address: integration?.Address || "",
    activetransfers: !!integration?.ActiveTransfers,
    insecure: !!integration?.Insecure,
    accesstoken: integration?.Accesstoken || "",
    path: integration?.Path || "",
    endpoint: integration?.Endpoint || "",
    channel: integration?.Channel || "",
  }));
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.type === "checkbox" ? e.target.checked : e.target.value });
  const text = (name, label, extra = {}) => (
    <label className="field">
      <span>{label}</span>
      <input type="text" name={name} value={form[name]} onChange={set} {...extra} />
    </label>
  );
  const save = async () => {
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
  const onSubmit = isCloud && !editing ? connect : save;
  return (
    <Dialog title={editing ? `Edit "${integration.Name}"` : "Add an integration"} onClose={onClose} onSubmit={onSubmit}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        {isCloud && editing && <button type="button" className="btn" onClick={connect} disabled={busy || !ready[p]}>Connect again</button>}
        {isCloud && !editing
          ? <button type="submit" className="btn primary" disabled={busy || !ready[p]}>Connect {providers[p]}</button>
          : <button type="submit" className="btn primary">{editing ? "Save changes" : "Add integration"}</button>}
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      {text("name", "Name", { autoFocus: !editing })}
      <label className="field">
        <span>Kind</span>
        <select name="provider" value={p} onChange={set} disabled={editing && isCloud}>
          {Object.entries(providers).map(([id, label]) => (<option key={id} value={id}>{label}</option>))}
        </select>
      </label>
      {p === "ics" && text("address", "Calendar address", { placeholder: "https://example.com/calendar.ics" })}
      {(p === "webdav" || p === "ftp") && text("address", "Server address", { placeholder: p === "ftp" ? "ftp.example.com:21" : "https://example.com/dav" })}
      {(p === "webdav" || p === "ftp") && text("username", "User name", { autoComplete: "off" })}
      {(p === "webdav" || p === "ftp") && text("password", "Password", { type: "password", autoComplete: "new-password" })}
      {p === "ftp" && (
        <label className="check"><input type="checkbox" name="activetransfers" checked={form.activetransfers} onChange={set} />Use active transfers</label>
      )}
      {(p === "ics" || p === "webdav" || p === "ftp") && (
        <label className="check"><input type="checkbox" name="insecure" checked={form.insecure} onChange={set} />Accept an invalid TLS certificate</label>
      )}
      {p === "localfs" && text("path", "Folder path on the server", { placeholder: "/data/library" })}
      {isCloud && editing && (
        <p className="muted">{integration.Connected ? `Connected. ${providers[p]} files show on the tablet under this name.` : "Not connected: choose Connect again."}</p>
      )}
      {isCloud && !editing && ready[p] && (
        <p className="muted">You sign in at {providers[p]} and allow access; then {providers[p]} sends you back here.</p>
      )}
      {isCloud && !ready[p] && (
        <div className="notice" role="note">
          <p>To connect {providers[p]}, an administrator registers an app with {providers[p]} and sets <code>{cloudEnv[p][0]}</code> and <code>{cloudEnv[p][1]}</code> on the server. The app's redirect address is:</p>
          <pre className="log" style={{ minHeight: 0 }}>{callbackAddress()}</pre>
        </div>
      )}
      {p === "slack" && text("accesstoken", "Bot token", { type: "password", autoComplete: "off", placeholder: "xoxb-..." })}
      {p === "slack" && text("channel", "Channel ID", { placeholder: "C0123456789" })}
      {p === "webhook" && text("endpoint", "Webhook address", { placeholder: "https://automation.example.com/webhook/123" })}
    </Dialog>
  );
}

export default function Integrations() {
  const [list, setList] = useState(null);
  const [dialog, setDialog] = useState(null);
  const [ready, setReady] = useState({});
  const location = useLocation();
  const history = useHistory();
  const load = useCallback(() => {
    apiService.listintegration().then((l) => setList(l || [])).catch((e) => toast.error(`Could not load the integrations: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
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
          <p>Storage your tablet can browse and save to (WebDAV, FTP, Dropbox, Google Drive, OneDrive), Slack and webhooks it can send a page to, and calendars it shows.</p>
        </div>
        <div className="actions">
          <button className="btn primary" onClick={() => setDialog({})}><Icon name="plus" />Add integration</button>
        </div>
      </div>
      {list && list.length === 0 && (
        <div className="empty"><strong>No integrations yet</strong>Add one and it shows up in the tablet's menu.</div>
      )}
      {list && list.length > 0 && (
        <table className="ruled">
          <thead><tr><th>Name</th><th>Kind</th><th /></tr></thead>
          <tbody>
            {list.map((i) => (
              <tr key={i.ID}>
                <td><span className="name-cell"><Icon name="plug" /><span>{i.Name}</span></span></td>
                <td className="num">{providers[i.Provider] || i.Provider}{cloud.includes(i.Provider) && !i.Connected ? " (not connected)" : ""}</td>
                <td className="row-actions">
                  <button className="btn small" onClick={() => setDialog({ integration: i })}>Edit</button>
                  <button className="btn small danger" onClick={() => remove(i)}>Remove</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {dialog && <IntegrationDialog integration={dialog.integration} ready={ready} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); load(); }} />}
    </div>
  );
}
