import { useCallback, useEffect, useRef, useState } from "react";
import { useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import { useAuthState } from "../common/useAuthContext";
import { logout } from "../common/actions";
import Icon from "../ui/Icon";
import Menu from "../ui/Menu";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago, fullDate, size } from "../ui/time";
import { BlockRow, Commands, Group, NavRow, Row, StateRow, Toggle, UpdateDot } from "../ui/integration";
import Select from "../ui/Select";

function UserDialog({ user, isMe, onClose, onSaved }) {
  const { dispatch } = useAuthState();
  const editing = !!user;
  const [form, setForm] = useState({ userid: user?.userid || "", email: user?.email || "", newPassword: "" });
  const [error, setError] = useState("");
  const set = (e) => setForm({ ...form, [e.target.name]: e.target.value });
  const save = async () => {
    if (!form.userid.trim()) return setError("Enter a user name.");
    if (!editing && !form.newPassword) return setError("Enter a password for the new user.");
    const renamed = editing && form.userid.trim() !== user.userid;
    if (renamed && !await confirm({
      title: `Rename ${user.userid} to ${form.userid.trim()}?`,
      text: isMe
        ? "You are signed out and sign in with the new name. Your documents and paired tablets stay as they are."
        : "They sign in with the new name from now on. Their documents and paired tablets stay as they are.",
      action: isMe ? "Rename and sign out" : "Rename user",
    })) return;
    try {
      if (editing) await apiService.updateuser({ userid: user.userid, newUserId: renamed ? form.userid.trim() : undefined, email: form.email, newPassword: form.newPassword });
      else await apiService.createuser(form);
      toast.success(editing ? `Saved ${form.userid}` : `Added ${form.userid}`);
      if (renamed && isMe) return logout(dispatch);
      onSaved();
    } catch (e) {
      setError(reason(e));
    }
  };
  return (
    <Dialog title={editing ? `Edit ${user.userid}` : "Add a user"} onClose={onClose} onSubmit={save}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn primary">{editing ? "Save changes" : "Add user"}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      <label className="field">
        <span>User name</span>
        <input type="text" name="userid" value={form.userid} onChange={set} autoFocus={!editing} autoComplete="off" />
        {editing && <small>{isMe ? "This is the name you sign in with." : "This is the name they sign in with."}</small>}
      </label>
      <label className="field">
        <span>Email</span>
        <input type="text" inputMode="email" name="email" value={form.email} onChange={set} autoComplete="off" />
        <small>Used as the sender when this person emails documents from the tablet.</small>
      </label>
      <label className="field">
        <span>{editing ? "New password" : "Password"}</span>
        <input type="password" name="newPassword" value={form.newPassword} onChange={set} autoComplete="new-password" />
        {editing && <small>Leave empty to keep the current password.</small>}
      </label>
    </Dialog>
  );
}

function Users() {
  const { state: { user: me } } = useAuthState();
  const [users, setUsers] = useState(null);
  const [dialog, setDialog] = useState(null);
  const load = useCallback(() => {
    apiService.getJson("users").then(setUsers).catch((e) => toast.error(`Could not load the users: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);

  const setAdmin = async (u, make) => {
    const q = make
      ? { title: `Make ${u.userid} an admin?`, text: "Admins can add and remove users and read the server log.", action: "Make admin" }
      : { title: `Remove the admin role from ${u.userid}?`, action: "Remove admin role" };
    if (!await confirm(q)) return;
    // the email travels along because the server keeps the fields it is sent
    apiService.updateuser({ userid: u.userid, email: u.email, isAdmin: make })
      .catch((e) => toast.error(`Could not change the role: ${reason(e)}`))
      .finally(load);
  };
  const remove = async (u) => {
    if (!await confirm({ title: `Delete ${u.userid}?`, text: "The account and all its documents on this server are deleted. This can not be undone.", action: "Delete user", danger: true })) return;
    apiService.deleteuser(u.userid)
      .then(() => toast.success(`Deleted ${u.userid}`))
      .catch((e) => toast.error(`Could not delete ${u.userid}: ${reason(e)}`))
      .finally(load);
  };

  return (
    <>
      <div className="actions" style={{ justifyContent: "flex-end", margin: "0.75rem 0" }}>
        <button className="btn primary" onClick={() => setDialog({})}><Icon name="plus" />Add user</button>
      </div>
      {users && (
        <table className="ruled">
          <thead><tr><th>User</th><th className="hide-small">Email</th><th>Role</th><th className="hide-small">Added</th><th /></tr></thead>
          <tbody>
            {users.map((u) => (
              <tr key={u.userid}>
                <td><span className="name-cell"><Icon name="user" /><span>{u.userid}</span></span></td>
                <td className="num hide-small">{u.email}</td>
                <td className="num">{u.isAdmin ? "Admin" : "User"}</td>
                <td className="num hide-small">{u.CreatedAt && !u.CreatedAt.startsWith("0001") ? new Date(u.CreatedAt).toLocaleDateString() : ""}</td>
                <td className="tight">
                  <Menu label={`Actions for ${u.userid}`} button={<Icon name="more" />} items={[
                    { label: "Edit", onClick: () => setDialog({ user: u }) },
                    u.userid !== me.UserID && (u.isAdmin
                      ? { label: "Remove admin role", onClick: () => setAdmin(u, false) }
                      : { label: "Make admin", onClick: () => setAdmin(u, true) }),
                    u.userid !== me.UserID && "-",
                    u.userid !== me.UserID && { label: "Delete user", danger: true, onClick: () => remove(u) },
                  ]} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {dialog && <UserDialog user={dialog.user} isMe={dialog.user?.userid === me.UserID} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); load(); }} />}
    </>
  );
}

// The newest lines of the server log (kept in memory by the server, gone after a restart).
function ServerLog() {
  const [lines, setLines] = useState(null);
  const [problemsOnly, setProblemsOnly] = useState(false);
  const load = useCallback(() => {
    apiService.serverLog().then(setLines).catch((e) => toast.error(`Could not load the log: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
  const shown = (lines || []).filter((l) => !problemsOnly || /level=(warning|error)/.test(l));
  // every line shown, to paste into a message or an issue
  const copy = () => navigator.clipboard.writeText(shown.join("\n"))
    .then(() => toast.success(`Copied ${shown.length} ${shown.length === 1 ? "line" : "lines"}`))
    .catch(() => toast.error("The browser did not allow copying. Select the log and copy it instead."));
  return (
    <>
      <div className="actions" style={{ margin: "0.75rem 0" }}>
        <label className="check" style={{ margin: 0, marginRight: "auto" }}>
          <input type="checkbox" checked={problemsOnly} onChange={(e) => setProblemsOnly(e.target.checked)} />Warnings and errors only
        </label>
        <button className="btn" onClick={copy} disabled={!shown.length}>Copy all</button>
        <button className="btn" onClick={load}><Icon name="refresh" />Refresh</button>
      </div>
      {lines && <pre className="log">{shown.length ? shown.join("\n") : problemsOnly ? "No warnings or errors since the server started." : "The log is empty."}</pre>}
      <p className="muted" style={{ marginTop: "0.5rem" }}>The newest 500 lines since the server started, as of {fullDate(Date.now())}.</p>
    </>
  );
}

// The files of a drop: every .template file in the folders dropped (at any depth), or the files themselves.
async function filesFromDrop(dataTransfer) {
  // the entries must be taken while the drop event runs
  const entries = [...(dataTransfer.items || [])].map((i) => (i.webkitGetAsEntry ? i.webkitGetAsEntry() : null)).filter(Boolean);
  if (!entries.length) return [...dataTransfer.files];
  const out = [];
  const walk = async (entry) => {
    if (entry.isFile) {
      if (entry.name.endsWith(".template")) out.push(await new Promise((ok, fail) => entry.file(ok, fail)));
    } else if (entry.isDirectory) {
      const reader = entry.createReader();
      // a folder is read in batches until an empty one
      for (;;) {
        const batch = await new Promise((ok, fail) => reader.readEntries(ok, fail));
        if (!batch.length) break;
        for (const b of batch) await walk(b);
      }
    }
  };
  for (const e of entries) await walk(e);
  return out;
}

// A template's folder: the first word of its name after the tablet's orientation mark ("P Lines medium" and
// "LS Lines small" are under Lines).
const templateFolder = (name) => name.replace(/^(P|LS)\s+/, "").split(/\s+/)[0] || name;
// A font's folder: the face it sets.
const fontFolder = (f) => f.face || "Not used";

// What a list holds, in folders that open: each folder's name and its items, sorted.
function folders(list, folderOf) {
  const out = {};
  for (const item of list) (out[folderOf(item)] ||= []).push(item);
  return Object.entries(out).sort(([a], [b]) => a.localeCompare(b, undefined, { sensitivity: "base" }));
}

// One folder of a list, opened: the way back, and its items.
function FolderHead({ title, folder, onBack }) {
  return (
    <div className="folder-head">
      <button type="button" className="btn quiet ob-back" onClick={onBack}><Icon name="left" />{title}</button>
      <h3><Icon name="folder" />{folder}</h3>
    </div>
  );
}

// The folders of a list, each a row that opens it.
function FolderRows({ heading, groups, what, onOpen }) {
  return (
    <Group heading={heading}>
      {groups.map(([name, items]) => (
        <NavRow key={name} icon="folder" name={name} desc={`${items.length} ${items.length === 1 ? what : `${what}s`}`} onOpen={() => onOpen(name)} />
      ))}
    </Group>
  );
}

// The tablet's page templates, which notebook pages are drawn over. The tablet does not sync them, so they are
// copied from it once and added here. They show in folders, by their kind.
function Templates({ folder, onFolder }) {
  const [data, setData] = useState(null);
  const [busy, setBusy] = useState(false);
  const input = useRef(null);
  const load = useCallback(() => {
    apiService.listTemplates().then(setData).catch((e) => toast.error(`Could not load the templates: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
  const add = async (files) => {
    if (!files.length) return;
    setBusy(true);
    try {
      const res = await apiService.uploadTemplates(files);
      if (res.saved.length) toast.success(`Added ${res.saved.length} ${res.saved.length === 1 ? "template" : "templates"}`);
      for (const f of res.refused) toast.error(`${f.file}: ${f.reason}`);
    } catch (e) {
      toast.error(`Could not add the templates: ${reason(e)}`);
    }
    setBusy(false);
    load();
  };
  const remove = async (name) => {
    if (!await confirm({ title: `Remove "${name}"?`, text: "Pages that use it are drawn without it until it is added again.", action: "Remove", danger: true })) return;
    apiService.deleteTemplate(name).then(() => { toast.success("Removed"); load(); }).catch((e) => toast.error(`Could not remove it: ${reason(e)}`));
  };
  const list = data?.templates || [];
  const groups = folders(list, (t) => templateFolder(t.name));
  const shown = groups.find(([name]) => name === folder);
  // a folder that was emptied closes
  useEffect(() => { if (data && folder && !shown) onFolder(null); }, [data, folder, shown, onFolder]);
  const [over, setOver] = useState(false);
  const drop = async (e) => {
    e.preventDefault();
    setOver(false);
    const files = await filesFromDrop(e.dataTransfer);
    if (!files.length) return toast.error("There are no .template files in what was dropped.");
    add(files);
  };
  return (
    <div className={`template-drop ${over ? "over" : ""}`} onDragOver={(e) => { e.preventDefault(); setOver(true); }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOver(false); }} onDrop={drop}>
      <div className="actions" style={{ margin: "0.75rem 0" }}>
        <p className="muted" style={{ margin: 0, marginRight: "auto", maxWidth: "46rem" }}>
          Notebook pages are drawn over their template. Fetch them from a linked tablet above, or add your own.
        </p>
        <button className="btn primary" onClick={() => input.current.click()} disabled={busy}><Icon name="upload" />Add templates</button>
        <input ref={input} type="file" accept=".template" multiple hidden onChange={(e) => { add(Array.from(e.target.files)); e.target.value = ""; }} />
      </div>
      {data && (list.length === 0
        ? <div className="empty"><strong>No templates added yet</strong>Pages that use other templates are drawn on blank paper.</div>
        : !shown
          ? <FolderRows heading={`${list.length} ${list.length === 1 ? "template" : "templates"}`} groups={groups} what="template" onOpen={onFolder} />
          : (
          <>
          <FolderHead title="Page templates" folder={folder} onBack={() => onFolder(null)} />
          <table className="ruled">
            <thead><tr><th>{shown[1].length} {shown[1].length === 1 ? "template" : "templates"}</th><th className="hide-small">Size</th><th /></tr></thead>
            <tbody>
              {shown[1].map((t) => (
                <tr key={t.name}>
                  <td><span className="name-cell"><Icon name="notebook" /><span>{t.name}</span></span></td>
                  <td className="num hide-small">{size(t.size)}</td>
                  <td className="tight"><button className="btn" onClick={() => remove(t.name)} aria-label={`Remove ${t.name}`}>Remove</button></td>
                </tr>
              ))}
            </tbody>
          </table>
          </>
        ))}
      {over && <div className="drop-hint" role="status">Drop to add the templates in it</div>}
    </div>
  );
}

// The fonts typed text is set in: the free fonts that come with the server, or the owner's own copies of the
// reMarkable's, added here. A font is used from the next PDF on. They show in folders, by the face they set.
function Fonts({ folder, onFolder }) {
  const [data, setData] = useState(null);
  const [busy, setBusy] = useState(false);
  const [over, setOver] = useState(false);
  const input = useRef(null);
  const load = useCallback(() => {
    apiService.listFonts().then(setData).catch((e) => toast.error(`Could not load the fonts: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
  const add = async (files) => {
    if (!files.length) return;
    setBusy(true);
    try {
      const res = await apiService.uploadFonts(files);
      if (res.saved.length) toast.success(`Added ${res.saved.length} ${res.saved.length === 1 ? "font" : "fonts"}`);
      for (const f of res.refused) toast.error(`${f.file}: ${f.reason}`);
    } catch (e) {
      toast.error(`Could not add the fonts: ${reason(e)}`);
    }
    setBusy(false);
    load();
  };
  const remove = async (file) => {
    if (!await confirm({ title: `Remove "${file}"?`, text: "Typed text is set in the free font in its place.", action: "Remove", danger: true })) return;
    apiService.deleteFont(file).then(() => { toast.success("Removed"); load(); }).catch((e) => toast.error(`Could not remove it: ${reason(e)}`));
  };
  const drop = (e) => {
    e.preventDefault();
    setOver(false);
    const files = Array.from(e.dataTransfer.files).filter((f) => FONT_FILE.test(f.name));
    if (!files.length) return toast.error("There are no .ttf, .otf or .ttc files in what was dropped.");
    add(files);
  };
  const list = data?.files || [];
  const groups = folders(list, fontFolder);
  const shown = groups.find(([name]) => name === folder);
  useEffect(() => { if (data && folder && !shown) onFolder(null); }, [data, folder, shown, onFolder]);
  return (
    <div className={`template-drop font-drop ${over ? "over" : ""}`} onDragOver={(e) => { e.preventDefault(); setOver(true); }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setOver(false); }} onDrop={drop}>
      <div className="actions" style={{ margin: "0.75rem 0" }}>
        <p className="muted" style={{ margin: 0, marginRight: "auto", maxWidth: "46rem" }}>
          Typed text in PDFs is set in free fonts close to the reMarkable's. Fetch the tablet's own from a linked
          tablet above, or add your own.
        </p>
        <button className="btn primary" onClick={() => input.current.click()} disabled={busy}><Icon name="upload" />Add fonts</button>
        <input ref={input} type="file" accept=".ttf,.otf,.ttc" multiple hidden onChange={(e) => { add(Array.from(e.target.files)); e.target.value = ""; }} />
      </div>
      {data && (list.length === 0
        ? <div className="empty"><strong>No fonts of your own</strong>Typed text is set in the free fonts.</div>
        : !shown
          ? <FolderRows heading={`${list.length} ${list.length === 1 ? "file" : "files"}`} groups={groups} what="file" onOpen={onFolder} />
          : (
          <>
          <FolderHead title="Fonts" folder={folder} onBack={() => onFolder(null)} />
          <table className="ruled">
            <thead><tr><th>{shown[1].length} {shown[1].length === 1 ? "file" : "files"}</th><th>Sets</th><th /></tr></thead>
            <tbody>
              {shown[1].map((f) => (
                <tr key={f.file}>
                  <td><span className="name-cell"><Icon name="doc" /><span>{f.file}</span></span></td>
                  <td className={f.face ? "" : "muted"}>{f.face || "Not used"}</td>
                  <td className="tight"><button className="btn" onClick={() => remove(f.file)} aria-label={`Remove ${f.file}`}>Remove</button></td>
                </tr>
              ))}
            </tbody>
          </table>
          </>
        ))}
      {data && <p className="muted">Kept in <code>{data.folder}</code>.</p>}
      {over && <div className="drop-hint" role="status">Drop to add the fonts</div>}
    </div>
  );
}

const FONT_FILE = /\.(ttf|otf|ttc)$/i;

// What the server holds of a tablet's templates or fonts: fetched for its software (green), fetched from an older
// software (yellow), or none yet (yellow). `held` counts what the server has, whoever added it.
function fetched({ name, fetched: got, held, stale }) {
  const have = !stale && (got || held > 0);
  const what = name.toLowerCase();
  return {
    name,
    have,
    desc: stale ? "The tablet's OS changed." : held > 0 ? `${held} ${held === 1 ? what.replace(/s$/, "") : what}.` : have ? "" : `Copies the tablet's ${what} here.`,
    tone: stale || !have ? "warn" : "good",
    word: stale ? "Outdated" : have ? "On the server" : "Not fetched",
  };
}

// Templates and fonts copied from a linked tablet. They serve every tablet and every account of this server, so
// they are fetched here and not on one tablet's page; with several tablets linked, the one to read is chosen.
function FromTablet({ onFetched }) {
  const [links, setLinks] = useState(null);
  const [names, setNames] = useState({});
  const [chosen, setChosen] = useState("");
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => {
    apiService.listTabletLinks().then((r) => setLinks(r.links.filter((l) => l.linked && !l.unpaired))).catch(() => setLinks([]));
    apiService.listDevices().then((d) => setNames(Object.fromEntries(d.map((x) => [x.id, x.name || x.id])))).catch(() => {});
  }, []);
  useEffect(load, [load]);
  if (!links) return null;
  if (!links.length) {
    return <Group heading="From a tablet"><Row name="No tablet is linked" desc="Link one under Devices to fetch its templates and fonts." /></Group>;
  }
  const link = links.find((l) => l.device === chosen) || links[0];
  const run = async (action, what, title, text) => {
    if (!await confirm({ title, text, action: "Fetch" })) return;
    setBusy(true);
    toast.info(`Fetching ${what}, this takes a minute`);
    apiService.runTabletAction(link.device, action)
      .then((r) => {
        if (r.saved.length) toast.success(`Fetched ${r.saved.length} ${r.saved.length === 1 ? what.replace(/s$/, "") : what}`);
        else toast.error(`The tablet has no ${what} to fetch`);
        for (const f of r.refused || []) toast.error(`${f.file}: ${f.reason}`);
      })
      .catch((e) => toast.error(reason(e)))
      .finally(() => { setBusy(false); load(); onFetched(); });
  };
  // fetching the templates may write on the tablet: its plan says so before it runs
  const templates = async () => {
    let plan;
    try {
      plan = await apiService.tabletActionPlan(link.device, "fetch-templates");
    } catch (e) {
      return toast.error(reason(e));
    }
    const writes = plan.steps.filter((s) => s.kind === "write").map((s) => s.path);
    return run("fetch-templates", "templates", "Fetch templates?", writes.length ? `Also changes ${writes.join(", ")} on the tablet.` : "Copies the tablet's templates here. Nothing on the tablet changes.");
  };
  const fonts = () => run("fetch-fonts", "fonts", "Fetch fonts?", "Copies the tablet's fonts here. Nothing on the tablet changes.");
  const rows = [
    [fetched({ name: "Templates", fetched: link.templatesFetched, held: link.templatesHeld, stale: link.templatesStale }), templates],
    [fetched({ name: "Fonts", fetched: link.fontsFetched, held: link.fontsHeld, stale: link.fontsStale }), fonts],
  ];
  return (
    <Group heading="From a tablet">
      {links.length > 1 && (
        <Row name="Tablet" desc="The tablet to fetch from.">
          <Select label="Tablet" value={link.device} options={links.map((l) => ({ value: l.device, label: names[l.device] || l.device }))} onChange={setChosen} />
        </Row>
      )}
      {rows.map(([row, fetch]) => (
        <StateRow key={row.name} name={row.name} desc={row.desc} tone={row.tone} word={row.word}>
          <button className={`btn${row.have ? " small quiet" : ""}`} disabled={busy} onClick={fetch} aria-label={`${row.have ? "Fetch again" : "Fetch"}: ${row.name.toLowerCase()}`}>{row.have ? "Fetch again" : "Fetch"}</button>
        </StateRow>
      ))}
    </Group>
  );
}

// One tab for what the server draws documents with: fetched from a tablet, or added by hand. The templates and the
// fonts each show as folders that open; a folder that is emptied closes.
function FontsAndTemplates() {
  // counts up after a fetch, so both lists are read again
  const [fetches, setFetches] = useState(0);
  const [openTemplates, setOpenTemplates] = useState(null);
  const [openFonts, setOpenFonts] = useState(null);
  return (
    <>
      <div className="ob"><FromTablet onFetched={() => setFetches((n) => n + 1)} /></div>
      <h2 style={{ margin: "1.5rem 0 0" }}>Page templates</h2>
      <div className="ob"><Templates key={`t${fetches}`} folder={openTemplates} onFolder={setOpenTemplates} /></div>
      <h2 style={{ margin: "1.5rem 0 0" }}>Fonts</h2>
      <div className="ob"><Fonts key={`f${fetches}`} folder={openFonts} onFolder={setOpenFonts} /></div>
    </>
  );
}

// The server's own update check: the version that runs, when it was last checked, a newer one with the commands that
// install it on the host, and the switch for the daily check. The server never updates itself.
function Updates() {
  const [u, setU] = useState(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => { apiService.updates().then(setU).catch(() => setU(null)); }, []);
  if (!u) return null;
  const done = (r) => { setU(r); window.dispatchEvent(new Event("rm-updates")); };
  const checkNow = () => {
    setBusy(true);
    apiService.checkUpdates()
      .then((r) => { done(r); if (!r.available) toast.success("This is the latest version"); })
      .catch((e) => toast.error(reason(e)))
      .finally(() => setBusy(false));
  };
  const checked = u.checkedAt ? `Checked ${ago(new Date(u.checkedAt * 1000).toISOString())}.` : "Not checked yet.";
  return (
    <Group heading="Updates">
      <Row name={u.available ? <>Update available: {u.available}<UpdateDot /></> : `Version ${u.running}`} desc={u.available ? `Running ${u.running}. ${checked}` : checked}>
        <button type="button" className="btn" disabled={busy} onClick={checkNow}>Check for updates</button>
      </Row>
      {u.available && (
        <BlockRow name="Install it" desc="On the host, in the folder of the compose file.">
          <Commands text={u.commands.join("\n")} label="Commands to update" where="" />
        </BlockRow>
      )}
      <Toggle label="Check automatically" help="About once a day. Sends nothing about this server." checked={u.auto}
        onChange={(auto) => apiService.autoUpdates(auto).then(done).catch((e) => toast.error(reason(e)))} />
    </Group>
  );
}

const TABS = [["users", "Users"], ["fonts", "Fonts and templates"], ["updates", "Updates"], ["log", "Server log"]];

export default function Admin() {
  // the tab is in the address (#updates), so the sidebar's "Update available" line opens the right one
  const { hash } = useLocation();
  const history = useHistory();
  const tab = TABS.some(([id]) => id === hash.slice(1)) ? hash.slice(1) : "users";
  return (
    <div className="page">
      <div className="page-head"><div><h1>Users and server</h1></div></div>
      <div className="tabs" role="tablist">
        {TABS.map(([id, name]) => (
          <button key={id} role="tab" aria-selected={tab === id} onClick={() => history.replace(id === "users" ? "/admin" : `/admin#${id}`)}>{name}</button>
        ))}
      </div>
      {tab === "users" ? <Users /> : tab === "fonts" ? <FontsAndTemplates /> : tab === "updates" ? <div className="ob"><Updates /></div> : <ServerLog />}
    </div>
  );
}
