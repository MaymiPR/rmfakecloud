import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useHistory, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
import { useLiveReload } from "../ui/live";
import { Advanced, Choice, Commands, Group, Guide, IntegrationPage, Monitor, More, Mores, NavRow, NotConnected, Row, StatusCard, Step, TabletField, Toggle, TABLET_HELP, TERMINAL_HELP } from "../ui/integration";
import { RMOBSIDIAN, copy, downloadAll, useTablet } from "../ui/clientFiles";
import { obsidianState } from "./integrationStates";

// The Obsidian integration, opened from its row in Integrations. The front page says how the sync is doing, then
// holds what most people change: the pause and the folders. The menu entries of the reMarkable are a guide that
// opens on demand, the settings of notes and of removing have a page each, and the rest waits under Advanced.
// Every change is written to the plugin's settings file in the vault, so the plugin and this page agree.

const CONFLICT_MODES = {
  ask: "Always ask me",
  join: "Join what can be joined, ask about the rest",
  remarkable: "Join, and the reMarkable wins the rest",
  obsidian: "Join, and this vault wins the rest",
};

// Lines that differ between the two versions are marked.
function Compare({ conflict, onClose, onSettle }) {
  const [data, setData] = useState(null);
  useEffect(() => {
    apiService.obsidianConflict(conflict.id).then(setData).catch((e) => { toast.error(reason(e)); onClose(); });
  }, [conflict.id, onClose]);
  const side = (text, other) => {
    const others = new Set(other.split("\n"));
    return text.split("\n").map((l, i) => <div key={i} className={others.has(l) ? "" : "diff"}>{l || " "}</div>);
  };
  const name = conflict.note.split("/").pop().replace(/\.md$/, "");
  return (
    <Dialog title={name} onClose={onClose}
      footer={<>
        <button type="button" className="btn" onClick={() => onSettle("remarkable")}>Keep the reMarkable's</button>
        <button type="button" className="btn" onClick={() => onSettle("obsidian")}>Keep this vault's</button>
        <button type="button" className="btn primary" onClick={() => onSettle("both")}>Keep both</button>
      </>}>
      <p className="sheet-text">Changed on the reMarkable and in the vault before the two could sync. The note holds the reMarkable's version for now. Keep both puts every line of either version in the note, once, in order.</p>
      {!data ? <span className="spinner" /> : (
        <div className="ob-compare">
          <div><h3>On the reMarkable</h3><pre>{side(data.remarkable, data.obsidian)}</pre></div>
          <div><h3>In the vault</h3><pre>{side(data.obsidian, data.remarkable)}</pre></div>
        </div>
      )}
    </Dialog>
  );
}

function ListDialog({ title, text, items, extra, onClose }) {
  return (
    <Dialog title={title} onClose={onClose} footer={<>
      {extra && items.length > 0 && <button type="button" className="btn danger" onClick={() => { onClose(); extra.run(); }}>{extra.label}</button>}
      <button type="button" className="btn" onClick={onClose}>Close</button>
    </>}>
      {text && <p className="sheet-text">{text}</p>}
      {items.length === 0 ? <p className="muted">Nothing here.</p> : (
        <ul className="ob-list">
          {items.map((it) => (
            <li key={it.key}>
              <span><strong>{it.title}</strong><small>{it.detail}</small></span>
              {it.action && <button type="button" className="btn small" onClick={it.action.run}>{it.action.label}</button>}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

const ROOT_NAME = "Root";
// pages of their own; "switch" and "vault" are the front page with the guide or Advanced open
const PAGES = {
  notes: "Notes and notebooks",
  removing: "Removing",
};
const QMD = RMOBSIDIAN.file;
const CONFIG_DIR = "/home/root/.config/rmobsidian";
// the icons of the two archive entries in the reMarkable's More menu, as in rMObsidian's remarkable/ folder: a cloud
// and a server, each with an arrow into it
const ICON_START = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none" stroke="black" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">';
const ICONS = {
  "archive-cloud.svg": `${ICON_START}<path d="M14 30h-1a8 8 0 0 1-1-15.94A12 12 0 0 1 35 12.5 8 8 0 0 1 36 30h-2"/><path d="M24 45V26M18.5 31.5 24 26l5.5 5.5"/></svg>\n`,
  "archive-server.svg": `${ICON_START}<rect x="8" y="4" width="32" height="10" rx="2"/><rect x="8" y="18" width="32" height="10" rx="2"/><path d="M14 9h.01M14 23h.01"/><path d="M24 45V33M18.5 38.5 24 33l5.5 5.5"/></svg>\n`,
};
const QMD_DIR = "/home/root/xovi/exthome/qt-resource-rebuilder";

const parentOf = (p) => (p === "" ? null : p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : null);

// The plugin's rule: a folder's own choice, else the nearest parent's, else off. The top level is a choice of its
// own and no folder's parent.
function isOn(explicit, path) {
  for (let p = path; ; p = parentOf(p)) {
    if (p !== null && explicit[p] !== undefined) return explicit[p];
    if (p === null || p === "" || !p.includes("/")) return p !== null && explicit[p] !== undefined ? explicit[p] : false;
  }
}

// "Projects, Reading and 2 more": the top of each branch that is on.
function summary(explicit, folders) {
  const tops = ["", ...folders].filter((p) => {
    if (!isOn(explicit, p)) return false;
    const up = parentOf(p);
    return up === null || up === "" || !isOn(explicit, up);
  });
  if (tops.length === 0) return "Nothing chosen yet";
  const names = tops.map((p) => (p === "" ? ROOT_NAME : p));
  return names.length > 3 ? `${names.slice(0, 3).join(", ")} and ${names.length - 3} more` : names.join(", ");
}

function buildTree(folders) {
  const byPath = new Map();
  const top = [];
  for (const path of [...folders].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }))) {
    const node = { path, name: path.split("/").pop(), children: [] };
    byPath.set(path, node);
    const above = byPath.get(parentOf(path));
    if (above) above.children.push(node);
    else top.push(node);
  }
  return top;
}

// The folder tree for one direction. Nothing is saved until Save, since switching a folder off removes its copies.
function FolderDialog({ heading, explain, rootHint, emptyHint, folders, current, onSave, onClose }) {
  const [draft, setDraft] = useState({ ...current });
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState(() => {
    const open = new Set();
    for (const p of Object.keys(current)) for (let at = parentOf(p); at; at = parentOf(at)) open.add(at);
    return open;
  });
  const tree = useMemo(() => buildTree(folders), [folders]);
  const f = filter.trim().toLowerCase();
  const matches = (n) => !f || n.path.toLowerCase().includes(f) || n.children.some(matches);
  const toggle = (path) => setExpanded((e) => { const n = new Set(e); if (n.has(path)) n.delete(path); else n.add(path); return n; });
  const row = (n, depth, hint) => {
    const own = draft[n.path] !== undefined;
    const on = isOn(draft, n.path);
    const open = !!f || expanded.has(n.path);
    const following = !own && n.path !== "" && parentOf(n.path) !== null;
    return (
      <div key={n.path || "/"} className={`ob-tree-row${on ? " is-on" : ""}${following ? " is-following" : ""}`} style={{ "--depth": depth }}>
        {n.children.length > 0
          ? <button type="button" className="btn quiet icon ob-arrow" aria-label={`${open ? "Close" : "Open"} ${n.name}`} onClick={() => toggle(n.path)}><Icon name={open ? "down" : "right"} /></button>
          : <span className="ob-arrow" aria-hidden="true" />}
        <label>
          <input type="checkbox" checked={on} onChange={(e) => setDraft({ ...draft, [n.path]: e.target.checked })} />
          <Icon name="folder" />
          <span className="ob-tree-name">{n.name}{hint && <small>{hint}</small>}</span>
        </label>
        {own && n.path !== "" && parentOf(n.path) !== null && (
          <button type="button" className="btn quiet small" onClick={() => { const d = { ...draft }; delete d[n.path]; setDraft(d); }}>Follow {parentOf(n.path).split("/").pop()}</button>
        )}
      </div>
    );
  };
  const draw = (n, depth) => [row(n, depth, null), ...((f || expanded.has(n.path)) ? n.children.filter(matches).flatMap((c) => draw(c, depth + 1)) : [])];
  const shown = tree.filter(matches);
  const onCount = folders.filter((p) => isOn(draft, p)).length;
  return (
    <Dialog title={heading} onClose={onClose} onSubmit={() => onSave(draft)} footer={<>
      <span className="ob-count">{onCount} of {folders.length} folders on{isOn(draft, "") ? `, plus ${ROOT_NAME}` : ""}</span>
      <button type="button" className="btn" onClick={onClose}>Cancel</button>
      <button type="submit" className="btn primary">Save</button>
    </>}>
      <p className="sheet-text">{explain}</p>
      <input type="search" className="ob-search" placeholder="Filter folders" value={filter} onChange={(e) => setFilter(e.target.value)} aria-label="Filter folders" />
      <div className="ob-tree" role="group" aria-label={heading}>
        {row({ path: "", name: ROOT_NAME, children: [] }, 0, rootHint)}
        {shown.flatMap((n) => draw(n, 0))}
        {folders.length === 0 && <p className="muted">{emptyHint}</p>}
        {folders.length > 0 && shown.length === 0 && f && <p className="muted">No folder matches.</p>}
      </div>
    </Dialog>
  );
}

function Status({ o, st }) {
  const state = obsidianState(o);
  const counts = st?.counts || {};
  const last = st?.log?.length ? st.log[st.log.length - 1] : "";
  const line = st?.time
    ? `Last sync ${ago(st.time)}${o.busy ? ", syncing now" : ""}.${last ? ` Last: ${last}` : ""}`
    : "The first sync starts within a few seconds.";
  const chips = st ? [
    [counts.notebooks || 0, counts.notebooks === 1 ? "notebook in the vault" : "notebooks in the vault"],
    [counts.notes || 0, counts.notes === 1 ? "note on the reMarkable" : "notes on the reMarkable"],
    ...(counts.asNotebook > 0 ? [[counts.asNotebook, "open as a notebook"]] : []),
  ] : [];
  return (
    <StatusCard mood={state.mood} title={state.title} line={line} error={o.error} chips={chips}>
      {st?.log?.length > 0 && (
        <details className="ob-log">
          <summary>Recent activity</summary>
          <div>{[...st.log].reverse().map((l, i) => <div key={i}>{l}</div>)}</div>
          <button type="button" className="btn small ob-copy-log" onClick={() => copy([...st.log].reverse().join("\n"))}>Copy all</button>
        </details>
      )}
      <More label="How it works">Notes from your vault arrive on the reMarkable in its folder named Obsidian. Notebooks come back as notes in the vault's folder named reMarkable.</More>
    </StatusCard>
  );
}

// The menu entries on the reMarkable, as a guide: one button fetches every file, one block of commands puts them in
// place. A step is marked done when the server has seen it: a config.qml was made, the reMarkable asked.

// What is kept with a sent note on the server: "notebook", "pdf", or one put away earlier ("pdf-1765600000").
const versionName = (name) => (name.startsWith("notebook") ? "Notebook" : "PDF");
const versionNote = (name) => (name.includes("-") ? "put away earlier" : name === "notebook" ? "comes back with Edit as notebook" : "its handwriting goes onto the next PDF");
// The mark on a note whose other form is kept.
const otherForm = (n) => {
  const other = n.notebook ? "pdf" : "notebook";
  return n.kept?.some((k) => k.name === other) ? `+ ${other === "pdf" ? "PDF" : "notebook"}` : "";
};

// What a fold would change, one line each, as the server lists it.
function foldLines(plan) {
  const lines = [];
  for (const n of plan.notes) {
    lines.push(n.to ? `${n.note}: moves to ${n.to}` : n.stays ? `${n.note}: stays where it is (${n.stays})` : n.note);
    for (const i of n.inkNotes) lines.push(`  ${i}: taken out`);
    for (const l of n.shown) lines.push(`  shown in the note as "${l}"`);
  }
  if (plan.files) lines.push(`${plan.files} drawing${plan.files === 1 ? "" : "s"} under reMarkable/Ink taken out`);
  for (const l of plan.left) lines.push(`${l.path}: left as it is (${l.why})`);
  return lines.length ? lines : ["Nothing to fold."];
}

function saveBlob(blob, name) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
}

function MenuGuide({ url, hasToken, lastAsked, open, server }) {
  const [made, setMade] = useState(false);
  const [busy, setBusy] = useState(false);
  const [tablet, setTablet, at] = useTablet();
  const fetchEntry = () => fetch(RMOBSIDIAN.url).then((r) => (r.ok ? r.text() : Promise.reject(new Error(`GitHub answered ${r.status}`))));
  // the menu entry and the icons, and with `config` a new config.qml too
  const get = async (config) => {
    // a file was made before, on this page or earlier: its token stops working the moment a new one is made
    if (config && (made || hasToken) && !await confirm({ title: "Make a new config.qml?", text: "The config.qml on the reMarkable stops working: its menu entries answer \"The server refused the token\" until the new file is put in place (step 2). The menu entry and the icons stay as they are.", action: "Make a new file" })) return;
    setBusy(true);
    try {
      const files = {};
      if (config) files["config.qml"] = (await apiService.obsidianToken()).configQml;
      Object.assign(files, ICONS);
      let missing = false;
      try { files[QMD] = await fetchEntry(); } catch { missing = true; }
      downloadAll(files);
      if (config) setMade(true);
      if (missing) toast.error(`${QMD} could not be fetched from GitHub. Open it from More under step 1 and save it beside the other files.`);
      else toast.success(config ? `config.qml, the two icons and ${QMD} are downloaded` : `The two icons and ${QMD} are downloaded`);
    } catch (e) {
      toast.error(reason(e));
    }
    setBusy(false);
  };
  const commands = [
    `cd ~/Downloads`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR} ${QMD_DIR}"`,
    `scp config.qml archive-cloud.svg archive-server.svg ${QMD} ${at}:/tmp/`,
    `ssh ${at} "cd /tmp && mv config.qml archive-cloud.svg archive-server.svg ${CONFIG_DIR}/ && chmod 600 ${CONFIG_DIR}/config.qml && mv ${QMD} ${QMD_DIR}/"`,
  ].join("\n");
  const has = hasToken || made;
  const state = lastAsked
    ? `Works. The reMarkable last asked ${ago(new Date(lastAsked.at * 1000).toISOString())}: ${lastAsked.what}.`
    : has ? "A config.qml was made. The reMarkable has not asked since this server started." : "Optional. Not set up.";
  return (
    <Guide heading="Switch notes on the reMarkable" state={state} done={!!lastAsked} open={open || made}
      intro={<>
        <p>Adds <strong>Edit as notebook</strong> and <strong>Back to PDF</strong> to the More menu of a document in the reMarkable's Obsidian folder.</p>
        <Mores>
        <More label="What it needs">
          <p>The reMarkable's software {RMOBSIDIAN.software}, with xovi and qt-resource-rebuilder. The menu entry asks this server at <code>{url}</code>.</p>
          <p>Once the files are in place, use an entry under More and this guide says so. Steps 2 and 3 can be done again with the files you have; a new config.qml stops the old one.</p>
        </More>
        <More label="Without the menu entry">Tag a sent document <strong>Edit</strong> on the reMarkable for a notebook, and remove the tag for the PDF. Or use the buttons under {PAGES.notes}, Sent notes.</More>
        </Mores>
      </>}>
      <Step n={1} name="Download the files" done={has} desc={`config.qml, two icons and ${QMD}, into your downloads folder.`}
        more={<>
          <p>config.qml holds this server's address and a token for the switch only. The two icons are for the archive entries in the More menu.</p>
          <p>{QMD} is rMObsidian's menu entry at the version this server ({server || "rmfakecloud"}) answers, commit <code>{RMOBSIDIAN.ref.slice(0, 8)}</code>. It is fetched from GitHub, or <a href={RMOBSIDIAN.url} target="_blank" rel="noopener noreferrer">open {QMD}</a> and save it under that name.</p>
        </>}>
        {has
          ? <>
            <button type="button" className="btn" disabled={busy} onClick={() => get(false)}><Icon name="download" />Download the menu entry and icons</button>
            <button type="button" className="btn" disabled={busy} onClick={() => get(true)}>Make a new config.qml</button>
          </>
          : <button type="button" className="btn primary" disabled={busy} onClick={() => get(true)}><Icon name="download" />Download the files</button>}
      </Step>
      <Step n={2} name="Copy them to the reMarkable" done={!!lastAsked} desc="Set the reMarkable's address, then run the commands in a terminal."
        more={<><p>{TABLET_HELP}</p><p>{TERMINAL_HELP}</p></>}>
        <TabletField value={tablet} onChange={setTablet} />
        <Commands text={commands} />
      </Step>
      <Step n={3} name="Restart xovi" done={!!lastAsked} desc="Then hold a sent document and open More."
        more="Restart the mods the way you start them (with tripletap, press the power button three times), rebuilding the hashtable when the tool offers it." />
    </Guide>
  );
}

export default function Obsidian() {
  const { page: route = null } = useParams();
  // "switch" and "vault" were pages once: they are the front page with that part open
  const page = PAGES[route] ? route : null;
  const history = useHistory();
  const [o, setO] = useState(null);
  const [compare, setCompare] = useState(null);
  const [list, setList] = useState(null);
  const [chooser, setChooser] = useState(null);
  const [busy, setBusy] = useState(false);
  // sent notes with a switch or an archive under way: their buttons wait for the answer
  const [pending, setPending] = useState({});
  const [foldPlan, setFoldPlan] = useState(null);
  const fileRef = useRef(null);
  const load = useCallback(() => {
    apiService.obsidian()
      // during a sync the server sends only the status: the settings shown stay as they were
      .then((next) => setO((prev) => (next.connected && !next.settings && prev?.settings
        ? { ...next, settings: prev.settings, folders: prev.folders, sent: prev.sent, status: next.status || prev.status }
        : next)))
      .catch((e) => toast.error(`Could not load Obsidian: ${reason(e)}`));
  }, []);
  useEffect(() => {
    load();
    const id = setInterval(load, 4000);
    return () => clearInterval(id);
  }, [load]);
  // documents and folders made on the reMarkable show up as soon as the server has seen them
  useLiveReload(load);
  const go = (p) => { history.push(p ? `/integrations/obsidian/${p}` : "/integrations/obsidian"); window.scrollTo(0, 0); };

  const run = (p, done) => p.then((r) => { if (done) toast.success(typeof done === "function" ? done(r) : done); load(); return r; }).catch((e) => toast.error(reason(e)));
  const change = (patch) => run(apiService.obsidianSettings(patch));
  const act = (a, done) => run(apiService.obsidianAction(a), done || ((r) => r.message || "Done"));
  const actOn = (note, a, done) => {
    setPending((p) => ({ ...p, [note]: a.type }));
    return act(a, done).finally(() => setPending((p) => { const n = { ...p }; delete n[note]; return n; }));
  };

  const fold = async () => {
    if (!await confirm({ title: "Fold the vault?", text: "Each note's earlier handwriting is shown in the note, notes move back out of the folders made for them, and the ink notes leave the vault. What leaves is saved on this server first.", action: "Fold" })) return;
    setBusy(true);
    await run(apiService.obsidianFold(), (r) => `Folded ${r.notes.length === 1 ? "1 note" : `${r.notes.length} notes`}. What left the vault is saved on this server.`);
    setFoldPlan(null);
    setBusy(false);
  };

  if (o === null) return <div className="page"><span className="spinner" /></div>;
  if (!o.connected) return <NotConnected title="Obsidian" heading="No vault connected" text="Connect your Obsidian vault in Integrations: Add integration, then Obsidian vault." />;
  const s = o.settings;
  const st = o.status && o.status.version ? o.status : null;
  const explicitOf = (kind) => Object.fromEntries((o.folders?.[kind] || []).filter((r) => r.own).map((r) => [r.path, r.on]));
  const foldersOf = (kind) => (o.folders?.[kind] || []).map((r) => r.path).filter((p) => p !== "");
  const saveFolders = async (kind, draft) => {
    const before = explicitOf(kind);
    const paths = new Set([...Object.keys(before), ...Object.keys(draft)]);
    const changed = [...paths].filter((p) => before[p] !== draft[p]);
    setChooser(null);
    try {
      for (const p of changed) await apiService.obsidianFolder(kind, p, draft[p] === undefined ? null : draft[p]);
      if (changed.length) toast.success("Saved: it syncs within a few seconds");
    } catch (e) {
      toast.error(reason(e));
    }
    load();
  };

  const disconnect = async () => {
    if (!await confirm({ title: "Disconnect the vault?", text: "Nothing more syncs. Notes and notebooks stay where they are, in the vault and on the reMarkable.", action: "Disconnect", danger: true })) return;
    apiService.obsidianDisconnect().then(() => {
      toast.success("Disconnected");
      window.dispatchEvent(new CustomEvent("rmfakecloud:changed", { detail: { kind: "obsidian.disconnected" } }));
      history.push("/integrations");
    }).catch((e) => toast.error(reason(e)));
  };
  const migrate = async (file) => {
    if (!file) return;
    setBusy(true);
    const text = await file.text();
    run(apiService.obsidianMigrate(text), (r) => `Brought over ${r.notebooks} notebook(s) and ${r.notes} note(s)`).finally(() => { setBusy(false); if (fileRef.current) fileRef.current.value = ""; });
  };
  const choosePermanent = async (v) => {
    if (v === "trash") return change({ deletions: { removal: "trash", agreed: false } });
    if (await confirm({ title: "Delete for good?", text: "Anything removed is deleted at once, on the reMarkable and in the vault. There is no trash and no way to bring it back. Documents with your handwriting are still kept, and large removals still wait for your OK.", action: "Delete for good", danger: true })) {
      change({ deletions: { removal: "permanent", agreed: true } });
    } else {
      load();
    }
  };
  const vaultTrash = st ? st.trash.filter((t) => t.where === "vault") : [];
  const showTrash = () => setList({
    title: "Trash",
    text: `What was removed from the vault and is not deleted yet, kept ${st.trashDays} days. Documents removed from the reMarkable are in the reMarkable's own trash.`,
    items: st.trash.map((t) => t.where === "vault"
      ? { key: t.id, title: t.from, detail: `In the vault, removed ${ago(new Date(t.at * 1000).toISOString())}`, action: { label: "Restore", run: () => { setList(null); act({ type: "restore", id: t.id }); } } }
      : { key: t.id || t.path, title: t.from, detail: "On the reMarkable, in its trash. To restore it, move it out of the trash on the reMarkable." }),
    extra: vaultTrash.length > 0 ? { label: "Empty the trash now", run: async () => { if (await confirm({ title: "Empty the trash?", text: "Everything in the vault's trash is deleted for good.", action: "Empty the trash", danger: true })) act({ type: "emptyTrash" }, "The trash is emptied"); } } : null,
  });
  const showNotSynced = () => setList({
    title: "No longer synced",
    text: "Items kept on one side after their copy was deleted on the other.",
    items: st.notSynced.map((n) => ({
      key: n.target, title: n.name,
      detail: n.archived ? "Its document is in this server's Archive. The note is kept. Sync again sends a new copy." : n.kind === "note" ? "Its document was deleted on the reMarkable. The note is kept." : "Its notes were deleted in the vault. The notebook is kept on the reMarkable.",
      action: { label: "Sync again", run: () => { setList(null); act({ type: "resume", kind: n.kind, target: n.target }); } },
    })),
  });
  const archive = async (note) => {
    const name = note.split("/").pop().replace(/\.md$/, "");
    if (!await confirm({ title: `Archive "${name}"?`, text: "Its copy leaves the reMarkable and waits in Archive, where Restore brings it back. The note stays in the vault and is no longer sent.", action: "Archive" })) return;
    actOn(note, { type: "archive", target: note }, `"${name}" is archived`);
  };
  const removal = s && s.deletions.removal === "permanent" && s.deletions.agreed ? "permanent" : "trash";

  const waitingMore = "This many at once can mean a fault, such as the reMarkable being signed out, so nothing was removed. Allow it if you deleted or moved these yourself. If you did not, leave it: the list clears when the items are back.";
  const sentCount = o.sent?.length || 0;
  const notSynced = st?.notSynced?.length || 0;

  const front = s && (
    <>
      <Status o={o} st={st} />
      {st?.conflicts?.length > 0 && (
        <div className="ob-alert" role="alert">
          <strong>{st.conflicts.length === 1 ? "1 note was changed in both places" : `${st.conflicts.length} notes were changed in both places`}</strong>
          <p>Each note holds the reMarkable's version for now, and the vault's is kept beside it.</p>
          <ul className="ob-list">
            {st.conflicts.map((c) => (
              <li key={c.id}>
                <span><strong>{c.note.split("/").pop().replace(/\.md$/, "")}</strong><small>{c.note.includes("/") ? c.note.slice(0, c.note.lastIndexOf("/")) : ROOT_NAME}, {ago(new Date(c.at * 1000).toISOString())}</small></span>
                <button className="btn small" onClick={() => setCompare(c)}>Compare</button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {st?.waiting && (
        <div className="ob-alert" role="alert">
          <strong>{st.waiting.count} removals are waiting for you</strong>
          <p>Nothing was removed yet. Allow it if you deleted or moved these yourself.</p>
          <More label="Why it waits">{waitingMore}</More>
          <details className="ob-log"><summary>Show what would be removed</summary><div>{st.waiting.items.map((i) => <div key={i}>{i}</div>)}{st.waiting.count > st.waiting.items.length && <div>and {st.waiting.count - st.waiting.items.length} more</div>}</div></details>
          <button className="btn danger" onClick={() => act({ type: "allow", target: st.waiting.id }, "Allowed: they are removed at the next sync")}>Allow these removals</button>
        </div>
      )}
      <Group>
        <Toggle label="Pause everything" help="Nothing syncs until you turn this off." more="Nothing is sent to the reMarkable or brought into the vault. Use it while you reorganize folders." checked={s.paused} onChange={(v) => change({ paused: v })} />
        <Row name="Send to the reMarkable" desc={summary(explicitOf("send"), foldersOf("send"))}>
          <button type="button" className="btn" onClick={() => setChooser("send")}>Choose folders</button>
        </Row>
        <Row name="Bring into the vault" desc={summary(explicitOf("import"), foldersOf("import"))}>
          <button type="button" className="btn" onClick={() => setChooser("import")}>Choose folders</button>
        </Row>
      </Group>
      {o.switch && <MenuGuide url={o.switch.url} hasToken={o.switch.token} lastAsked={o.switch.lastAsked} open={route === "switch"} server={st?.server} />}
      {o.fold?.count > 0 && (
        <div className="ob-alert ob-note" role="status">
          <strong>Handwriting is shown inside each note now</strong>
          <p>This vault still has ink notes and note folders from before. Folding shows that handwriting in each note, moves the note back out of its folder, and takes the ink notes out of the vault.</p>
          <More label="What is kept">Everything the fold takes out of the vault is saved on this server first, as one zip with each file at the path it had. Advanced has it to download. Your own text in a note is not changed. An ink note whose note is gone or is no longer sent is left as it is.</More>
          <details className="ob-log" onToggle={(e) => { if (e.target.open) apiService.obsidianFoldPlan().then(setFoldPlan).catch((x) => toast.error(reason(x))); }}>
            <summary>Show what would change</summary>
            <div>{foldPlan === null ? "Reading the vault" : foldLines(foldPlan).map((l) => <div key={l}>{l}</div>)}</div>
          </details>
          <button className="btn" disabled={busy} onClick={fold}>Fold into one note each</button>
        </div>
      )}
      <Group>
        <NavRow icon="doc" name={PAGES.notes} desc={`${sentCount === 1 ? "1 sent note" : `${sentCount} sent notes`}, text size ${s.pdf.textSize}`} onOpen={() => go("notes")} />
        <NavRow icon="trash" name={PAGES.removing} desc={`${removal === "permanent" ? "Deleted for good" : "Moved to the trash"}, ${vaultTrash.length} in the trash${notSynced ? `, ${notSynced} no longer synced` : ""}`} onOpen={() => go("removing")} />
      </Group>
      <Advanced state={`Conflicts, the database, a monitor, disconnect${o.heartbeat ? ". Reports after every sync." : ""}`} open={route === "vault"}>
        <Choice label="When a note changes in both places" help="For changes made before the two could sync." more="For example while the reMarkable was offline. Asking keeps both versions for you to compare. Joining keeps both sets of changes when they are in different places, and only the same place changed twice is left to decide." value={s.conflicts.mode} options={CONFLICT_MODES} onChange={(v) => change({ conflicts: { mode: v } })} />
        <Row name="Database" desc={`${o.vault.database} at ${o.vault.address}${o.vault.encrypted ? ", end-to-end encrypted" : ""}${o.vault.hiddenPaths ? ", file names hidden" : ""}`} />
        {!o.switch && <Row name="Switch notes on the reMarkable" desc="Not available on this server." />}
        <Monitor label="Call an address after every good sync" value={o.heartbeat} more="At most once a minute, for a monitor that warns when the calls stop (an Uptime Kuma push monitor, for example)."
          onSave={(url) => run(apiService.obsidianHeartbeat(url), url ? "Saved: it is called after the next good sync" : "No address is called")} />
        <Row name="Bring over rMObsidian's state" desc="For a move from the rMObsidian Server." more="Stop it, then bring over its state.json once, before the first sync, so nothing is brought in or sent twice.">
          <button className="btn" disabled={busy} onClick={() => fileRef.current?.click()}>Choose state.json</button>
          <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={(e) => migrate(e.target.files[0])} />
        </Row>
        {o.fold?.saved?.length > 0 && (
          <Row name="What the fold took out of the vault" desc={`Saved on this server: ${o.fold.saved.length === 1 ? "1 zip" : `${o.fold.saved.length} zips`}, each file at the path it had.`} more="Unzipped into the vault, the files are back where they were.">
            <button className="btn" onClick={() => apiService.obsidianFolded(o.fold.saved[0]).then((blob) => saveBlob(blob, `folded ${o.fold.saved[0]}`)).catch((x) => toast.error(reason(x)))}>Download</button>
          </Row>
        )}
        <Row name="Disconnect" desc="Nothing more syncs. Notes and notebooks stay where they are.">
          <button className="btn danger" onClick={disconnect}>Disconnect</button>
        </Row>
      </Advanced>
    </>
  );

  const pages = s && {
    notes: (
      <>
        <Group heading="Notes on the reMarkable">
          <Choice label="Text size" help="How large the text of a sent note is drawn." more="Changing it redraws every sent note. What you wrote on a note stays on its pages." value={s.pdf.textSize} options={{ small: "Small", medium: "Medium", large: "Large" }} onChange={(v) => change({ pdf: { textSize: v } })} />
          <Toggle label="Bring handwriting back" help="Pages you write or highlight on are shown at the end of the same note." checked={s.ink.bringBack} onChange={(v) => change({ ink: { bringBack: v } })} />
        </Group>
        {sentCount > 0 && (
          <Group heading="Sent notes">
            <div className="ob-text">
              {s.paused ? "Everything is paused: turn Pause everything off to switch a note." : "Switch a note between a PDF and a notebook you can type in, or archive its copy."}
              <More>
                <p>Edit as notebook swaps a sent note's PDF for a notebook holding its text, which the reMarkable's keyboard can edit. What you type goes into the note. Tables, images and code show as a one-line stand-in and stay as they are.</p>
                <p>Archive takes the copy off the reMarkable into this server's Archive. The note stays in the vault.</p>
                <p>A note marked "+ notebook" or "+ PDF" has its other form kept on this server: a switch took it off the reMarkable with everything written on it. Versions lists what is kept. Download saves one as an .rmdoc file, which the web app's upload takes. To Archive moves one into Archive, where Restore puts it on the reMarkable as a document of its own.</p>
              </More>
            </div>
            <ul className="ob-list">
              {o.sent.map((n) => (
                <li key={n.note}>
                  <span>
                    <strong>{n.note.split("/").pop().replace(/\.md$/, "")}{otherForm(n) && <span className="ob-mark" title={`${otherForm(n)} is kept with this note on the server`}>{otherForm(n)}</span>}</strong>
                    <small>{n.path}{n.notebook ? ", open as a notebook" : ""}</small>
                    {n.kept?.length > 0 && (
                      <details className="ob-versions">
                        <summary>Versions</summary>
                        <ul>
                          <li><span>{n.notebook ? "Notebook" : "PDF"}<small>on the reMarkable</small></span></li>
                          {n.kept.map((k) => (
                            <li key={k.name}>
                              <span>{versionName(k.name)}<small>{versionNote(k.name)}, kept {ago(new Date(k.at * 1000).toISOString())}</small></span>
                              <span className="ob-row-control">
                                <button className="btn small" onClick={() => apiService.obsidianKept(n.note, k.name).then((blob) => saveBlob(blob, `${n.note.split("/").pop().replace(/\.md$/, "")} (${k.name}).rmdoc`)).catch((x) => toast.error(reason(x)))}>Download</button>
                                <button className="btn small" disabled={!!pending[n.note]} onClick={() => actOn(n.note, { type: "keptToArchive", target: n.note, id: k.name })}>To Archive</button>
                              </span>
                            </li>
                          ))}
                        </ul>
                      </details>
                    )}
                  </span>
                  <span className="ob-row-control">
                    <button className="btn small" disabled={!!pending[n.note] || s.paused} onClick={() => actOn(n.note, { type: "switch", target: n.note, to: n.notebook ? "pdf" : "notebook" })}>{pending[n.note] === "switch" ? "Switching..." : n.notebook ? "Back to PDF" : "Edit as notebook"}</button>
                    <button className="btn small" disabled={!!pending[n.note]} onClick={() => archive(n.note)}>{pending[n.note] === "archive" ? "Archiving..." : "Archive"}</button>
                  </span>
                </li>
              ))}
            </ul>
          </Group>
        )}
        <Group heading="Notebooks in the vault">
          <Toggle label="Let edits in the vault change the reMarkable" help="Editing the text of a page note changes the typed text on that page." more="Handwriting is never touched. A new note named like the next page (Page 05) becomes a new page." checked={s.notebooks.writeBack} onChange={(v) => change({ notebooks: { writeBack: v } })} />
          <Toggle label="Page images for typed pages" help="Each page note shows the page as an image above its text." more="Turn this off to keep only the text of typed pages. Pages with handwriting always keep their image." checked={s.notebooks.pageImages} onChange={(v) => change({ notebooks: { pageImages: v } })} />
        </Group>
        <Group heading="In Obsidian, with the plugin">
          <Toggle label="Show list numbers as the reMarkable does" help="The rMObsidian plugin shows the reMarkable's numbers in Obsidian." more="The reMarkable starts a numbered list again at 1 after any line that is not a list item, where Obsidian carries on counting. Only the display changes: notes keep the numbers you typed." checked={!!s.display?.remarkableNumbers} onChange={(v) => change({ display: { remarkableNumbers: v } })} />
        </Group>
      </>
    ),
    removing: (
      <Group>
        <Choice label="When a synced copy is deleted" help="A copy is the document made from a note, or the notes made from a notebook." more="Switching a folder off, or deleting an original, always removes the copy." value={s.deletions.copyDeleted} options={{ keep: "Keep the original, stop syncing it", restore: "Bring the copy back", delete: "Delete the original too" }} onChange={(v) => change({ deletions: { copyDeleted: v } })} />
        <Choice label="How things are removed" help="Removed items wait in a trash, or are deleted at once." more={`On the reMarkable, removed documents go to the reMarkable's own trash. In the vault, removed notes go to the Trash folder inside reMarkable, which is emptied after ${st?.trashDays || 30} days.`} value={removal} options={{ trash: "Move to the trash", permanent: "Delete for good" }} onChange={choosePermanent} />
        <Row name="Trash in the vault" desc={st?.trash?.length ? (vaultTrash.length === 1 ? "1 item" : `${vaultTrash.length} items`) : "Empty"}>
          {st?.trash?.length > 0 && <button type="button" className="btn" onClick={showTrash}>Show</button>}
        </Row>
        <Row name="No longer synced" desc={notSynced ? `${notSynced} kept on one side only` : "Nothing"} more={notSynced ? null : "Items land here when their copy is deleted and the original is kept."}>
          {notSynced > 0 && <button type="button" className="btn" onClick={showNotSynced}>Show</button>}
        </Row>
      </Group>
    ),
  };

  const kinds = {
    send: { heading: "Send to the reMarkable", explain: "Notes in the chosen vault folders arrive on the reMarkable as documents, in its folder named Obsidian. A subfolder follows its parent until you choose for it.", rootHint: "Notes that are in no folder", emptyHint: "No vault folder holds a note yet. A folder shows here once it holds a note: LiveSync syncs notes, not empty folders." },
    import: { heading: "Bring into the vault", explain: "Notebooks in the chosen reMarkable folders become notes in the vault's folder named reMarkable. Switching a folder off moves its notes to the vault's trash.", rootHint: "Notebooks that are in no folder", emptyHint: "The reMarkable has no folders yet." },
  };

  return (
    <IntegrationPage title={page ? PAGES[page] : "Obsidian"} onBack={page ? () => go(null) : null}
      trail={page ? [{ to: "/integrations/obsidian", label: "Obsidian" }, { label: PAGES[page] }] : [{ label: "Obsidian" }]}
      actions={!page && <button className="btn" onClick={() => act({ type: "sync" }, "Syncing now")}><Icon name="refresh" />Sync now</button>}>
      {!s && <Status o={o} st={st} />}
      {s && (page ? pages[page] : front)}

      {chooser && (
        <FolderDialog {...kinds[chooser]} folders={foldersOf(chooser)} current={explicitOf(chooser)} onClose={() => setChooser(null)} onSave={(d) => saveFolders(chooser, d)} />
      )}
      {compare && <Compare conflict={compare} onClose={() => setCompare(null)} onSettle={(choice) => { const c = compare; setCompare(null); act({ type: "settle", id: c.id, choice }, "Settled"); }} />}
      {list && <ListDialog title={list.title} text={list.text} items={list.items} extra={list.extra} onClose={() => setList(null)} />}
    </IntegrationPage>
  );
}
