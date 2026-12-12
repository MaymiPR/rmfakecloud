import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";

const providers = {
  localfs: "Folder on the server",
  webdav: "WebDAV",
  ftp: "FTP",
  dropbox: "Dropbox",
  webhook: "Messaging webhook",
  ics: "Calendar (ICS)",
};

function IntegrationDialog({ integration, onClose, onSaved }) {
  const editing = !!integration;
  const [error, setError] = useState("");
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
  return (
    <Dialog title={editing ? `Edit "${integration.Name}"` : "Add an integration"} onClose={onClose} onSubmit={save}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn primary">{editing ? "Save changes" : "Add integration"}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      {text("name", "Name", { autoFocus: !editing })}
      <label className="field">
        <span>Kind</span>
        <select name="provider" value={p} onChange={set}>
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
      {p === "dropbox" && text("accesstoken", "Access token")}
      {p === "webhook" && text("endpoint", "Webhook address", { placeholder: "https://automation.example.com/webhook/123" })}
    </Dialog>
  );
}

export default function Integrations() {
  const [list, setList] = useState(null);
  const [dialog, setDialog] = useState(null);
  const load = useCallback(() => {
    apiService.listintegration().then((l) => setList(l || [])).catch((e) => toast.error(`Could not load the integrations: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);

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
          <p>Other storage your tablet can browse and save to, such as a WebDAV server or a folder on this server.</p>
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
                <td className="num">{providers[i.Provider] || i.Provider}</td>
                <td className="row-actions">
                  <button className="btn small" onClick={() => setDialog({ integration: i })}>Edit</button>
                  <button className="btn small danger" onClick={() => remove(i)}>Remove</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {dialog && <IntegrationDialog integration={dialog.integration} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); load(); }} />}
    </div>
  );
}
