import { useCallback, useEffect, useMemo, useState } from "react";
import { Redirect, useHistory, useLocation, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago, size } from "../ui/time";
import { useTabletBusy } from "../ui/tabletBusy";
import { Choice, Group, IntegrationPage, NavRow, NotConnected, Row, StateRow, StatusCard, Toggle } from "../ui/integration";
import { modsState } from "./integrationStates";

// The package manager, opened from its row in Integrations: Vellum's mods and this server's own Home cloud pieces for
// a linked tablet, in two folders (Discover, with its filters, and Upgrades). Every action shows what it does, with
// its dependencies, before it runs.

const VIEWS = {
  discover: "Discover",
  upgrades: "Upgrades",
};

// each state a word with its colour: grey, green, yellow, red
const STATES = {
  none: ["unknown", "Not installed"],
  installed: ["good", "Installed"],
  update: ["warn", "Update available"],
  changed: ["bad", "Changed on the tablet"],
  unknown: ["unknown", "Not read yet"],
  unavailable: ["unknown", "Not offered here"],
};

const VERBS = { add: "Install", remove: "Remove", upgrade: "Upgrade" };

// the filters before Vellum's categories: reManager's three, then Installed and this server's own pieces
const FILTERS = { overview: "Overview", all: "All", starred: "Starred", installed: "Installed" };
const OVERVIEW_ROWS = 8;
const HOMECLOUD = "homecloud";
// a developer's filter in the address: dev:NAME
const DEV = "dev:";

// reManager's orders, from Vellum's own stats and metadata
const SORTS = { popular: "Popular", downloads: "Downloads", added: "Added", recent: "Updated", name: "Name" };
const byTime = (key) => (a, b) => String(b[key] || "").localeCompare(String(a[key] || ""));
const SORT = {
  popular: (a, b) => (b.downloads || 0) - (a.downloads || 0),
  downloads: (a, b) => (b.downloadsAll || 0) - (a.downloadsAll || 0),
  added: (a, b) => byTime("firstReleased")(a, b) || (b.added || 0) - (a.added || 0),
  recent: byTime("released"),
  name: (a, b) => shownName(a).localeCompare(shownName(b)),
};
const isOld = (r) => r.status === "unmaintained" || r.status === "deprecated";
const onTablet = (r) => !["none", "unknown", "unavailable"].includes(r.state);
// a time of the day, as this browser writes it
const clock = (at) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
// a removal's names in a sentence
const named = (names) => (names.length <= 3 ? names.join(", ") : `${names.length} packages`);

// a category's slug as a word: "ui" and "os" in capitals, the others with a capital first
const label = (slug) => (["ui", "os"].includes(slug) ? slug.toUpperCase() : slug.charAt(0).toUpperCase() + slug.slice(1).replace(/-/g, " "));
const isItem = (r) => r.source === HOMECLOUD;
// The package manager lists Vellum's packages only: this server's own pieces are installed from the tablet's page
// (Devices, Interface, Optional pieces), and only triple-tap is still offered here with a first mod.
const vellumRows = (tablet) => tablet.rows.filter((r) => !isItem(r));
function shownName(r) { return r.title || r.name; }
// a row that can be chosen in Discover: not on the tablet yet (or an item with an update), and fit for it
const choosable = (r) => r.fits && (r.state === "none" || (isItem(r) && r.state === "update"));
// a row that can be chosen for removal: one of Vellum's packages on the tablet that is not part of Vellum
const removable = (r) => !isItem(r) && onTablet(r) && !r.kept;

// one line under a package's name
function detail(r) {
  const parts = [r.description];
  if (r.status === "unmaintained") parts.unshift("Unmaintained.");
  if (r.status === "deprecated") parts.unshift("Deprecated.");
  if (r.author) parts.push(`By ${r.author}.`);
  if (r.state === "update") parts.push(`${r.installed} to ${r.version}.`);
  else if (r.installed) parts.push(`Version ${r.installed}.`);
  else if (r.version) parts.push(`Version ${r.version}.`);
  if (r.license) parts.push(r.license + ".");
  if (r.needs.length) parts.push(`Needs ${r.needs.join(", ")}.`);
  if (r.notWith.length) parts.push(`Not with ${r.notWith.join(", ")}.`);
  if (!r.fits && r.why) parts.push(`Not for this tablet: ${r.why}.`);
  return parts.join(" ");
}

const stepLine = (s) => {
  const word = { add: "Installs", upgrade: "Upgrades", remove: "Removes", auto: "Adds" }[s.verb];
  const version = s.verb === "upgrade" ? `${s.from} to ${s.to}` : s.to || s.from;
  return <li key={s.verb + s.name}><b>{word} {s.name}</b> {version}{s.why && <span className="muted">, {s.why}</span>}</li>;
};

// What one action does (a removal, an upgrade), from the server's plan, to confirm.
// A removal may name several packages (a,b,c): one plan, one confirmation, one run. When the tablet's start guard holds
// it back, the dialog says when to try again and offers to run it then.
function PlanDialog({ ask, onClose, onDone, device, clearAt }) {
  const [plan, setPlan] = useState(null);
  const [error, setError] = useState("");
  const [running, setRunning] = useState(false);
  const [held, setHeld] = useState(null);
  useEffect(() => {
    apiService.modsPlan(device, ask.verb, ask.name).then(setPlan).catch((e) => setError(reason(e)));
  }, [device, ask]);
  const names = ask.name.split(",");
  const title = ask.name === "all" ? "Update all?" : `${VERBS[ask.verb]} ${named(names)}?`;
  const run = async () => {
    setRunning(true);
    try {
      const r = await apiService.modsRun(device, ask.verb, ask.name);
      // Run it then only where the server can wait for the tablet's guard; else the error says when to try again
      if (r.held && r.held.names.length && r.held.queueable) {
        setError(r.error);
        setHeld(r);
        setRunning(false);
        return;
      }
      if (r.ok) toast.success(ask.name === "all" ? "Updated" : `${named(names)}: done`);
      else toast.error(r.error);
      onDone(r);
    } catch (e) {
      setError(reason(e));
      setRunning(false);
    }
  };
  const runThen = async () => {
    setRunning(true);
    try {
      const q = await apiService.modsQueue(device, held.held.verb, held.held.names, held.held.seconds);
      toast.success(`${VERBS[q.verb]} ${named(q.names)} runs at ${clock(q.at)}`);
      onDone(held);
    } catch (e) {
      setError(reason(e));
      setRunning(false);
    }
  };
  const blocked = !plan || plan.problems.length > 0;
  const waiting = clearAt && new Date(clearAt) > new Date();
  if (held) {
    return (
      <Dialog title={title} onClose={() => onDone(held)} onSubmit={runThen}
        footer={<>
          <button type="button" className="btn" onClick={() => onDone(held)}>Cancel</button>
          <button type="submit" className="btn primary" disabled={running}>Run it then</button>
        </>}>
        <div className="notice" role="alert">{error}</div>
        <p className="muted">Run it then runs {named(held.held.names)} at {clock(Date.now() + (held.held.seconds + 20) * 1000)}, unless you cancel it first. The tablet's interface stops then while Vellum works, and starts again. It waits on this server: a restart of the server drops it.</p>
      </Dialog>
    );
  }
  return (
    <Dialog title={title} onClose={onClose} onSubmit={blocked ? undefined : run}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className={`btn primary${ask.verb === "remove" ? " danger" : ""}`} disabled={blocked || running}>{running ? "Working..." : ask.name === "all" ? "Update all" : VERBS[ask.verb]}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      {waiting && <div className="notice">The tablet's interface was started several times in the last 10 minutes: the tablet holds Vellum back until {clock(clearAt)}.</div>}
      {!plan && !error && <p className="muted">Reading the tablet...</p>}
      {plan && (
        <>
          {plan.problems.map((p) => <div key={p} className="notice error">{p}</div>)}
          {plan.steps.length > 0 && <ul className="mods-plan">{plan.steps.map(stepLine)}</ul>}
          {plan.notes.map((n) => <p key={n} className="muted">{n}</p>)}
        </>
      )}
    </Dialog>
  );
}

// What installing the chosen names does, Vellum's packages and Home cloud pieces together, to confirm; then each
// runs in order: Vellum's packages first, then the pieces.
export function SelectionDialog({ names, device, onClose, onDone }) {
  const [sel, setSel] = useState(null);
  const [error, setError] = useState("");
  const [tripletap, setTripletap] = useState(true);
  const [running, setRunning] = useState("");
  // how the run ended, said in the dialog until it is closed
  const [ended, setEnded] = useState(null);
  useEffect(() => {
    apiService.modsSelection(device, names).then(setSel).catch((e) => setError(reason(e)));
  }, [device, names]);
  const run = async () => {
    const result = { ok: true, restart: false, ui: "", said: true };
    const installed = [];
    try {
      if (sel.offerTripletap) await apiService.modsOffer(device, tripletap);
      for (const name of sel.vellum) {
        setRunning(`Installing ${name}...`);
        try {
          const r = await apiService.modsRun(device, "add", name);
          if (r.ui) result.ui = r.ui;
          if (!r.ok) throw new Error(r.error);
          result.restart = result.restart || r.restart;
          installed.push(name);
        } catch (e) {
          // brought in by a package before it in this plan
          if (!/ is installed$/.test(reason(e))) throw e;
        }
      }
      const items = sel.offerTripletap && tripletap ? [...sel.items, { name: "homecloud-tripletap", title: "Triple-tap", install: "install-tripletap" }] : sel.items;
      for (const it of items) {
        setRunning(`Installing ${it.title}...`);
        await apiService.runTabletAction(device, it.install);
        installed.push(it.title);
        result.ui = "started";
      }
    } catch (e) {
      result.ok = false;
      result.error = reason(e);
    }
    setRunning("");
    setEnded({ ...result, installed });
  };
  // what happened to the tablet's interface, in a sentence
  const after = (r) => {
    if (r.ui === "down") return "The tablet's interface did not start again: restart it from the tablet's page.";
    if (r.ui === "held") return "The tablet's interface was not started again, as it was started too often lately: start it from the tablet's page later.";
    if (r.ui === "started" || r.ui === "restored") return "The tablet's interface was started again.";
    if (r.restart) return "The interface was not restarted: restart it from the tablet's page to load them.";
    return "The interface was not restarted.";
  };
  if (ended) {
    const what = ended.installed.length ? `Installed ${named(ended.installed)}.` : "Nothing was installed.";
    return (
      <Dialog title={ended.ok ? "Installed" : "Not all installed"} onClose={() => onDone(ended)}
        footer={<button type="button" className="btn primary" onClick={() => onDone(ended)}>Close</button>}>
        {ended.error && <div className="notice error" role="alert">{ended.error}</div>}
        <p role="status">{what} {after(ended)}</p>
      </Dialog>
    );
  }
  const blocked = !sel || sel.problems.length > 0 || !!running;
  const count = sel ? sel.vellum.length + sel.items.length : 0;
  return (
    <Dialog title={names.length === 1 ? `Install ${names[0]}?` : `Install ${names.length} packages?`} onClose={running ? () => {} : onClose} onSubmit={blocked ? undefined : run}
      footer={<>
        <button type="button" className="btn" onClick={onClose} disabled={!!running}>Cancel</button>
        <button type="submit" className="btn primary" disabled={blocked}>{running || "Install"}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
      {!sel && !error && <p className="muted">Reading the tablet...</p>}
      {sel && (
        <>
          {sel.problems.map((p) => <div key={p} className="notice error">{p}</div>)}
          {sel.steps.length > 0 && <ul className="mods-plan">{sel.steps.map(stepLine)}</ul>}
          {sel.items.length > 0 && <ul className="mods-plan mods-items">{sel.items.map((i) => <li key={i.name}><b>Installs {i.title}</b><span className="muted">, from this server</span></li>)}</ul>}
          {sel.offerTripletap && (
            <label className="check mods-offer">
              <input type="checkbox" checked={tripletap} onChange={(e) => setTripletap(e.target.checked)} />
              <span><b>Also install triple-tap</b><span className="muted"> Brings the mods back after a restart: press the power button three times.</span></span>
            </label>
          )}
          {sel.notes.map((n) => <p key={n} className="muted">{n}</p>)}
          {count > 0 && <p className="muted">{sel.items.length > 0 || (sel.offerTripletap && tripletap)
            ? "The tablet's interface restarts to load them."
            : sel.restart
              ? "The interface keeps running: restart it from the tablet's page afterwards to load them."
              : "The interface keeps running."}</p>}
        </>
      )}
    </Dialog>
  );
}

const day = (t) => (t ? new Date(t).toLocaleDateString() : "");
const count = (n) => (n ? n.toLocaleString() : "");
// a version's tablets in words: all of them, the ones it is for, or the ones it is not for
const models = (v) => (v.models.length ? v.models.join(", ") : v.notModels.length ? `Not the ${v.notModels.join(" or ")}` : "All");

// A README or changelog, as the server read and rendered it: its HTML is the server's own, from a fixed set of tags
// with every text escaped, and its pictures come through this server. One kept elsewhere is only a link.
function PackageText({ device, name, kind, text }) {
  const [html, setHtml] = useState(null);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!text.shown) return;
    apiService.modsPackageText(device, name, kind).then((t) => setHtml(t.html)).catch((e) => setError(reason(e)));
  }, [device, name, kind, text.shown]);
  const link = text.link && <p className="muted">Read it at <a href={text.link} target="_blank" rel="noopener noreferrer">{new URL(text.link).host}</a>.</p>;
  if (!text.shown) return link;
  if (error) return <><div className="notice error" role="alert">{error}</div>{link}</>;
  if (html === null) return <p className="muted">Reading...</p>;
  return <div className="mods-readme" dangerouslySetInnerHTML={{ __html: html }} />;
}

// an address the page links to: http or https only
const web = (u) => /^https?:\/\//i.test(u || "");

const PREVIEW_TABS = { readme: "Readme", changelog: "Changelog", about: "About" };

// A package's preview, opened from its name: its README and changelog as this server read them, what the list's row
// has, and from the server every version in Vellum's signed index with the software and models it needs and whether
// it fits this tablet. The browser asks this server only.
function PreviewDialog({ r, device, onClose, onInstall, onAsk, busy }) {
  const [p, setP] = useState(null);
  const [error, setError] = useState("");
  const [tab, setTab] = useState("");
  useEffect(() => {
    apiService.modsPackage(device, r.name).then((x) => { setP(x); setTab((t) => t || (x.readme.link ? "readme" : "about")); }).catch((e) => { setError(reason(e)); setTab("about"); });
  }, [device, r.name]);
  const tabs = Object.entries(PREVIEW_TABS).filter(([id]) => id === "about" || p?.[id]?.link);
  const fit = p?.versions.find((v) => v.fits);
  const facts = [
    ["Version", r.state === "update" ? `${r.installed}, ${r.version} available` : r.installed || r.version],
    ["Developer", r.author],
    ["Kept in Vellum by", p?.maintainer],
    ["Licence", r.license],
    ["Categories", (r.categories || []).map(label).join(", ")],
    ["Size", size(r.size)],
    ["Released", day(r.released)],
    ["First released", day(r.firstReleased)],
    ["Downloads", r.downloads || r.downloadsAll ? `${count(r.downloads) || 0} in 30 days, ${count(r.downloadsAll) || 0} in all` : ""],
    ["Needs", r.needs.join(", ")],
    ["Not with", r.notWith.join(", ")],
  ].filter(([, v]) => v);
  const remove = !isItem(r) && onTablet(r) && !r.kept;
  return (
    <Dialog wide title={shownName(r)} onClose={onClose}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Close</button>
        {remove && <button type="button" className="btn danger" disabled={busy} onClick={() => { onClose(); onAsk({ verb: "remove", name: r.name }); }}>Remove</button>}
        {choosable(r) && <button type="button" className="btn primary" disabled={busy} onClick={() => { onClose(); onInstall([r.name]); }}>Install</button>}
      </>}>
      <div className="mods-preview">
        {isOld(r) && <div className="notice">{r.status === "deprecated" ? "Deprecated" : "Unmaintained"}: Vellum says it is no longer kept up.</div>}
        <p>{r.description}</p>
        <div className={`notice${r.fits ? "" : " error"}`} role="status">
          {r.fits ? `Fits this tablet${fit && fit.version !== r.installed ? `: version ${fit.version} installs` : ""}.` : `Not for this tablet: ${r.why}.`}
        </div>
        {tabs.length > 1 && (
          <div className="tabs" role="tablist">
            {tabs.map(([id, name]) => <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{name}</button>)}
          </div>
        )}
        {p && (tab === "readme" || tab === "changelog") && <PackageText key={tab} device={device} name={r.name} kind={tab} text={p[tab]} />}
        {tab === "about" && <table className="ruled" aria-label="About"><tbody>
          {facts.map(([k, v]) => <tr key={k}><th scope="row">{k}</th><td>{v}</td></tr>)}
        </tbody></table>}
        {error && <div className="notice error" role="alert">{error}</div>}
        {!p && !error && <p className="muted">Reading...</p>}
        {p && tab === "about" && (
          <table className="ruled" aria-label="Versions">
            <thead><tr><th scope="col">Version</th><th scope="col">Software</th><th scope="col">Tablets</th><th scope="col">This tablet</th></tr></thead>
            <tbody>
              {p.versions.map((v) => (
                <tr key={v.version}>
                  <td>{v.version}</td>
                  <td>{v.os || "Any"}</td>
                  <td>{models(v)}</td>
                  <td>{v.fits ? "Fits" : <span className="muted">{v.why}</span>}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {tab === "about" && (web(r.url) || p?.donate) && (
          <p className="links">
            {web(r.url) && <a href={r.url} target="_blank" rel="noopener noreferrer">Project page</a>}
            {p?.donate && <a href={p.donate} target="_blank" rel="noopener noreferrer">Support the developer</a>}
          </p>
        )}
      </div>
    </Dialog>
  );
}

// One package or piece: its star and a box to choose it in Discover before its name, which opens its preview; then
// the one button the view needs, and its state.
function PackageRow({ r, view, busy, picked, onPick, onAsk, starred, onStar, going, onGo, onOpen }) {
  const [tone, word] = STATES[r.state] || STATES.unknown;
  let verb = null;
  if (view === "upgrades" && r.state === "update" && !isItem(r)) verb = "upgrade";
  if (view === "discover" && !isItem(r) && r.state !== "none" && !r.kept) verb = "remove";
  const name = onOpen && !isItem(r)
    ? <button type="button" className="mods-open" aria-label={`About ${shownName(r)}`} onClick={() => onOpen(r)}>{shownName(r)}</button>
    : shownName(r);
  const lead = (onStar || view === "discover") && (
    <>
      {onStar && (
        <button type="button" className={`mods-star${starred ? " on" : ""}`} aria-pressed={starred} aria-label={`${starred ? "Unstar" : "Star"} ${shownName(r)}`} onClick={() => onStar(r.name, !starred)}>
          {starred ? "\u2605" : "\u2606"}
        </button>
      )}
      {view === "discover" && choosable(r) && (
        <input type="checkbox" className="mods-pick" aria-label={`Choose ${shownName(r)}`} checked={picked} disabled={busy} onChange={() => onPick(r.name)} />
      )}
      {view === "discover" && onGo && removable(r) && (
        <input type="checkbox" className="mods-pick remove" aria-label={`Choose ${shownName(r)} for removal`} checked={going} disabled={busy} onChange={() => onGo(r.name)} />
      )}
    </>
  );
  return (
    <StateRow name={name} desc={detail(r)} tone={tone} word={word} lead={lead}>
      {verb && <button type="button" className={`btn small${verb === "remove" ? " danger" : ""}`} disabled={busy} onClick={() => onAsk({ verb, name: r.name })}>{VERBS[verb]}</button>}
    </StateRow>
  );
}

// What narrows All further: the order, a developer, and what fits this tablet or is still kept up.
function Tools({ rows, filter, onFilter, sort, onSort, fitOnly, onFitOnly, hideOld, onHideOld }) {
  const devs = {};
  for (const r of rows) if (r.author) devs[r.author] = (devs[r.author] || 0) + 1;
  const names = Object.keys(devs).sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }));
  const dev = filter.startsWith(DEV) ? filter.slice(DEV.length) : "";
  return (
    <div className="mods-tools" role="group" aria-label="Order and narrow">
      <label>Order <select value={sort} onChange={(e) => onSort(e.target.value)}>{Object.entries(SORTS).map(([k, n]) => <option key={k} value={k}>{n}</option>)}</select></label>
      <label>Developer <select value={dev} onChange={(e) => onFilter(e.target.value ? DEV + e.target.value : "all")}>
        <option value="">Any</option>
        {names.map((n) => <option key={n} value={n}>{n} ({devs[n]})</option>)}
      </select></label>
      <label className="check"><input type="checkbox" checked={fitOnly} onChange={(e) => onFitOnly(e.target.checked)} /> Only what fits this tablet</label>
      <label className="check"><input type="checkbox" checked={hideOld} onChange={(e) => onHideOld(e.target.checked)} /> Hide unmaintained</label>
    </div>
  );
}

function Filters({ rows, filter, onFilter, starred }) {
  const counts = {};
  for (const r of rows) for (const c of r.categories || []) counts[c] = (counts[c] || 0) + 1;
  const total = { overview: null, starred: rows.filter((r) => starred.includes(r.name)).length, all: rows.length, installed: rows.filter((r) => r.state !== "none" && r.state !== "unknown" && r.state !== "unavailable").length };
  const cats = Object.keys(counts).sort((a, b) => counts[b] - counts[a] || a.localeCompare(b));
  const chip = (key, name, n) => (
    <button key={key} type="button" className={`chip${filter === key ? " on" : ""}`} aria-pressed={filter === key} aria-label={name} title={`${n} packages`} onClick={() => onFilter(key)}>
      {name}{n !== null && <> <span className="muted">{n}</span></>}
    </button>
  );
  const dev = filter.startsWith(DEV) ? filter.slice(DEV.length) : "";
  return (
    <div className="mods-filters" role="toolbar" aria-label="Filters">
      {Object.entries(FILTERS).map(([k, n]) => chip(k, n, total[k]))}
      {cats.map((c) => chip(c, label(c), counts[c]))}
      {dev && chip(filter, `By ${dev}`, rows.filter((r) => r.author === dev).length)}
    </div>
  );
}

// Overview's rows: the most downloaded and the newest of Vellum's packages a person picks (no frameworks), each not on
// the tablet yet
function overview(rows) {
  const open = rows.filter((r) => !isItem(r) && r.fits && r.state === "none" && !r.framework && !isOld(r));
  const top = (sort, has) => open.filter(has).sort(SORT[sort]).slice(0, OVERVIEW_ROWS);
  return [
    ["Popular this month", top("popular", (r) => r.downloads > 0), "all", "popular"],
    ["Recently added", top("added", (r) => r.firstReleased || r.added > 0), "all", "added"],
    ["Recently updated", top("recent", (r) => r.released), "all", "recent"],
  ].filter(([, list]) => list.length);
}

function PackageList({ view, tablet, busy, onAsk, onInstall, filter, onFilter }) {
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState([]);
  const [going, setGoing] = useState([]);
  const [sort, setSort] = useState("popular");
  const [fitOnly, setFitOnly] = useState(true);
  const [hideOld, setHideOld] = useState(true);
  const [starred, setStarred] = useState(tablet.starred || []);
  const [open, setOpen] = useState(null);
  useEffect(() => { setPicked([]); setGoing([]); }, [tablet]);
  useEffect(() => setStarred(tablet.starred || []), [tablet]);
  const star = (name, on) => apiService.modsStar(name, on).then((r) => setStarred(r.starred)).catch((e) => toast.error(reason(e)));
  const rows = useMemo(() => {
    const q = search.trim().toLowerCase();
    return vellumRows(tablet)
      .filter((r) => view === "discover" || r.state === "update")
      .filter((r) => view !== "discover" || filter === "all" || filter === "overview"
        || (filter === "starred" ? starred.includes(r.name) : filter === "installed" ? onTablet(r)
          : filter.startsWith(DEV) ? r.author === filter.slice(DEV.length) : (r.categories || []).includes(filter)))
      // what is on the tablet always shows; of the rest, what fits it and is kept up, unless asked otherwise
      .filter((r) => view !== "discover" || onTablet(r) || ((!fitOnly || r.fits) && (!hideOld || !isOld(r))))
      .filter((r) => !q || r.name.toLowerCase().includes(q) || shownName(r).toLowerCase().includes(q) || r.description.toLowerCase().includes(q) || (r.author || "").toLowerCase().includes(q))
      .sort((a, b) => (view === "discover" ? (b.fits - a.fits) : 0) || SORT[sort](a, b) || a.name.localeCompare(b.name));
  }, [tablet, view, search, filter, starred, sort, fitOnly, hideOld]);
  const pick = (name) => setPicked((p) => (p.includes(name) ? p.filter((n) => n !== name) : [...p, name]));
  const go = (name) => setGoing((p) => (p.includes(name) ? p.filter((n) => n !== name) : [...p, name]));
  const rowOf = (r) => <PackageRow key={r.name} r={r} view={view} busy={busy} picked={picked.includes(r.name)} onPick={pick} onAsk={onAsk} starred={starred.includes(r.name)} onStar={view === "discover" ? star : null} going={going.includes(r.name)} onGo={go} onOpen={setOpen} />;
  return (
    <>
      {view === "discover" && <Filters rows={vellumRows(tablet)} filter={filter} onFilter={onFilter} starred={starred} />}
      <input className="mods-search" type="search" placeholder="Search" aria-label="Search the packages" value={search} onChange={(e) => setSearch(e.target.value)} />
      {view === "discover" && (filter !== "overview" || search.trim()) && (
        <Tools rows={tablet.rows} filter={filter} onFilter={onFilter} sort={sort} onSort={setSort} fitOnly={fitOnly} onFitOnly={setFitOnly} hideOld={hideOld} onHideOld={setHideOld} />
      )}
      {/* Vellum's packages with an update, in one run: the confirmation names each with its versions */}
      {view === "upgrades" && tablet.rows.some((r) => !isItem(r) && r.state === "update") && (
        <div className="actions mods-all"><button type="button" className="btn primary" disabled={busy} onClick={() => onAsk({ verb: "upgrade", name: "all" })}>Update all</button></div>
      )}
      {view === "discover" && filter === "overview" && !search.trim()
        ? overview(vellumRows(tablet)).map(([title, list, to, order]) => (
          <section key={title} className="mods-section" aria-label={title}>
            <div className="mods-section-head">
              <h3>{title}</h3>
              <button type="button" className="btn small" onClick={() => { if (order) setSort(order); onFilter(to); }}>View all</button>
            </div>
            <Group>{list.map(rowOf)}</Group>
          </section>
        ))
        : rows.length === 0
          ? <div className="empty">{view === "upgrades" ? "Everything is up to date." : search ? "No package matches." : filter === "starred" ? "No stars yet: star a package with its \u2606." : "No packages."}</div>
          : <Group>{rows.map(rowOf)}</Group>}
      {view === "discover" && (picked.length > 0 || going.length > 0) && (
        <div className="mods-apply" role="region" aria-label="Chosen packages">
          <span>{[picked.length && `${picked.length} to install`, going.length && `${going.length} to remove`].filter(Boolean).join(", ")}</span>
          <button type="button" className="btn" onClick={() => { setPicked([]); setGoing([]); }}>Clear</button>
          {going.length > 0 && <button type="button" className="btn danger" disabled={busy} onClick={() => onAsk({ verb: "remove", name: going.join(",") })}>Remove</button>}
          {picked.length > 0 && <button type="button" className="btn primary" disabled={busy} onClick={() => onInstall(picked)}>Install</button>}
        </div>
      )}
      {open && <PreviewDialog r={open} device={tablet.device} busy={busy} onClose={() => setOpen(null)} onInstall={onInstall} onAsk={onAsk} />}
    </>
  );
}

export default function Mods() {
  const { page, deviceId } = useParams();
  const history = useHistory();
  const query = new URLSearchParams(useLocation().search);
  const filter = query.get("filter") || "overview";
  // the tablet of the address (its Mods tab, or a page's Choose) is the one shown, when it is linked
  const asked = deviceId || query.get("device") || "";
  const base = deviceId ? `/tablet/${encodeURIComponent(deviceId)}/mods` : "/mods";
  const [installing, setInstalling] = useState(null);
  const [o, setO] = useState(null);
  const [device, setDevice] = useState("");
  const [tablet, setTablet] = useState(null);
  const [tabletError, setTabletError] = useState("");
  const [ask, setAsk] = useState(null);
  const [checking, setChecking] = useState(false);
  const busy = useTabletBusy();

  const load = useCallback(() => {
    apiService.mods().then((r) => {
      setO(r);
      setDevice((d) => d || r.tablets.find((t) => t.device === asked)?.device || r.tablets[0]?.device || "");
    }).catch((e) => toast.error(`Could not load the package manager: ${reason(e)}`));
  }, [asked]);
  useEffect(load, [load]);
  // another tablet chosen in the tablet's head
  useEffect(() => {
    if (!o || !deviceId) return;
    if (o.tablets.some((t) => t.device === deviceId)) {
      setDevice((d) => {
        if (d !== deviceId) setTablet(null);
        return deviceId;
      });
    }
  }, [o, deviceId]);

  const readTablet = useCallback((fresh) => {
    if (!device) return;
    setTabletError("");
    apiService.modsTablet(device, fresh)
      .then((t) => {
        setTablet(t);
        if (t.error) setTabletError(t.error);
      })
      .catch((e) => setTabletError(reason(e)));
  }, [device]);
  // a view reads the tablet as it opens; the front page uses what was read last
  useEffect(() => {
    if (o?.added) readTablet(!!page);
  }, [o?.added, page, readTablet]);
  // while an action waits for the tablet, what the server kept is read again now and then, to say how it ended
  const queued = tablet?.queued;
  useEffect(() => {
    if (!queued) return undefined;
    const t = setInterval(() => readTablet(false), 15000);
    return () => clearInterval(t);
  }, [queued, readTablet]);
  const result = tablet?.queueResult;
  useEffect(() => {
    if (!result) return;
    const what = `${VERBS[result.verb] || "The action"} ${named(result.names || [])}`;
    if (result.ok) toast.success(`${what}: done`);
    else toast.error(`${what}: ${result.error}`);
  }, [result]);

  // Installed is a filter of Discover now
  if (page === "installed") return <Redirect to={`${base}/discover?filter=installed`} />;
  if (!o) return <div className="page"><p className="muted">Loading...</p></div>;
  if (!o.added) return <NotConnected title="Package manager" heading="The package manager is not added" text="Add it under Integrations to install mods on a linked tablet." />;

  const check = async () => {
    setChecking(true);
    try {
      setO(await apiService.modsCheck());
      readTablet(false);
      toast.success("Vellum's package list is read");
    } catch (e) {
      toast.error(reason(e));
      load();
    }
    setChecking(false);
  };
  const remove = async () => {
    if (!await confirm({ title: "Remove the package manager?", text: "The tablets keep their packages.", action: "Remove", danger: true })) return;
    await apiService.modsRemove().catch((e) => toast.error(reason(e)));
    history.push("/connections");
  };
  const done = (r) => {
    setAsk(null);
    setInstalling(null);
    // an install's dialog has said how it ended already
    const quiet = r?.said;
    if (!quiet && r?.ui === "down") toast.error("The tablet's interface did not start again: restart it from the tablet's page.");
    else if (!quiet && r?.ui === "started") toast.info("The tablet's interface was started again.");
    else if (!quiet && r?.restart) toast.info("Restart the tablet's interface from its page to load the mods.");
    readTablet(false);
    load();
  };

  const state = modsState(o);
  const current = o.tablets.find((t) => t.device === device);
  const upgrades = tablet ? tablet.rows.filter((r) => r.state === "update").length : current?.upgrades || 0;
  const installedCount = tablet ? tablet.rows.filter((r) => !["none", "unknown", "unavailable"].includes(r.state)).length : 0;
  const trail = [{ to: base, label: "Package manager" }];
  if (page && VIEWS[page]) trail.push({ label: VIEWS[page] });
  const noVellum = tablet && !tablet.vellum;

  const cancelQueued = () => apiService.modsUnqueue(device)
    .then((r) => { toast.info(r.running ? "Cancelled: the try that runs now finishes, and nothing runs after it" : "Cancelled"); readTablet(false); })
    .catch((e) => toast.error(reason(e)));
  const waitingNotice = queued && (
    <div className="notice mods-queued" role="status">
      <span>{queued.running
        ? `${VERBS[queued.verb]} ${named(queued.names)} runs now: the tablet's interface stops while Vellum works.`
        : `${VERBS[queued.verb]} ${named(queued.names)} runs at ${clock(queued.at)}: the tablet's interface stops then while Vellum works. A restart of this server drops it.`}</span>
      <button type="button" className="btn small" onClick={cancelQueued}>Cancel</button>
    </div>
  );
  const settings = (
    <Group heading="Settings">
      <Toggle label="Check for updates daily" help="Reads Vellum's package list once a day; each plan reads it again. Nothing about your tablets is sent. Vellum on the tablet checks each package against its own keys." checked={o.autoCheck}
        onChange={(v) => apiService.modsSettings({ autoCheck: v }).then(setO).catch((e) => toast.error(reason(e)))} />
      <Row name="Check now" desc="Reads Vellum's package list again.">
        <button type="button" className="btn small" disabled={checking} onClick={check}>{checking ? "Checking..." : "Check now"}</button>
      </Row>
      <Row name="Remove the package manager" desc="The tablets keep their packages.">
        <button type="button" className="btn small danger" onClick={remove}>Remove</button>
      </Row>
    </Group>
  );
  const body = !o.tablets.length ? (
    <>
      <div className="empty"><strong>No linked tablet</strong>Link a tablet on its page under Devices first.</div>
      {settings}
    </>
  ) : page && VIEWS[page] ? (
    <>
      {tabletError && <div className="notice error">{tabletError}</div>}
      {waitingNotice}
      {noVellum && <div className="notice">Vellum is not on this tablet.</div>}
      {!tablet && !tabletError && <p className="muted">Reading the tablet...</p>}
      {tablet && <PackageList view={page} tablet={tablet} busy={busy || tablet.busy} onAsk={setAsk} onInstall={setInstalling}
        filter={filter} onFilter={(f) => history.replace(`${base}/discover${f === "overview" ? "" : `?filter=${f}`}`)} />}
    </>
  ) : (
    <>
      <StatusCard mood={state.mood === "warn" ? "warn" : ""} line={o.checkedAt ? `Vellum's package list read ${ago(o.checkedAt)}, ${o.packages} versions.` : "Vellum's package list is not read yet."} error={o.checkError} />
      {waitingNotice}
      <Group heading="Tablet">
        {o.tablets.length > 1 && <Choice label="Tablet" value={device} options={Object.fromEntries(o.tablets.map((t) => [t.device, t.name || t.model]))} onChange={(d) => { if (deviceId) history.push(`/tablet/${encodeURIComponent(d)}/mods`); else { setTablet(null); setDevice(d); } }} />}
        {o.tablets.length === 1 && <Row name={current?.name || current?.model} desc={tablet ? `${tablet.model}, software ${tablet.os}.` : ""} />}
        {tabletError && <div className="notice error">{tabletError}</div>}
        {noVellum && <div className="notice error">Vellum is not installed on this tablet.</div>}
      </Group>
      <Group>
        {Object.entries(VIEWS).map(([id, name]) => (
          <NavRow key={id} icon="folder" name={name}
            desc={id === "upgrades" ? (upgrades ? `${upgrades} available` : "None") : tablet ? `${installedCount} installed` : ""}
            onOpen={() => history.push(`${base}/${id}`)} />
        ))}
      </Group>
      {settings}
    </>
  );

  return (
    <IntegrationPage title={page && VIEWS[page] ? VIEWS[page] : "Package manager"} status={page ? null : state} trail={trail}
      onBack={page ? () => history.push(base) : null}
      actions={page && tablet ? <button type="button" className="btn" disabled={busy} onClick={() => readTablet(true)}>Read the tablet</button> : null}>
      {body}
      {ask && <PlanDialog ask={ask} device={device} clearAt={tablet?.startsClearAt} onClose={() => setAsk(null)} onDone={done} />}
      {installing && <SelectionDialog names={installing} device={device} onClose={() => setInstalling(null)} onDone={done} />}
    </IntegrationPage>
  );
}
