import { useEffect, useRef, useState } from "react";
import apiService from "../services/api.service";
import constants from "../common/constants";
import { Dialog, confirm } from "./Dialog";
import { NameDialog } from "../pages/documents/dialogs";
import { tabletWork } from "./tabletBusy";
import { toast, reason } from "./toast";
import Icon from "./Icon";

const HOME = "/home/root";
const join = (folder, name) => (folder === "/" ? `/${name}` : `${folder}/${name}`);
const parent = (path) => path.slice(0, path.lastIndexOf("/")) || "/";
const size = (n) => (n >= 1 << 20 ? `${(n / (1 << 20)).toFixed(1)} MB` : n >= 1024 ? `${Math.round(n / 1024)} KB` : `${n} bytes`);
// when a file last changed, from its seconds; none for an unknown time
const changedAt = (t) => (t > 0 ? new Date(t * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : "");
// only what is under /home/root is changed, and the dispatcher keeps the link's own files out of reach
const writable = (folder) => folder === HOME || folder.startsWith(`${HOME}/`);

// The tablet's files: any folder listed and any file downloaded; under /home/root, files uploaded, folders made,
// and files or empty folders renamed or deleted.
export default function TabletFiles({ device, name, onClose }) {
  const [folder, setFolder] = useState(HOME);
  const [items, setItems] = useState(null);
  const [error, setError] = useState(null);
  const [working, setWorking] = useState(false);
  const [asking, setAsking] = useState(null);
  const upload = useRef(null);

  const load = (path = folder) => {
    setItems(null);
    setError(null);
    apiService.tabletFiles(device, path)
      .then((r) => { setFolder(path); setItems(r.items); })
      .catch((e) => { setError(reason(e)); setItems([]); });
  };
  useEffect(() => { load(HOME); }, [device]); // eslint-disable-line react-hooks/exhaustive-deps

  const change = (promise, done) => {
    setWorking(true);
    return tabletWork(promise)
      .then(() => { toast.success(done); load(); })
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(false));
  };
  const sendFile = async (file) => {
    if (!file) return;
    const taken = (items || []).some((i) => i.name === file.name);
    if (taken && !await confirm({ title: `Replace ${file.name}?`, text: `${name} has a file of that name here. It is replaced and cannot be got back.`, action: "Replace", danger: true })) return;
    toast.info(`Uploading ${file.name}`);
    change(apiService.uploadTabletFile(device, join(folder, file.name), file, taken), `${file.name} is on ${name}`);
  };
  const remove = async (item) => {
    const what = item.kind === "folder" ? "folder" : "file";
    if (!await confirm({ title: `Delete ${item.name}?`, text: `Deletes the ${what} on ${name}. It cannot be undone.${item.kind === "folder" ? " Only an empty folder is deleted." : ""}`, action: "Delete", danger: true })) return;
    change(apiService.changeTabletFiles(device, "delete", { path: join(folder, item.name) }), `${item.name} deleted`);
  };
  const canChange = writable(folder) && !working;
  const crumbs = folder === "/" ? [""] : folder.split("/");

  const downloadUrl = (item) => `${constants.ROOT_URL}/tablets/${encodeURIComponent(device)}/files/download?path=${encodeURIComponent(join(folder, item.name))}`;
  return (
    <>
      <Dialog title="Files" onClose={onClose}
        footer={<button type="button" className="btn" onClick={onClose}>Close</button>}>
        <div className="file-bar">
          <button type="button" className="btn small quiet icon" aria-label="Up" title="Up" disabled={folder === "/" || working} onClick={() => load(parent(folder))}><Icon name="up" /></button>
          <nav className="file-path" aria-label="Folder">
            {crumbs.map((c, i) => {
              const path = crumbs.slice(0, i + 1).join("/") || "/";
              return (
                <span key={path} className="file-crumb">
                  {i > 1 && <i aria-hidden="true">/</i>}
                  <button type="button" className="btn quiet small" aria-current={path === folder ? "location" : undefined} onClick={() => load(path)}>{c || "/"}</button>
                </span>
              );
            })}
          </nav>
          {folder !== HOME && <button type="button" className="btn small quiet" disabled={working} onClick={() => load(HOME)}>Home</button>}
        </div>
        <div className="file-tools">
          <button type="button" className="btn small" disabled={!canChange} onClick={() => setAsking({ kind: "folder" })}><Icon name="plus" />New folder</button>
          <button type="button" className="btn small" disabled={!canChange} onClick={() => upload.current.click()}><Icon name="upload" />Upload</button>
          <input ref={upload} type="file" hidden aria-label="File to upload" onChange={(e) => { sendFile(e.target.files[0]); e.target.value = ""; }} />
        </div>
        {!writable(folder) && <p className="sheet-text">Read only here. Only what is under {HOME} changes.</p>}
        {error && <p className="sheet-text">{error}</p>}
        {!items && <p className="sheet-text">Reading the folder…</p>}
        {items && (
          <ul className="backup-list file-list">
            {items.length === 0 && !error && <li><span><small>This folder is empty.</small></span></li>}
            {items.map((item) => (
              <li key={item.name}>
                <Icon name={item.kind === "folder" ? "folder" : "doc"} />
                {item.kind === "folder"
                  ? <button type="button" className="file-name" onClick={() => load(join(folder, item.name))}><strong>{item.name}/</strong></button>
                  : <span><strong>{item.name}</strong><small>{[item.kind === "file" ? size(item.size) : item.kind, changedAt(item.modified)].filter(Boolean).join(", ")}</small></span>}
                {item.kind === "file" && item.holds === "kept" && <small className="file-kept">Kept back</small>}
                {item.kind === "file" && item.holds !== "kept" && (
                  <a className="btn quiet small" download={item.name} href={downloadUrl(item)}
                    onClick={async (e) => {
                      if (item.holds !== "token") return;
                      e.preventDefault();
                      if (!await confirm({ title: `Download ${item.name}?`, text: "It holds a cloud token. Anyone with this file can sync as this tablet until you pair it again.", action: "Download" })) return;
                      const a = document.createElement("a");
                      a.href = `${downloadUrl(item)}&confirmed=token`;
                      a.download = item.name;
                      a.click();
                    }}>Download</a>
                )}
                {writable(folder) && (
                  <>
                    <button type="button" className="btn quiet small" disabled={working} onClick={() => setAsking({ kind: "rename", item })}>Rename</button>
                    <button type="button" className="btn quiet small" disabled={working} onClick={() => remove(item)}>Delete</button>
                  </>
                )}
              </li>
            ))}
          </ul>
        )}
      </Dialog>
      {asking?.kind === "folder" && (
        <NameDialog title="New folder" label="Name" action="Make folder" onClose={() => setAsking(null)}
          onSave={(n) => { setAsking(null); change(apiService.changeTabletFiles(device, "folder", { path: join(folder, n) }), `${n} made`); }} />
      )}
      {asking?.kind === "rename" && (
        <NameDialog title={`Rename ${asking.item.name}`} label="Name" action="Rename" initial={asking.item.name} onClose={() => setAsking(null)}
          onSave={(n) => { const it = asking.item; setAsking(null); if (n !== it.name) change(apiService.changeTabletFiles(device, "rename", { from: join(folder, it.name), to: join(folder, n) }), `Renamed to ${n}`); }} />
      )}
    </>
  );
}
