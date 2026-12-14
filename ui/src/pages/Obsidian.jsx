import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useHistory, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
import { useLiveReload } from "../ui/live";

// The Obsidian integration, opened from its row in Integrations. It is laid out like the rMObsidian plugin's settings
// screen: a status card, the settings used most on the front page, and rows that open a page of their own. Every
// change is written to the plugin's settings file in the vault, so the plugin and this page agree.

const CONFLICT_MODES = {
  ask: "Always ask me",
  join: "Join what can be joined, ask about the rest",
  remarkable: "Join, and the reMarkable wins the rest",
  obsidian: "Join, and this vault wins the rest",
};

function Toggle({ label, help, checked, onChange, disabled }) {
  // shown at once; the page's next load confirms it
  const [on, setOn] = useState(!!checked);
  useEffect(() => setOn(!!checked), [checked]);
  return (
    <label className="ob-row">
      <span className="ob-row-text">
        <strong>{label}</strong>
        {help && <small>{help}</small>}
      </span>
      <input type="checkbox" className="ob-switch" role="switch" checked={on} disabled={disabled} onChange={(e) => { setOn(e.target.checked); onChange(e.target.checked); }} />
    </label>
  );
}

function Choice({ label, help, value, options, onChange }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <label className="ob-row">
      <span className="ob-row-text">
        <strong>{label}</strong>
        {help && <small>{help}</small>}
      </span>
      <select value={v} onChange={(e) => { setV(e.target.value); onChange(e.target.value); }}>
        {Object.entries(options).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
      </select>
    </label>
  );
}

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

// An address called after every good sync: an Uptime Kuma push monitor, for example.
function Heartbeat({ value, onSaved }) {
  const [url, setUrl] = useState(value || "");
  useEffect(() => setUrl(value || ""), [value]);
  const save = (e) => {
    e.preventDefault();
    apiService.obsidianHeartbeat(url.trim()).then(() => { toast.success(url.trim() ? "Saved: it is called after the next good sync" : "No address is called"); onSaved(); }).catch((x) => toast.error(reason(x)));
  };
  return (
    <form className="ob-heartbeat" onSubmit={save}>
      <label className="field">
        <span>Call an address after every good sync</span>
        <input type="url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://status.example.com/api/push/CHANGE_ME?status=up&msg=OK" spellCheck="false" autoComplete="off" />
        <small>At most once a minute, for a monitor that warns when the calls stop (an Uptime Kuma push monitor, for example). Empty: none.</small>
      </label>
      <button type="submit" className="btn">Save</button>
    </form>
  );
}

const ROOT_NAME = "Root";
const PAGES = {
  notes: "Notes and notebooks",
  removing: "Removing",
  switch: "Switching on the reMarkable",
  vault: "The vault",
};
const QMD = "rmobsidian-3.29.qmd";
// the list of releases: "latest" leaves out the release candidates, and is no page at all while there are only those
const QMD_URL = "https://github.com/MaymiPR/rMObsidian/releases";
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

// A titled card of setting rows, as Obsidian draws a settings group.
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

// A row that opens a page of its own, like the settings of a phone.
function NavRow({ icon, name, desc, onOpen }) {
  return (
    <button type="button" className="ob-row ob-nav" onClick={onOpen}>
      <Icon name={icon} />
      <span className="ob-row-text"><strong>{name}</strong>{desc && <small>{desc}</small>}</span>
      <Icon name="right" />
    </button>
  );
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

const copy = (text) => navigator.clipboard.writeText(text).then(() => toast.success("Copied")).catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));

function Status({ o, st }) {
  let title = "Starting";
  let mood = "";
  if (o.error || (st && !st.ok)) { title = "The last sync failed"; mood = "warn"; }
  else if (st?.paused) { title = "Paused"; mood = "paused"; }
  else if (st) { title = "Running"; mood = "ok"; }
  const counts = st?.counts || {};
  return (
    <div className={`ob-status ${mood}`} role="status">
      <div className="ob-status-head">
        <span className="ob-status-icon"><Icon name="sync" /></span>
        <div>
          <strong>{title}</strong>
          <div className="muted">{st?.time ? `Last report ${ago(st.time)}${o.busy ? ", syncing now" : ""}, ${st.server || "rmfakecloud"}` : "The first pass starts within a few seconds."}</div>
        </div>
      </div>
      {o.error && <div className="notice error">{o.error}</div>}
      {st && (
        <ul className="ob-chips">
          <li><b>{counts.notebooks || 0}</b> {counts.notebooks === 1 ? "notebook in the vault" : "notebooks in the vault"}</li>
          <li><b>{counts.notes || 0}</b> {counts.notes === 1 ? "note on the reMarkable" : "notes on the reMarkable"}</li>
          {counts.asNotebook > 0 && <li><b>{counts.asNotebook}</b> open as a notebook</li>}
        </ul>
      )}
      {st?.log?.length > 0 && (
        <details className="ob-log">
          <summary>Recent activity</summary>
          <div>{[...st.log].reverse().map((l, i) => <div key={i}>{l}</div>)}</div>
          <button type="button" className="btn small ob-copy-log" onClick={() => copy([...st.log].reverse().join("\n"))}>Copy all</button>
        </details>
      )}
    </div>
  );
}

function download(name, text) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}


// The menu entry on the reMarkable: the settings file comes from here, and one block of commands puts the files in
// place from the computer they were downloaded to.
function SwitchPage({ url, hasToken, lastAsked }) {
  const [made, setMade] = useState(null);
  const [tablet, setTablet] = useState(() => { try { return localStorage.getItem("ob-tablet") || "10.11.99.1"; } catch { return "10.11.99.1"; } });
  useEffect(() => { try { localStorage.setItem("ob-tablet", tablet); } catch { /* the address is only a convenience */ } }, [tablet]);
  const make = async () => {
    // a file was made before, on this page or earlier: its token stops working the moment a new one is made
    if ((made || hasToken) && !await confirm({ title: "Make a new config.qml?", text: "The config.qml on the reMarkable stops working: its menu entries answer \"The server refused the token\" until the new file is put in place (step 4). The menu entry and the icons stay as they are.", action: "Make a new file" })) return;
    apiService.obsidianToken().then((r) => {
      setMade(r);
      download("config.qml", r.configQml);
      // one after the other: a browser may hold back downloads started at the same moment
      Object.entries(ICONS).forEach(([name, svg], i) => setTimeout(() => download(name, svg), 400 * (i + 1)));
      toast.success("config.qml and the two icons are downloaded");
    }).catch((e) => toast.error(reason(e)));
  };
  const at = `root@${tablet.trim() || "10.11.99.1"}`;
  const commands = [
    `cd ~/Downloads`,
    `ssh ${at} "mkdir -p ${CONFIG_DIR} ${QMD_DIR}"`,
    `scp config.qml archive-cloud.svg archive-server.svg ${QMD} ${at}:/tmp/`,
    `ssh ${at} "cd /tmp && mv config.qml archive-cloud.svg archive-server.svg ${CONFIG_DIR}/ && chmod 600 ${CONFIG_DIR}/config.qml && cp ${CONFIG_DIR}/archive-cloud.svg ${CONFIG_DIR}/archive-cloud && cp ${CONFIG_DIR}/archive-server.svg ${CONFIG_DIR}/archive-server && mv ${QMD} ${QMD_DIR}/"`,
  ].join("\n");
  return (
    <>
      <Group>
        <p className="ob-text">
          Hold a document in the reMarkable's Obsidian folder and open More: <strong>Edit as notebook</strong> or <strong>Back to PDF</strong>.
          This needs rMObsidian's menu entry on the reMarkable (software 3.29.1, with xovi and qt-resource-rebuilder). It asks this server at <code>{url}</code>.
        </p>
        {hasToken && (
          <Row name={lastAsked ? "The menu entry works" : "A config.qml was made"}
            desc={lastAsked ? `The reMarkable last asked ${ago(new Date(lastAsked.at * 1000).toISOString())}: ${lastAsked.what}.` : "The reMarkable has not asked since this server started. Once the files are in place, use an entry under More and this line says so. Steps 2 to 5 can be done again with the file you have; step 1 makes a new one."} />
        )}
        <Row name="1. The settings file and icons" desc="config.qml holds this server's address and a token for the switch only; making a new file stops the old one. Two small icons come with it, for the archive entries in the More menu.">
          <button type="button" className={`btn${hasToken && !made ? "" : " primary"}`} onClick={make}><Icon name="download" />{made ? "Make and download again" : hasToken ? "Make a new config.qml" : "Download config.qml"}</button>
        </Row>
        <Row name="2. The menu entry" desc={`${QMD}, under Assets of the newest release of rMObsidian. Save it in the same folder as config.qml.`}>
          <a className="btn" href={QMD_URL} target="_blank" rel="noopener noreferrer"><Icon name="download" />Get {QMD}</a>
        </Row>
        <Row name="3. The reMarkable's address" desc="10.11.99.1 over the USB cable; on Wi-Fi, the address under Settings, Help, About, Copyrights and licenses. The SSH password is shown there too.">
          <input type="text" className="ob-tablet" value={tablet} onChange={(e) => setTablet(e.target.value)} aria-label="The reMarkable's address" spellCheck="false" />
        </Row>
        <div className="ob-row ob-row-block">
          <span className="ob-row-text">
            <strong>4. Put the files in place</strong>
            <small>In a terminal on the computer that downloaded them (on Windows, PowerShell). Each command asks for the reMarkable's SSH password. Change the first line if your downloads go elsewhere.</small>
          </span>
          <div className="copy-line">
            <pre aria-label="Commands">{commands}</pre>
            <button type="button" className="btn" onClick={() => copy(commands)}>Copy</button>
          </div>
        </div>
        <Row name="5. Restart xovi" desc="Restart the mods the way you start them (with tripletap, press the power button three times), rebuilding the hashtable when the tool offers it. Then hold a sent document and open More." />
      </Group>
      <Group heading="Without the menu entry">
        <p className="ob-text">Tag a sent document <strong>Edit</strong> on the reMarkable for a notebook, and remove the tag for the PDF. Or use the buttons under {PAGES.notes}, Sent notes.</p>
      </Group>
    </>
  );
}

export default function Obsidian() {
  const { page = null } = useParams();
  const history = useHistory();
  const [o, setO] = useState(null);
  const [compare, setCompare] = useState(null);
  const [list, setList] = useState(null);
  const [chooser, setChooser] = useState(null);
  const [busy, setBusy] = useState(false);
  // sent notes with a switch or an archive under way: their buttons wait for the answer
  const [pending, setPending] = useState({});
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

  if (o === null) return <div className="page"><span className="spinner" /></div>;
  if (!o.connected) {
    return (
      <div className="page narrow">
        <p className="crumbs"><Link to="/integrations">Integrations</Link></p>
        <h1>Obsidian</h1>
        <div className="empty">
          <strong>No vault connected</strong>
          Connect your Obsidian vault in Integrations: Add integration, then Obsidian vault.
          <div style={{ marginTop: "1rem" }}><Link className="btn primary" to="/integrations">Go to Integrations</Link></div>
        </div>
      </div>
    );
  }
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
  const onOff = (v) => (v ? "on" : "off");
  const removal = s && s.deletions.removal === "permanent" && s.deletions.agreed ? "permanent" : "trash";

  const front = s && (
    <>
      <Status o={o} st={st} />
      {st?.conflicts?.length > 0 && (
        <div className="ob-alert" role="alert">
          <strong>{st.conflicts.length === 1 ? "1 note was changed in both places" : `${st.conflicts.length} notes were changed in both places`}</strong>
          <p>The same line was changed on the reMarkable and in the vault. Each note holds the reMarkable's version for now, and the vault's is kept beside it.</p>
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
          <p>This many at once can mean a fault, such as the reMarkable being signed out, so nothing was removed. Allow it if you deleted or moved these yourself. If you did not, leave it: the list clears when the items are back.</p>
          <details className="ob-log"><summary>Show what would be removed</summary><div>{st.waiting.items.map((i) => <div key={i}>{i}</div>)}{st.waiting.count > st.waiting.items.length && <div>and {st.waiting.count - st.waiting.items.length} more</div>}</div></details>
          <button className="btn danger" onClick={() => act({ type: "allow", target: st.waiting.id }, "Allowed: they are removed at the next sync")}>Allow these removals</button>
        </div>
      )}
      <Group>
        <Toggle label="Pause everything" help="Nothing is sent to the reMarkable or brought into the vault until you turn this off. Use it while you reorganize folders." checked={s.paused} onChange={(v) => change({ paused: v })} />
        <Row name="Send to the reMarkable" desc={summary(explicitOf("send"), foldersOf("send"))}>
          <button type="button" className="btn" onClick={() => setChooser("send")}>Choose folders</button>
        </Row>
        <Row name="Bring into the vault" desc={summary(explicitOf("import"), foldersOf("import"))}>
          <button type="button" className="btn" onClick={() => setChooser("import")}>Choose folders</button>
        </Row>
      </Group>
      <Group>
        <Choice label="When a note is changed on the reMarkable and in the vault" help="About changes made before the two could sync, for example while the reMarkable was offline. Asking keeps both versions for you to compare. Joining keeps both sets of changes when they are in different places, and only the same place changed twice is left to decide." value={s.conflicts.mode} options={CONFLICT_MODES} onChange={(v) => change({ conflicts: { mode: v } })} />
      </Group>
      <Group>
        <NavRow icon="doc" name={PAGES.notes} desc={`Text size ${s.pdf.textSize}, handwriting comes back ${onOff(s.ink.bringBack)}, edits in the vault change the reMarkable ${onOff(s.notebooks.writeBack)}, page images ${onOff(s.notebooks.pageImages)}`} onOpen={() => go("notes")} />
        <NavRow icon="trash" name={PAGES.removing} desc={`${removal === "permanent" ? "Deleted for good" : "Moved to the trash"}, ${vaultTrash.length} in the trash, ${st?.notSynced?.length || 0} no longer synced`} onOpen={() => go("removing")} />
        <NavRow icon="tablet" name={PAGES.switch} desc="Edit as notebook and Back to PDF in the reMarkable's own menu" onOpen={() => go("switch")} />
        <NavRow icon="gear" name={PAGES.vault} desc={`${o.vault.database} at ${o.vault.address}${o.heartbeat ? ", reports after every sync" : ""}`} onOpen={() => go("vault")} />
      </Group>
    </>
  );

  const pages = s && {
    notes: (
      <>
        <Group heading="Notes on the reMarkable">
          <Choice label="Text size" help="How large the text of a sent note is drawn. Changing it redraws every sent note; a copy you wrote on is kept beside the new one." value={s.pdf.textSize} options={{ small: "Small", medium: "Medium", large: "Large" }} onChange={(v) => change({ pdf: { textSize: v } })} />
          <Toggle label="Bring handwriting back" help="Pages you write or highlight on come back as an ink note beside the original." checked={s.ink.bringBack} onChange={(v) => change({ ink: { bringBack: v } })} />
        </Group>
        {o.sent?.length > 0 && (
          <Group heading="Sent notes">
            <p className="ob-text">Edit as notebook swaps a sent note's PDF for a notebook holding its text, which the reMarkable's keyboard can edit; what you type goes into the note. Tables, images and code show as a one-line stand-in and stay as they are. Archive takes the copy off the reMarkable into this server's Archive; the note stays in the vault.{s.paused ? " Everything is paused: turn Pause everything off to switch a note." : ""}</p>
            <ul className="ob-list">
              {o.sent.map((n) => (
                <li key={n.note}>
                  <span><strong>{n.note.split("/").pop().replace(/\.md$/, "")}</strong><small>{n.path}{n.notebook ? ", open as a notebook" : ""}</small></span>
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
          <Toggle label="Let edits in the vault change the reMarkable" help="When you edit the text of a page note, the typed text on that reMarkable page changes too. Handwriting is never touched. A new note named like the next page (Page 05) becomes a new page." checked={s.notebooks.writeBack} onChange={(v) => change({ notebooks: { writeBack: v } })} />
          <Toggle label="Page images for typed pages" help="Each page note shows the page as an image above its text. Turn this off to keep only the text of typed pages; pages with handwriting always keep their image." checked={s.notebooks.pageImages} onChange={(v) => change({ notebooks: { pageImages: v } })} />
        </Group>
        <Group heading="In Obsidian, with the plugin">
          <Toggle label="Show list numbers as the reMarkable does" help="The reMarkable starts a numbered list again at 1 after any line that is not a list item, where Obsidian carries on counting. With this on, the rMObsidian plugin shows the reMarkable's numbers in Obsidian. Only the display changes: notes keep the numbers you typed." checked={!!s.display?.remarkableNumbers} onChange={(v) => change({ display: { remarkableNumbers: v } })} />
        </Group>
      </>
    ),
    removing: (
      <Group>
        <Choice label="When a synced copy is deleted" help="A copy is the document made from a note, or the notes made from a notebook. Switching a folder off, or deleting an original, always removes the copy." value={s.deletions.copyDeleted} options={{ keep: "Keep the original, stop syncing it", restore: "Bring the copy back", delete: "Delete the original too" }} onChange={(v) => change({ deletions: { copyDeleted: v } })} />
        <Choice label="How things are removed" help={`On the reMarkable, removed documents go to the reMarkable's own trash. In the vault, removed notes go to the Trash folder inside reMarkable, which is emptied after ${st?.trashDays || 30} days.`} value={removal} options={{ trash: "Move to the trash", permanent: "Delete for good" }} onChange={choosePermanent} />
        <Row name="Trash in the vault" desc={st?.trash?.length ? (vaultTrash.length === 1 ? "1 item" : `${vaultTrash.length} items`) : "Empty"}>
          {st?.trash?.length > 0 && <button type="button" className="btn" onClick={showTrash}>Show</button>}
        </Row>
        <Row name="No longer synced" desc={st?.notSynced?.length ? `${st.notSynced.length} kept on one side only` : "Nothing. Items land here when their copy is deleted and the original is kept."}>
          {st?.notSynced?.length > 0 && <button type="button" className="btn" onClick={showNotSynced}>Show</button>}
        </Row>
      </Group>
    ),
    switch: o.switch ? <SwitchPage url={o.switch.url} hasToken={o.switch.token} lastAsked={o.switch.lastAsked} /> : <p className="muted">Not available on this server.</p>,
    vault: (
      <>
        <Group>
          <Row name="Database" desc={`${o.vault.database} at ${o.vault.address}${o.vault.encrypted ? ", end-to-end encrypted" : ""}${o.vault.hiddenPaths ? ", file names hidden" : ""}`} />
          <div className="ob-row ob-row-block"><Heartbeat value={o.heartbeat} onSaved={load} /></div>
          <Row name="Bring over rMObsidian's state" desc="Moving from the rMObsidian Server? Stop it, then bring over its state.json once, before the first sync, so nothing is brought in or sent twice.">
            <button className="btn" disabled={busy} onClick={() => fileRef.current?.click()}>Choose state.json</button>
            <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={(e) => migrate(e.target.files[0])} />
          </Row>
          <Row name="Disconnect" desc="Nothing more syncs. Notes and notebooks stay where they are, in the vault and on the reMarkable.">
            <button className="btn danger" onClick={disconnect}>Disconnect</button>
          </Row>
        </Group>
      </>
    ),
  };

  const kinds = {
    send: { heading: "Send to the reMarkable", explain: "Notes in the chosen vault folders arrive on the reMarkable as documents, in its folder named Obsidian. A subfolder follows its parent until you choose for it.", rootHint: "Notes that are in no folder", emptyHint: "No vault folder holds a note yet. A folder shows here once it holds a note: LiveSync syncs notes, not empty folders." },
    import: { heading: "Bring into the vault", explain: "Notebooks in the chosen reMarkable folders become notes in the vault's folder named reMarkable. Switching a folder off moves its notes to the vault's trash.", rootHint: "Notebooks that are in no folder", emptyHint: "The reMarkable has no folders yet." },
  };

  return (
    <div className="page ob">
      <p className="crumbs">
        <Link to="/integrations">Integrations</Link>
        <Icon name="right" />
        {page ? <Link to="/integrations/obsidian">Obsidian</Link> : <span>Obsidian</span>}
        {page && <><Icon name="right" /><span>{PAGES[page]}</span></>}
      </p>
      <div className="page-head">
        <div>
          {page ? (
            <button type="button" className="btn quiet ob-back" onClick={() => go(null)}><Icon name="left" />Back</button>
          ) : null}
          <h1>{page ? PAGES[page] : "Obsidian"}</h1>
          {!page && <p>Notes from your vault arrive on the reMarkable in its folder named Obsidian; notebooks come back as notes in the vault's folder named reMarkable.</p>}
        </div>
        {!page && (
          <div className="actions">
            <button className="btn" onClick={() => act({ type: "sync" }, "Syncing now")}><Icon name="refresh" />Sync now</button>
          </div>
        )}
      </div>
      {!s && <Status o={o} st={st} />}
      {s && (page ? (pages[page] || <p className="muted">There is no such page. <Link to="/integrations/obsidian">Back to Obsidian</Link></p>) : front)}

      {chooser && (
        <FolderDialog {...kinds[chooser]} folders={foldersOf(chooser)} current={explicitOf(chooser)} onClose={() => setChooser(null)} onSave={(d) => saveFolders(chooser, d)} />
      )}
      {compare && <Compare conflict={compare} onClose={() => setCompare(null)} onSettle={(choice) => { const c = compare; setCompare(null); act({ type: "settle", id: c.id, choice }, "Settled"); }} />}
      {list && <ListDialog title={list.title} text={list.text} items={list.items} extra={list.extra} onClose={() => setList(null)} />}
    </div>
  );
}
