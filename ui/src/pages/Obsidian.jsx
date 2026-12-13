import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";

// The Obsidian integration: what the rMObsidian plugin's settings screen shows, on the server's own page. Every
// change here is written to the plugin's settings file in the vault, so the plugin and this page agree.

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

// One folder chooser: every folder, with "follows its parent", on or off.
function Folders({ kind, rows, rootLabel, onChoose }) {
  if (!rows || rows.length === 0) return <p className="muted">No folders yet.</p>;
  const byPath = Object.fromEntries(rows.map((r) => [r.path, r]));
  const parentOf = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : null);
  return (
    <ul className="ob-folders" aria-label={kind === "send" ? "Vault folders" : "reMarkable folders"}>
      {rows.map((r) => {
        const depth = r.path ? r.path.split("/").length - 1 : 0;
        const name = r.path ? r.path.split("/").pop() : rootLabel;
        const parent = parentOf(r.path);
        const value = r.own ? (r.on ? "on" : "off") : "follow";
        const follows = parent !== null && byPath[parent] ? `Follows ${parent.split("/").pop()} (${byPath[parent].on ? "on" : "off"})` : null;
        return (
          <li key={r.path || "/"} style={{ paddingLeft: `${depth * 1.25}rem` }} className={r.on ? "on" : ""}>
            <span className="ob-folder-name"><Icon name="folder" />{name}</span>
            <select aria-label={`${name}: ${kind === "send" ? "send" : "bring in"}`} value={value} onChange={(e) => onChoose(r.path, e.target.value === "follow" ? null : e.target.value === "on")}>
              {follows && <option value="follow">{follows}</option>}
              {!follows && !r.own && <option value="follow">Off</option>}
              <option value="on">On</option>
              <option value="off">Off</option>
            </select>
          </li>
        );
      })}
    </ul>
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

function SwitchSetup({ url }) {
  const [made, setMade] = useState(null);
  const make = async () => {
    if (!await confirm({ title: "Make a new token?", text: "A token made before stops working; the reMarkable then needs the new config.qml.", action: "Make a token" })) return;
    apiService.obsidianToken().then(setMade).catch((e) => toast.error(reason(e)));
  };
  const copy = (text) => navigator.clipboard.writeText(text).then(() => toast.success("Copied")).catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));
  return (
    <>
      <p className="muted">
        With rMObsidian's patch installed on the reMarkable (software 3.29.1, with xovi and qt-resource-rebuilder), holding a document in the reMarkable's
        Obsidian folder shows "Edit as notebook" or "Back to PDF" under More. The patch asks this server at <code>{url}</code>.
      </p>
      {!made && <button className="btn" onClick={make}>Make a token for the reMarkable</button>}
      {made && (
        <>
          <ol className="setup-steps">
            <li>Save these lines as <code>/home/root/.config/rmobsidian/config.qml</code> on the reMarkable. The token is shown only now.</li>
            <li>Copy <code>rmobsidian-3.29.qmd</code> from rMObsidian's <code>remarkable</code> folder to <code>/home/root/xovi/exthome/qt-resource-rebuilder/</code>.</li>
            <li>Restart xovi.</li>
          </ol>
          <div className="copy-line">
            <pre>{made.configQml}</pre>
            <button type="button" className="btn" onClick={() => copy(made.configQml)}>Copy</button>
          </div>
        </>
      )}
    </>
  );
}

export default function Obsidian() {
  const [o, setO] = useState(null);
  const [compare, setCompare] = useState(null);
  const [list, setList] = useState(null);
  const [busy, setBusy] = useState(false);
  const fileRef = useRef(null);
  const load = useCallback(() => {
    apiService.obsidian().then(setO).catch((e) => toast.error(`Could not load Obsidian: ${reason(e)}`));
  }, []);
  useEffect(() => {
    load();
    const id = setInterval(load, 5000);
    return () => clearInterval(id);
  }, [load]);

  const run = (p, done) => p.then((r) => { if (done) toast.success(typeof done === "function" ? done(r) : done); load(); return r; }).catch((e) => toast.error(reason(e)));
  const change = (patch) => run(apiService.obsidianSettings(patch));
  const act = (a, done) => run(apiService.obsidianAction(a), done || ((r) => r.message || "Done"));

  if (o === null) return <div className="page"><span className="spinner" /></div>;
  if (!o.connected) {
    return (
      <div className="page narrow">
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
  const counts = st?.counts || {};
  let title = "Starting";
  let mood = "";
  if (o.error) { title = "The last sync failed"; mood = "warn"; }
  else if (st && !st.ok) { title = "The last sync failed"; mood = "warn"; }
  else if (st?.paused) { title = "Paused"; mood = "paused"; }
  else if (st) { title = "Running"; mood = "ok"; }

  const disconnect = async () => {
    if (!await confirm({ title: "Disconnect the vault?", text: "Nothing more syncs. Notes and notebooks stay where they are, in the vault and on the reMarkable.", action: "Disconnect", danger: true })) return;
    apiService.obsidianDisconnect().then(() => {
      toast.success("Disconnected");
      window.dispatchEvent(new CustomEvent("rmfakecloud:changed", { detail: { kind: "obsidian.disconnected" } }));
      load();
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
    if (await confirm({ title: "Delete for good?", text: "Anything removed is deleted at once, on the reMarkable and in the vault. There is no trash and no way to bring it back.", action: "Delete for good", danger: true })) {
      change({ deletions: { removal: "permanent", agreed: true } });
    }
  };
  const showTrash = () => setList({
    title: "Trash",
    text: `Notes removed from the vault, kept ${st.trashDays} days. Documents removed from the reMarkable are in the reMarkable's own trash.`,
    items: st.trash.filter((t) => t.where === "vault").map((t) => ({
      key: t.id, title: t.from, detail: `Removed ${ago(new Date(t.at * 1000).toISOString())}`,
      action: { label: "Restore", run: () => { setList(null); act({ type: "restore", id: t.id }); } },
    })),
    extra: { label: "Empty the trash now", run: async () => { if (await confirm({ title: "Empty the trash?", text: "Everything in it is deleted for good.", action: "Empty the trash", danger: true })) act({ type: "emptyTrash" }, "The trash is emptied"); } },
  });
  const showNotSynced = () => setList({
    title: "No longer synced",
    text: "Kept on one side after their copy was deleted on the other.",
    items: st.notSynced.map((n) => ({
      key: n.target, title: n.name,
      detail: n.kind === "note" ? "Its document was deleted on the reMarkable. The note is kept." : "Its notes were deleted in the vault. The notebook is kept on the reMarkable.",
      action: { label: "Sync again", run: () => { setList(null); act({ type: "resume", kind: n.kind, target: n.target }); } },
    })),
  });

  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          <h1>Obsidian</h1>
          <p>Notes from your vault arrive on the reMarkable as documents, in its folder named Obsidian; notebooks come back as notes in the vault's folder named reMarkable.</p>
        </div>
        <div className="actions">
          <button className="btn" onClick={() => act({ type: "sync" }, "Syncing now")}><Icon name="refresh" />Sync now</button>
        </div>
      </div>

      <div className={`ob-status ${mood}`} role="status">
        <div className="ob-status-head">
          <span className="dot" />
          <strong>{title}</strong>
          {st?.time && <span className="muted">Last report {ago(st.time)}{o.busy ? ", syncing now" : ""}</span>}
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
          </details>
        )}
      </div>

      {st?.waiting && (
        <div className="ob-alert" role="alert">
          <strong>{st.waiting.count} removals are waiting for you</strong>
          <p>This many at once can mean a fault, so nothing was removed. Allow it if you deleted or moved these yourself; if you did not, leave it: the list clears when the items are back.</p>
          <ul>{st.waiting.items.slice(0, 8).map((i) => <li key={i}>{i}</li>)}</ul>
          <button className="btn danger" onClick={() => act({ type: "allow", target: st.waiting.id }, "Allowed: they are removed at the next sync")}>Allow these removals</button>
        </div>
      )}

      {st?.conflicts?.length > 0 && (
        <div className="ob-alert" role="alert">
          <strong>{st.conflicts.length === 1 ? "1 note was changed in both places" : `${st.conflicts.length} notes were changed in both places`}</strong>
          <ul className="ob-list">
            {st.conflicts.map((c) => (
              <li key={c.id}>
                <span><strong>{c.note.split("/").pop().replace(/\.md$/, "")}</strong><small>{c.note.includes("/") ? c.note.slice(0, c.note.lastIndexOf("/")) : "Vault"}, {ago(new Date(c.at * 1000).toISOString())}</small></span>
                <button className="btn small" onClick={() => setCompare(c)}>Compare</button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {s && (
        <>
          <section className="section">
            <h2>What syncs</h2>
            <Toggle label="Pause everything" help="Nothing is sent or brought in until you turn this off. Use it while you reorganize folders." checked={s.paused} onChange={(v) => change({ paused: v })} />
            <h3>Send to the reMarkable</h3>
            <p className="muted">Notes in these vault folders arrive on the reMarkable as documents, in its folder named Obsidian. A subfolder follows its parent until you choose for it.</p>
            <Folders kind="send" rows={o.folders?.send} rootLabel="Notes in no folder" onChoose={(path, on) => run(apiService.obsidianFolder("send", path, on))} />
            <h3>Bring into the vault</h3>
            <p className="muted">Notebooks in these reMarkable folders become notes in the vault's folder named reMarkable. Switching a folder off moves its notes to the vault's trash.</p>
            <Folders kind="import" rows={o.folders?.import} rootLabel="Notebooks in no folder" onChoose={(path, on) => run(apiService.obsidianFolder("import", path, on))} />
          </section>

          <section className="section">
            <h2>Changed in both places</h2>
            <Choice label="When a note is changed on the reMarkable and in the vault" help="About changes made before the two could sync, for example while the reMarkable was offline. Asking keeps both versions for you to compare. Joining keeps both sets of changes when they are in different places." value={s.conflicts.mode} options={CONFLICT_MODES} onChange={(v) => change({ conflicts: { mode: v } })} />
          </section>

          <section className="section">
            <h2>Notes on the reMarkable</h2>
            <Choice label="Text size" help="Changing it redraws every sent note; a copy you wrote on is kept beside the new one." value={s.pdf.textSize} options={{ small: "Small", medium: "Medium", large: "Large" }} onChange={(v) => change({ pdf: { textSize: v } })} />
            <Toggle label="Bring handwriting back" help="Pages you write or highlight on come back as an ink note beside the original." checked={s.ink.bringBack} onChange={(v) => change({ ink: { bringBack: v } })} />
            {o.sent?.length > 0 && (
              <details className="ob-sent">
                <summary>Edit a note on the reMarkable ({o.sent.length} sent)</summary>
                <p className="muted">A sent note can become a notebook holding its text, which the reMarkable's keyboard can edit; what you type goes into the note. Tables, images and code show as a one-line stand-in and stay as they are.</p>
                <ul className="ob-list">
                  {o.sent.map((n) => (
                    <li key={n.note}>
                      <span><strong>{n.note.split("/").pop().replace(/\.md$/, "")}</strong><small>{n.path}{n.notebook ? ", open as a notebook" : ""}</small></span>
                      <button className="btn small" onClick={() => act({ type: "switch", target: n.note, to: n.notebook ? "pdf" : "notebook" })}>{n.notebook ? "Back to PDF" : "Edit as notebook"}</button>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </section>

          <section className="section">
            <h2>Notebooks in the vault</h2>
            <Toggle label="Let edits in the vault change the reMarkable" help="Editing the text of a page note changes the typed text on that reMarkable page too. Handwriting is never touched. A new note named like the next page (Page 05) becomes a new page." checked={s.notebooks.writeBack} onChange={(v) => change({ notebooks: { writeBack: v } })} />
            <Toggle label="Page images for typed pages" help="Each page note shows the page as an image above its text. Pages with handwriting always keep their image." checked={s.notebooks.pageImages} onChange={(v) => change({ notebooks: { pageImages: v } })} />
          </section>

          <section className="section">
            <h2>Removing</h2>
            <Choice label="When a copy is deleted" help="The document made from a note, or the notes made from a notebook." value={s.deletions.copyDeleted} options={{ keep: "Keep the original, stop syncing it", restore: "Bring the copy back", delete: "Delete the original too" }} onChange={(v) => change({ deletions: { copyDeleted: v } })} />
            <Choice label="What removing does" help={`On the reMarkable, removed documents go to its own trash. In the vault, removed notes go to the Trash folder inside reMarkable, emptied after ${st?.trashDays || 30} days.`} value={s.deletions.removal === "permanent" && s.deletions.agreed ? "permanent" : "trash"} options={{ trash: "Move to the trash", permanent: "Delete for good" }} onChange={choosePermanent} />
            {st && (
              <div className="ob-buttons">
                <button className="btn" onClick={showTrash}>Trash ({st.trash.filter((t) => t.where === "vault").length})</button>
                <button className="btn" onClick={showNotSynced}>No longer synced ({st.notSynced.length})</button>
              </div>
            )}
          </section>
        </>
      )}

      <section className="section">
        <h2>Switching on the reMarkable</h2>
        {o.switch && <SwitchSetup url={o.switch.url} />}
        <p className="muted">Without the patch, tag a sent document "Edit" on the reMarkable for a notebook, and remove the tag for the PDF.</p>
      </section>

      <section className="section">
        <h2>The vault</h2>
        <p>{o.vault.database} at {o.vault.address}{o.vault.encrypted ? ", end-to-end encrypted" : ""}{o.vault.hiddenPaths ? ", file names hidden" : ""}</p>
        <Heartbeat value={o.heartbeat} onSaved={load} />
        <p className="muted">Moving from the rMObsidian Server? Bring over its <code>state.json</code> once, before the first sync, so nothing is brought in or sent twice. Stop that server first.</p>
        <div className="ob-buttons">
          <button className="btn" disabled={busy} onClick={() => fileRef.current?.click()}>Bring over rMObsidian's state</button>
          <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={(e) => migrate(e.target.files[0])} />
          <button className="btn danger" onClick={disconnect}>Disconnect</button>
        </div>
      </section>

      {compare && <Compare conflict={compare} onClose={() => setCompare(null)} onSettle={(choice) => { const c = compare; setCompare(null); act({ type: "settle", id: c.id, choice }, "Settled"); }} />}
      {list && <ListDialog title={list.title} text={list.text} items={list.items} extra={list.extra} onClose={() => setList(null)} />}
    </div>
  );
}
