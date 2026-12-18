import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useHistory, useLocation, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import Tip from "../ui/Tip";
import Icon from "../ui/Icon";
import Menu from "../ui/Menu";
import { confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate, size } from "../ui/time";
import Reader from "./documents/Reader";
import HeldLibrary from "./documents/HeldLibrary";
import { DownloadDialog, MoveDialog, NameDialog, ShareDialog } from "./documents/dialogs";
import { guardTouch, pressRow } from "./documents/drag";

const ACCEPT = ".pdf,.epub,.zip,.rmdoc";
const iconOf = (e) => (e.isFolder ? "folder" : e.type === "notebook" ? "notebook" : e.type === "epub" ? "book" : "doc");
const kindOf = (e) => (e.isFolder ? "Folder" : e.type === "notebook" ? "Notebook" : (e.type || "document").toUpperCase());

// id -> { entry, parent } for the whole tree
function indexTree(entries, parent, into) {
  for (const e of entries || []) {
    into.set(e.id, { entry: e, parent });
    if (e.isFolder) indexTree(e.children, e, into);
  }
  return into;
}

const everything = (entries) => (entries || []).flatMap((e) => [e, ...everything(e.children)]);
// a folder's size is what is in it, at any depth
const sizeOf = (e) => (e.isFolder ? (e.children || []).reduce((n, c) => n + sizeOf(c), 0) : e.size || 0);
// the files in a folder, at any depth
const filesIn = (e) => (e.children || []).reduce((n, c) => n + (c.isFolder ? filesIn(c) : 1), 0);
// a folder's count of files, "Empty" without any; a document has none of its own
const filesText = (e) => {
  if (!e.isFolder) return "";
  const n = filesIn(e);
  return n === 0 ? "Empty" : `${n} ${n === 1 ? "file" : "files"}`;
};

const sorters = {
  name: (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }),
  files: (a, b) => (a.isFolder ? filesIn(a) : 0) - (b.isFolder ? filesIn(b) : 0),
  size: (a, b) => sizeOf(a) - sizeOf(b),
  modified: (a, b) => new Date(a.lastModified || 0) - new Date(b.lastModified || 0),
};

function saveBlob(blob, filename) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

const formats = {
  pdf: { type: undefined, ext: "pdf" },
  rmdoc: { type: "rmdoc", ext: "rmdoc" },
};

// Downloads documents one after the other in the chosen format. Folders are left out.
async function downloadAll(items, format) {
  const { type, ext } = formats[format];
  const docs = items.filter((i) => !i.isFolder);
  if (docs.length < items.length) toast.info("Folders are not downloaded, only documents.");
  for (const d of docs) {
    try {
      saveBlob(await apiService.download(d.id, type), `${d.name}.${ext}`);
      // browsers drop downloads that start in the same instant
      if (docs.length > 1) await new Promise((r) => setTimeout(r, 400));
    } catch (e) {
      toast.error(`Could not download "${d.name}": ${reason(e)}`);
    }
  }
}

async function uploadAll(files, folderId) {
  const allowed = files.filter((f) => /\.(pdf|epub|zip|rmdoc)$/i.test(f.name));
  if (allowed.length < files.length) toast.error("Only PDF, EPUB and reMarkable files can be uploaded.");
  let done = 0;
  for (const f of allowed) {
    try {
      await apiService.upload(folderId, [f]);
      done++;
    } catch (e) {
      if (e.status === 409 && e.docId) {
        const replace = await confirm({
          title: `Replace "${f.name}"?`,
          text: "This document is already in the cloud. The file is uploaded first; then the one in the cloud, with what was written on it since, goes to the trash, where it can be put back.",
          action: "Replace",
          danger: true,
        });
        if (!replace) continue;
        // the old one stays untouched until the new one is in
        try {
          await apiService.upload(folderId, [f], true);
        } catch (e2) {
          toast.error(`Could not upload "${f.name}", the one in the cloud is unchanged: ${reason(e2)}`);
          continue;
        }
        done++;
        await apiService.moveDocument(e.docId, "trash")
          .catch((e3) => toast.error(`Uploaded "${f.name}", but could not move the old one to the trash: ${reason(e3)}`));
      } else {
        toast.error(`Could not upload "${f.name}": ${reason(e)}`);
      }
    }
  }
  return done;
}

export default function Documents() {
  const { itemId } = useParams();
  const history = useHistory();
  const inTrash = useLocation().pathname.startsWith("/trash");
  const [tree, setTree] = useState(null);
  const [version, setVersion] = useState(0);
  const [failed, setFailed] = useState("");
  const [picked, setPicked] = useState([]);
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState({ by: "name", down: false });
  const [dialog, setDialog] = useState(null);
  const [busy, setBusy] = useState("");
  const [dragging, setDragging] = useState(false);
  const fileInput = useRef(null);
  const dragDepth = useRef(0);
  const [dropOn, setDropOn] = useState(null);
  // rows being moved by dragging: how many, and the folder under the pointer
  const [moving, setMoving] = useState(null);
  const table = useRef(null);
  useEffect(() => (table.current ? guardTouch(table.current) : undefined), [tree]);

  const load = useCallback(() => {
    apiService.listDocument()
      .then((t) => { setTree(t); setFailed(""); setVersion((v) => v + 1); })
      .catch((e) => setFailed(reason(e)));
  }, []);
  useEffect(load, [load]);
  // the tablet synced, or something changed in another tab: show it without a manual refresh
  useLiveReload(load);
  useEffect(() => { setPicked([]); setQuery(""); }, [itemId, inTrash]);
  // pages whose text holds what is searched for (typed text; handwriting when the server reads it)
  const [hits, setHits] = useState(null);
  useEffect(() => {
    const q = query.trim();
    if (inTrash || q.length < 2) { setHits(null); return undefined; }
    const t = setTimeout(() => apiService.searchText(q).then(setHits).catch(() => setHits(null)), 300);
    return () => clearTimeout(t);
  }, [query, inTrash, version]);
  const startPage = Number(new URLSearchParams(useLocation().search).get("page")) || 1;

  const index = useMemo(() => indexTree(tree?.Entries, null, new Map()), [tree]);
  const here = itemId ? index.get(itemId) : null;
  const folder = here && here.entry.isFolder ? here.entry : null;
  const folderId = folder ? folder.id : "root";

  // files dragged anywhere onto the page are uploaded into the folder that is open
  useEffect(() => {
    if (inTrash || (here && !here.entry.isFolder)) return;
    const hasFiles = (e) => Array.from(e.dataTransfer?.types || []).includes("Files");
    const enter = (e) => { if (hasFiles(e)) { dragDepth.current++; setDragging(true); e.preventDefault(); } };
    const over = (e) => { if (hasFiles(e)) e.preventDefault(); };
    const leave = () => { dragDepth.current = Math.max(0, dragDepth.current - 1); if (!dragDepth.current) setDragging(false); };
    const drop = (e) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      dragDepth.current = 0;
      setDragging(false);
      upload(Array.from(e.dataTransfer.files));
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  });

  const upload = async (files, into = folderId, intoName) => {
    if (!files.length) return;
    setBusy(`Uploading ${files.length === 1 ? `"${files[0].name}"` : `${files.length} files`}${intoName ? ` to "${intoName}"` : ""}`);
    const done = await uploadAll(files, into);
    setBusy("");
    if (done) toast.success(`Uploaded ${done === 1 ? "1 document" : `${done} documents`}${intoName ? ` to "${intoName}"` : ""}`);
    load();
  };

  // runs `action` on each item and says what happened once
  const each = async (items, action, done, failedText) => {
    let ok = 0;
    for (const it of items) {
      try {
        await action(it);
        ok++;
      } catch (e) {
        toast.error(`${failedText} "${it.name}": ${reason(e)}`);
      }
    }
    if (ok) toast.success(typeof done === "function" ? done(ok) : ok === 1 && items.length === 1 ? `${done} "${items[0].name}"` : `${done} ${ok} items`);
    setPicked([]);
    setDialog(null);
    load();
    return ok;
  };

  const act = {
    rename: (it) => setDialog({ kind: "rename", items: [it] }),
    download: (items) => setDialog({ kind: "download", items }),
    emptyTrash: async () => {
      const all = tree.Trash || [];
      const yes = await confirm({ title: "Empty the trash?", text: `${all.length === 1 ? "1 item is" : `${all.length} items are`} deleted forever. This can not be undone.`, action: "Empty trash", danger: true });
      if (!yes) return 0;
      // one request: the server removes everything in the trash, folders with what is in them, in one change
      return apiService.emptyTrash()
        .then((r) => toast.success(r.removed === 1 ? "Emptied the trash: 1 item deleted" : `Emptied the trash: ${r.removed} items deleted`))
        .catch((e) => toast.error(`Could not empty the trash: ${reason(e)}`))
        .finally(() => { setPicked([]); setDialog(null); load(); });
    },
    move: (items) => setDialog({ kind: "move", items }),
    share: (items) => setDialog({ kind: "share", items }),
    archive: async (items) => {
      const what = items.length === 1 ? `"${items[0].name}"` : `${items.length} documents`;
      const yes = await confirm({ title: `Archive ${what}?`, text: "It leaves the tablet and stays on this server. You can restore it from Archive at any time.", action: "Archive" });
      if (yes) return each(items, (it) => apiService.archiveDocument(it.id), "Archived", "Could not archive");
    },
    trash: (items) => each(items, (it) => apiService.moveDocument(it.id, "trash"), "Moved to trash:", "Could not move to trash"),
    putBack: (items) => each(items, (it) => apiService.moveDocument(it.id, ""), "Put back", "Could not put back"),
    erase: async (items) => {
      const what = items.length === 1 ? `"${items[0].name}"` : `${items.length} items`;
      const yes = await confirm({ title: `Delete ${what} forever?`, text: "This can not be undone.", action: "Delete forever", danger: true });
      if (yes) return each(items, (it) => apiService.deleteDocument(it.id), "Deleted", "Could not delete");
    },
  };

  if (failed && !tree) {
    return (
      <div className="page">
        <div className="notice error">Could not load your documents: {failed}</div>
        <button className="btn" onClick={load}>Try again</button>
      </div>
    );
  }
  if (!tree) return <div className="page"><span className="spinner" aria-label="Loading" /></div>;

  if (itemId && !here) {
    return (
      <div className="page narrow">
        <h1>This document is not here any more</h1>
        <p className="muted" style={{ margin: "0.5rem 0 1rem" }}>It may have been deleted, archived or moved to the trash.</p>
        <Link className="btn primary" to="/documents">Go to My files</Link>
      </div>
    );
  }

  const parentPath = (entry) => {
    const p = index.get(entry.id)?.parent;
    return p ? `/documents/${p.id}` : "/documents";
  };

  const dialogs = dialog && (
    <>
      {dialog.kind === "rename" && (
        <NameDialog title="Rename" label="Name" action="Rename" initial={dialog.items[0].name} onClose={() => setDialog(null)}
          onSave={(name) => each(dialog.items, (it) => apiService.renameDocument(it.id, name), () => `Renamed to "${name}"`, "Could not rename")} />
      )}
      {dialog.kind === "folder" && (
        <NameDialog title="New folder" label="Folder name" action="Create folder" onClose={() => setDialog(null)}
          onSave={(name) => apiService.createFolder({ name, parentId: folderId })
            .then(() => toast.success(`Created folder "${name}"`))
            .catch((e) => toast.error(`Could not create the folder: ${reason(e)}`))
            .finally(() => { setDialog(null); load(); })} />
      )}
      {dialog.kind === "move" && (
        <MoveDialog items={dialog.items} tree={tree.Entries} onClose={() => setDialog(null)}
          onMove={(target) => each(dialog.items, (it) => apiService.moveDocument(it.id, target), "Moved", "Could not move")
            .then(() => { if (here && !here.entry.isFolder) history.replace(`/documents/${here.entry.id}`); })} />
      )}
      {dialog.kind === "download" && (
        <DownloadDialog items={dialog.items} onClose={() => setDialog(null)}
          onPick={(format) => { setDialog(null); downloadAll(dialog.items, format); }} />
      )}
      {dialog.kind === "share" && (
        <ShareDialog items={dialog.items} onClose={() => setDialog(null)}
          onShare={(to) => each(dialog.items, (it) => apiService.shareDocument(it.id, to), `Shared with ${to}:`, "Could not share")} />
      )}
    </>
  );

  // ---------------------------------------------------------------- one document
  if (here && !here.entry.isFolder) {
    const doc = here.entry;
    const leave = (run) => async () => { if (await run([doc])) history.push(parentPath(doc)); };
    return (
      <>
        <Reader doc={doc} version={version} startPage={startPage} backTo={parentPath(doc)} actions={[
          { label: "Rename", onClick: () => act.rename(doc) },
          { label: "Move", onClick: () => act.move([doc]) },
          { label: "Share a copy", onClick: () => act.share([doc]) },
          { label: "Archive", onClick: leave(act.archive) },
          "-",
          { label: "Move to trash", danger: true, onClick: leave(act.trash) },
        ]} />
        {dialogs}
      </>
    );
  }

  // ---------------------------------------------------------------- a folder, the trash, or search results
  const searching = query.trim() !== "";
  const source = inTrash ? tree.Trash : searching ? everything(tree.Entries) : folder ? folder.children : tree.Entries;
  const needle = query.trim().toLowerCase();
  const rows = (source || [])
    .filter((e) => !searching || e.name.toLowerCase().includes(needle))
    .sort((a, b) => (b.isFolder ? 1 : 0) - (a.isFolder ? 1 : 0) || sorters[sort.by](a, b) * (sort.down ? -1 : 1));
  const pickedItems = rows.filter((r) => picked.includes(r.id));
  const onlyDocs = pickedItems.every((r) => !r.isFolder);
  const onlyFolders = pickedItems.every((r) => r.isFolder);
  const toggle = (id) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const allPicked = rows.length > 0 && pickedItems.length === rows.length;
  const textDocs = searching ? (hits?.documents || []).filter((d) => index.get(d.id)) : [];
  // the match in a snippet, in bold
  const mark = (text) => {
    const at = text.toLowerCase().indexOf(needle);
    if (at < 0) return text;
    return <>{text.slice(0, at)}<b>{text.slice(at, at + needle.length)}</b>{text.slice(at + needle.length)}</>;
  };

  const parentOf = (id) => index.get(id)?.parent?.id || "";
  // whether the folder `id` is `ancestor` or somewhere inside it
  const isInside = (id, ancestor) => {
    for (let at = index.get(id); at; at = at.parent ? index.get(at.parent.id) : null) if (at.entry.id === ancestor) return true;
    return false;
  };
  // rows are moved by pressing and holding them (or pressing and moving, with a mouse) and letting go on a folder row
  // or a breadcrumb; ticked rows travel together
  const pressProps = (r) => (inTrash ? {} : {
    "data-row": r.id,
    onPointerDown: (e) => {
      const items = picked.includes(r.id) ? pickedItems : [r];
      pressRow(e, e.currentTarget, {
        items,
        canDrop: (id) => !items.some((i) => i.id === id || isInside(id, i.id)) && !items.every((i) => parentOf(i.id) === id),
        onLift: () => setMoving({ count: items.length, name: r.name }),
        onOver: (id) => setDropOn(id),
        onOpen: (id) => history.push(`/documents/${id}`),
        onDrop: (id) => each(items, (it) => apiService.moveDocument(it.id, id), "Moved", "Could not move"),
        onEnd: () => { setMoving(null); setDropOn(null); },
      });
    },
  });
  // `id` is a folder id, or "" for My files: a place rows can be moved to, and files dragged in from the computer
  // can be uploaded to
  const dropInto = (id, name) => {
    const files = (e) => e.dataTransfer.types.includes("Files");
    return {
      "data-drop": id,
      onDragOver: (e) => {
        if (!files(e)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
        if (dropOn !== id) setDropOn(id);
      },
      onDragLeave: () => setDropOn((d) => (d === id ? null : d)),
      onDrop: (e) => {
        if (!files(e)) return;
        // handled here: the page-wide drop (into the open folder) must not run as well
        e.preventDefault();
        e.stopPropagation();
        dragDepth.current = 0;
        setDragging(false);
        setDropOn(null);
        upload(Array.from(e.dataTransfer.files), id || "root", name);
      },
    };
  };
  const dropClass = (id) => (dropOn === id ? "drop-target" : "");

  const crumbs = [];
  for (let at = here; at; at = at.parent ? index.get(at.parent.id) : null) crumbs.unshift(at.entry);

  const head = (by, label, cls) => (
    <th className={cls} aria-sort={sort.by === by ? (sort.down ? "descending" : "ascending") : undefined}>
      <button onClick={() => setSort({ by, down: sort.by === by ? !sort.down : by !== "name" })}>
        {label}{sort.by === by && <Icon name={sort.down ? "down" : "up"} />}
      </button>
    </th>
  );

  const rowMenu = (r) => inTrash
    ? [
      { label: "Put back", onClick: () => act.putBack([r]) },
      "-",
      { label: "Delete forever", danger: true, onClick: () => act.erase([r]) },
    ]
    : [
      !r.isFolder && { label: "Download", onClick: () => act.download([r]) },
      { label: "Rename", onClick: () => act.rename(r) },
      { label: "Move", onClick: () => act.move([r]) },
      !r.isFolder && { label: "Share a copy", onClick: () => act.share([r]) },
      !r.isFolder && { label: "Archive", onClick: () => act.archive([r]) },
      "-",
      { label: "Move to trash", danger: true, onClick: () => act.trash([r]) },
    ];

  return (
    <div className="page">
      <div className="page-head">
        <div>
          {inTrash ? <h1>Trash</h1> : (
            <div className="crumbs" role="heading" aria-level="1">
              {crumbs.length === 0 ? "My files" : <Link to="/documents" className={dropClass("")} {...dropInto("", "My files")}>My files</Link>}
              {crumbs.map((c, i) => (
                <span key={c.id}><i>/</i> {i === crumbs.length - 1 ? c.name : <Link to={`/documents/${c.id}`} className={dropClass(c.id)} {...dropInto(c.id, c.name)}>{c.name}</Link>}</span>
              ))}
            </div>
          )}
          {inTrash && <p>Documents deleted here or on the tablet. Put one back, or delete it forever.</p>}
        </div>
        {pickedItems.length > 0 ? (
          // takes the place of the search and upload controls, so nothing below moves
          <div className="actions selection" role="toolbar" aria-label="Actions for the selection">
            <b>{pickedItems.length} selected</b>
            {inTrash ? (
              <>
                <button className="btn" onClick={() => act.putBack(pickedItems)}>Put back</button>
                <button className="btn danger" onClick={() => act.erase(pickedItems)}>Delete forever</button>
              </>
            ) : (
              <>
                {!onlyFolders && <button className="btn" onClick={() => act.download(pickedItems)}><Icon name="download" /><span className="hide-small">Download</span></button>}
                <button className="btn" onClick={() => act.move(pickedItems)}>Move</button>
                {onlyDocs && <button className="btn hide-small" onClick={() => act.share(pickedItems)}>Share a copy</button>}
                {onlyDocs && <button className="btn" onClick={() => act.archive(pickedItems)}>Archive</button>}
                <button className="btn danger" onClick={() => act.trash(pickedItems)}>Move to trash</button>
              </>
            )}
            <button className="btn quiet icon" aria-label="Clear the selection" onClick={() => setPicked([])}><Icon name="x" /></button>
          </div>
        ) : !inTrash ? (
          <div className="actions">
            <label className="search">
              <Icon name="search" />
              <input type="search" placeholder="Search all documents" aria-label="Search all documents" value={query} onChange={(e) => setQuery(e.target.value)} />
            </label>
            <button className="btn" onClick={() => setDialog({ kind: "folder" })}><Icon name="plus" /><span className="hide-small">New folder</span></button>
            <button className="btn primary" onClick={() => fileInput.current.click()} disabled={!!busy}><Icon name="upload" />Upload</button>
          </div>
        ) : (
          <div className="actions">
            <button className="btn danger" disabled={!(tree.Trash || []).length} onClick={act.emptyTrash}><Icon name="trash" />Empty trash</button>
          </div>
        )}
        <input ref={fileInput} type="file" multiple hidden accept={ACCEPT}
          onChange={(e) => { upload(Array.from(e.target.files)); e.target.value = ""; }} />
      </div>

      <HeldLibrary onChanged={load} />
      {busy && <div className="notice"><span className="spinner" /> {busy}</div>}

      {rows.length === 0 && textDocs.length > 0 ? null : rows.length === 0 ? (
        <div className="empty">
          {inTrash ? <><strong>The trash is empty</strong>Deleted documents wait here.</>
            : searching ? <><strong>Nothing is called "{query.trim()}"</strong>Search looks at the names of all your documents and folders, and at the text in them.</>
              : <><strong>{folder ? "This folder is empty" : "No documents yet"}</strong>Drop PDF or EPUB files here, or press Upload. They appear on your tablet at its next sync.</>}
        </div>
      ) : (
        <table className="ruled" ref={table}>
          <thead>
            <tr>
              <th className="tight">
                <input type="checkbox" aria-label="Select all" checked={allPicked} onChange={() => setPicked(allPicked ? [] : rows.map((r) => r.id))} />
              </th>
              {head("name", "Name", "grow")}
              {head("files", "Files", "hide-small")}
              {head("size", "Size", "hide-small")}
              {head("modified", "Changed", "hide-small")}
              <th className="tight" />
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.id} className={`${picked.includes(r.id) ? "picked" : ""} ${dropClass(r.id)} ${inTrash ? "" : "movable"}`} {...pressProps(r)} {...(r.isFolder && !inTrash ? dropInto(r.id, r.name) : {})}>
                <td className="tight">
                  <input type="checkbox" aria-label={`Select ${r.name}`} checked={picked.includes(r.id)} onChange={() => toggle(r.id)} />
                </td>
                <td>
                  {inTrash ? (
                    <span className={`name-cell${r.isFolder ? " is-folder" : ""}`}><Icon name={iconOf(r)} label={kindOf(r)} /><span>{r.name}</span></span>
                  ) : (
                    <Link className={`name-cell${r.isFolder ? " is-folder" : ""}`} draggable={false} to={`/documents/${r.id}`}>
                      <Icon name={iconOf(r)} label={kindOf(r)} /><span>{r.name}</span>
                      {r.isFolder && <span className="folder-go" aria-hidden="true"><Icon name="right" /></span>}
                    </Link>
                  )}
                </td>
                <td className="num hide-small">{filesText(r)}</td>
                <td className="num hide-small">{r.isFolder && !filesIn(r) ? "" : size(sizeOf(r))}</td>
                <td className="num hide-small"><Tip text={fullDate(r.lastModified)}><span>{ago(r.lastModified)}</span></Tip></td>
                <td className="tight"><Menu label={`Actions for ${r.name}`} button={<Icon name="more" />} items={rowMenu(r)} /></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {textDocs.length > 0 && (
        <section className="text-hits" aria-label="Found in the text">
          <h2>In the text of {textDocs.length} {textDocs.length === 1 ? "document" : "documents"}</h2>
          <ul>
            {textDocs.map((d) => (
              <li key={d.id}>
                <Link className="name-cell" to={`/documents/${d.id}?page=${d.pages[0].page}`}><Icon name={iconOf(index.get(d.id).entry)} /><span>{index.get(d.id).entry.name}</span></Link>
                {d.pages.slice(0, 5).map((p) => (
                  <Link key={`${p.page}-${p.from}`} className="hit" to={`/documents/${d.id}?page=${p.page}`}>
                    <span className="hit-page">Page {p.page}{p.from === "handwriting" ? ", handwriting" : ""}</span>
                    <span className="hit-text">{mark(p.snippet)}</span>
                  </Link>
                ))}
              </li>
            ))}
          </ul>
        </section>
      )}
      {searching && hits && !hits.handwriting && (
        <p className="muted">Typed text is searched. Handwriting is searched too when the server has MyScript keys for handwriting conversion.</p>
      )}

      {moving && (
        <div className="drop-hint" role="status">
          {dropOn !== null
            ? <>Move {moving.count > 1 ? `${moving.count} items` : <b>{moving.name}</b>} to <b>{dropOn === "" ? "My files" : index.get(dropOn)?.entry.name}</b></>
            : <>Drop on a folder to move {moving.count > 1 ? `${moving.count} items` : "it"}. Hold over a folder to open it</>}
        </div>
      )}

      {dragging && (
        <div className="drop-hint" role="status">
          {dropOn !== null && index.get(dropOn)?.entry.isFolder
            ? <>Drop to upload to <b>{index.get(dropOn).entry.name}</b></>
            : dropOn === "" ? <>Drop to upload to <b>My files</b></>
              : <>Drop on a folder to upload there, or anywhere else for <b>{folder ? folder.name : "My files"}</b></>}
        </div>
      )}
      {dialogs}
    </div>
  );
}
