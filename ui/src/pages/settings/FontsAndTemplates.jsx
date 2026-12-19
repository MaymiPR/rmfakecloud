import { useCallback, useEffect, useRef, useState } from "react";
import apiService from "../../services/api.service";
import Icon from "../../ui/Icon";
import { confirm } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { size } from "../../ui/time";
import { Group, NavRow, Row, StateRow } from "../../ui/integration";
import Select from "../../ui/Select";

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

// A list's own folder, opened: the way back to the tab, and its name.
function FolderHead({ title, onBack }) {
  return (
    <div className="folder-head">
      <button type="button" className="btn quiet ob-back" onClick={onBack}><Icon name="left" />Fonts and templates</button>
      <h3><Icon name="folder" />{title}</h3>
    </div>
  );
}

// A list longer than this gets a filter box.
const FILTER_FROM = 12;
const byName = (key) => (a, b) => a[key].localeCompare(b[key], undefined, { sensitivity: "base", numeric: true });
const matching = (list, key, q) => list.filter((x) => x[key].toLowerCase().includes(q.trim().toLowerCase())).sort(byName(key));
const counted = (n, one, many) => `${n} ${n === 1 ? one : many}`;

// The tablet's page templates, which notebook pages are drawn over. The tablet does not sync them, so they are
// copied from it once and added here. Closed, the list is one folder row with its count; open, its whole list.
function Templates({ open, onOpen, onBack }) {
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
  const [filter, setFilter] = useState("");
  const shown = matching(list, "name", filter);
  const [over, setOver] = useState(false);
  const drop = async (e) => {
    e.preventDefault();
    setOver(false);
    const files = await filesFromDrop(e.dataTransfer);
    if (!files.length) return toast.error("There are no .template files in what was dropped.");
    add(files);
  };
  if (!open) {
    return <NavRow icon="folder" name="Page templates" desc={data ? counted(list.length, "template", "templates") : "Reading..."} onOpen={onOpen} />;
  }
  return (
    <>
    <FolderHead title="Page templates" onBack={onBack} />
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
        : (
          <>
          {list.length > FILTER_FROM && <input className="mods-search" type="search" placeholder="Filter" aria-label="Filter the templates" value={filter} onChange={(e) => setFilter(e.target.value)} />}
          <table className="ruled">
            <thead><tr><th>{filter.trim() ? `${shown.length} of ${list.length}` : counted(list.length, "template", "templates")}</th><th className="hide-small">Size</th><th /></tr></thead>
            <tbody>
              {shown.map((t) => (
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
    </>
  );
}

// The fonts typed text is set in: the free fonts that come with the server, or the owner's own copies of the
// reMarkable's, added here. A font is used from the next PDF on. Closed, the list is one folder row with its count;
// open, its whole list.
function Fonts({ open, onOpen, onBack }) {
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
  const [filter, setFilter] = useState("");
  const shown = matching(list, "file", filter);
  if (!open) {
    return <NavRow icon="folder" name="Fonts" desc={data ? (list.length ? counted(list.length, "file", "files") : "The free fonts") : "Reading..."} onOpen={onOpen} />;
  }
  return (
    <>
    <FolderHead title="Fonts" onBack={onBack} />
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
        : (
          <>
          {list.length > FILTER_FROM && <input className="mods-search" type="search" placeholder="Filter" aria-label="Filter the fonts" value={filter} onChange={(e) => setFilter(e.target.value)} />}
          <table className="ruled">
            <thead><tr><th>{filter.trim() ? `${shown.length} of ${list.length}` : counted(list.length, "file", "files")}</th><th>Sets</th><th /></tr></thead>
            <tbody>
              {shown.map((f) => (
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
    </>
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
    desc: stale ? "The tablet's software changed." : held > 0 ? `${held} ${held === 1 ? what.replace(/s$/, "") : what}.` : have ? "" : `Copies the tablet's ${what} here.`,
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
// fonts are two folders, closed until one is opened to its whole list.
export function FontsAndTemplates() {
  // counts up after a fetch, so both lists are read again
  const [fetches, setFetches] = useState(0);
  const [open, setOpen] = useState(null);
  const back = () => setOpen(null);
  if (open === "templates") return <div className="ob"><Templates open onBack={back} /></div>;
  if (open === "fonts") return <div className="ob"><Fonts open onBack={back} /></div>;
  return (
    <div className="ob">
      <FromTablet onFetched={() => setFetches((n) => n + 1)} />
      <Group heading="On this server">
        <Templates key={`t${fetches}`} onOpen={() => setOpen("templates")} />
        <Fonts key={`f${fetches}`} onOpen={() => setOpen("fonts")} />
      </Group>
    </div>
  );
}
