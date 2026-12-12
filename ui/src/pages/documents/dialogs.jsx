import { useEffect, useState } from "react";
import apiService from "../../services/api.service";
import { Dialog } from "../../ui/Dialog";
import Icon from "../../ui/Icon";
import { reason } from "../../ui/toast";

const Cancel = ({ onClose }) => <button type="button" className="btn" onClick={onClose}>Cancel</button>;

// `allowEmpty` lets an empty name through, for names that have a fallback.
export function NameDialog({ title, label, action, initial = "", hint, allowEmpty, onClose, onSave }) {
  const [name, setName] = useState(initial);
  const ok = allowEmpty || name.trim() !== "";
  return (
    <Dialog title={title} onClose={onClose} onSubmit={() => ok && onSave(name.trim())}
      footer={<><Cancel onClose={onClose} /><button type="submit" className="btn primary" disabled={!ok}>{action}</button></>}>
      <label className="field">
        <span>{label}</span>
        <input type="text" value={name} autoFocus onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} />
        {hint && <small>{hint}</small>}
      </label>
    </Dialog>
  );
}

// every folder with its depth, leaving out the items being moved and what is inside them
const folders = (entries, excluded, depth = 0) =>
  (entries || []).filter((e) => e.isFolder && !excluded.includes(e.id)).flatMap((e) => [
    { id: e.id, name: e.name, depth },
    ...folders(e.children, excluded, depth + 1),
  ]);

export function MoveDialog({ items, tree, onClose, onMove }) {
  const [target, setTarget] = useState("");
  const options = folders(tree, items.map((i) => i.id));
  const what = items.length === 1 ? `"${items[0].name}"` : `${items.length} items`;
  return (
    <Dialog title={`Move ${what} to`} onClose={onClose} onSubmit={() => onMove(target)}
      footer={<><Cancel onClose={onClose} /><button type="submit" className="btn primary">Move here</button></>}>
      <div className="folder-pick" role="radiogroup" aria-label="Folder">
        <label>
          <input type="radio" name="target" checked={target === ""} onChange={() => setTarget("")} />
          <Icon name="files" /> My files
        </label>
        {options.map((f) => (
          <label key={f.id} style={{ paddingLeft: `${1.75 + f.depth * 1.25}rem` }}>
            <input type="radio" name="target" checked={target === f.id} onChange={() => setTarget(f.id)} />
            <Icon name="folder" /> {f.name}
          </label>
        ))}
      </div>
    </Dialog>
  );
}

export function ShareDialog({ items, onClose, onShare }) {
  const [users, setUsers] = useState(null);
  const [error, setError] = useState("");
  const [to, setTo] = useState("");
  useEffect(() => {
    apiService.shareTargets().then((u) => { setUsers(u); setTo(u[0] || ""); }).catch((e) => setError(reason(e)));
  }, []);
  const what = items.length === 1 ? `"${items[0].name}"` : `${items.length} documents`;
  return (
    <Dialog title={`Share a copy of ${what}`} onClose={onClose} onSubmit={() => to && onShare(to)}
      footer={<><Cancel onClose={onClose} /><button type="submit" className="btn primary" disabled={!to}>Share a copy</button></>}>
      {error && <div className="notice error">{error}</div>}
      {users && users.length === 0 && (
        <p className="sheet-text">There is nobody else on this server yet. An admin can add people under Users and server.</p>
      )}
      {users && users.length > 0 && (
        <>
          <label className="field">
            <span>With</span>
            <select value={to} onChange={(e) => setTo(e.target.value)}>
              {users.map((u) => (<option key={u} value={u}>{u}</option>))}
            </select>
          </label>
          <p className="sheet-text">They get their own copy on their tablet. Later changes stay with whoever makes them.</p>
        </>
      )}
    </Dialog>
  );
}

// Asks which kind of file to save. One press picks the format and starts the download.
export function DownloadDialog({ items, onClose, onPick }) {
  const docs = items.filter((i) => !i.isFolder);
  const what = docs.length === 1 ? `"${docs[0].name}"` : `${docs.length} documents`;
  return (
    <Dialog title={`Download ${what} as`} onClose={onClose} footer={<Cancel onClose={onClose} />}>
      <div className="choices">
        <button type="button" autoFocus onClick={() => onPick("pdf")}>
          <strong>PDF</strong>
          <span>With your notes drawn in. Opens anywhere.</span>
        </button>
        <button type="button" onClick={() => onPick("rmdoc")}>
          <strong>reMarkable file</strong>
          <span>The original with editable notes, to put back on a tablet (.rmdoc).</span>
        </button>
      </div>
    </Dialog>
  );
}
