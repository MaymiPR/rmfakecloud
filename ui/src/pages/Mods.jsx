import { useCallback, useEffect, useMemo, useState } from "react";
import { Redirect, useHistory, useLocation, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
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
const FILTERS = { overview: "Overview", all: "All", starred: "Starred", installed: "Installed", homecloud: "Home cloud" };
const OVERVIEW_ROWS = 8;
const HOMECLOUD = "homecloud";

// a category's slug as a word: "ui" and "os" in capitals, the others with a capital first
const label = (slug) => (["ui", "os"].includes(slug) ? slug.toUpperCase() : slug.charAt(0).toUpperCase() + slug.slice(1).replace(/-/g, " "));
const isItem = (r) => r.source === HOMECLOUD;
const shownName = (r) => r.title || r.name;
// a row that can be chosen in Discover: not on the tablet yet (or an item with an update), and fit for it
const choosable = (r) => r.fits && (r.state === "none" || (isItem(r) && r.state === "update"));

// one line under a package's name
function detail(r) {
  const parts = [r.description];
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
function PlanDialog({ ask, onClose, onDone, device }) {
  const [plan, setPlan] = useState(null);
  const [error, setError] = useState("");
  const [running, setRunning] = useState(false);
  useEffect(() => {
    apiService.modsPlan(device, ask.verb, ask.name).then(setPlan).catch((e) => setError(reason(e)));
  }, [device, ask]);
  const title = ask.name === "all" ? "Upgrade all?" : `${VERBS[ask.verb]} ${ask.name}?`;
  const run = async () => {
    setRunning(true);
    try {
      const r = await apiService.modsRun(device, ask.verb, ask.name);
      if (r.ok) toast.success(ask.name === "all" ? "Upgraded" : `${ask.name}: done`);
      else toast.error(r.error);
      onDone(r);
    } catch (e) {
      setError(reason(e));
      setRunning(false);
    }
  };
  const blocked = !plan || plan.problems.length > 0;
  return (
    <Dialog title={title} onClose={onClose} onSubmit={blocked ? undefined : run}
      footer={<>
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className={`btn primary${ask.verb === "remove" ? " danger" : ""}`} disabled={blocked || running}>{running ? "Working..." : ask.name === "all" ? "Upgrade all" : VERBS[ask.verb]}</button>
      </>}>
      {error && <div className="notice error" role="alert">{error}</div>}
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
  useEffect(() => {
    apiService.modsSelection(device, names).then(setSel).catch((e) => setError(reason(e)));
  }, [device, names]);
  const run = async () => {
    const result = { ok: true, restart: false, ui: "" };
    try {
      if (sel.offerTripletap) await apiService.modsOffer(device, tripletap);
      for (const name of sel.vellum) {
        setRunning(`Installing ${name}...`);
        try {
          const r = await apiService.modsRun(device, "add", name);
          if (!r.ok) throw new Error(r.error);
          result.restart = result.restart || r.restart;
          if (r.ui) result.ui = r.ui;
        } catch (e) {
          // brought in by a package before it in this plan
          if (!/ is installed$/.test(reason(e))) throw e;
        }
      }
      const items = sel.offerTripletap && tripletap ? [...sel.items, { name: "homecloud-tripletap", title: "Triple-tap", install: "install-tripletap" }] : sel.items;
      for (const it of items) {
        setRunning(`Installing ${it.title}...`);
        await apiService.runTabletAction(device, it.install);
        result.restart = true;
      }
      toast.success(names.length === 1 ? "Installed" : `Installed ${names.length} packages`);
    } catch (e) {
      result.ok = false;
      toast.error(reason(e));
    }
    onDone(result);
  };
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
          {count > 0 && <p className="muted">The tablet's interface restarts to load them.</p>}
        </>
      )}
    </Dialog>
  );
}

// One package or piece: its state, its star, a box to choose it in Discover, or the one button the view needs.
function PackageRow({ r, view, busy, picked, onPick, onAsk, starred, onStar }) {
  const [tone, word] = STATES[r.state] || STATES.unknown;
  let verb = null;
  if (view === "upgrades" && r.state === "update" && !isItem(r)) verb = "upgrade";
  if (view === "discover" && !isItem(r) && r.state !== "none" && !r.kept) verb = "remove";
  return (
    <StateRow name={shownName(r)} desc={detail(r)} tone={tone} word={word}>
      {onStar && (
        <button type="button" className={`mods-star${starred ? " on" : ""}`} aria-pressed={starred} aria-label={`${starred ? "Unstar" : "Star"} ${shownName(r)}`} onClick={() => onStar(r.name, !starred)}>
          {starred ? "\u2605" : "\u2606"}
        </button>
      )}
      {view === "discover" && choosable(r) && (
        <input type="checkbox" className="mods-pick" aria-label={`Choose ${shownName(r)}`} checked={picked} disabled={busy} onChange={() => onPick(r.name)} />
      )}
      {verb && <button type="button" className={`btn small${verb === "remove" ? " danger" : ""}`} disabled={busy} onClick={() => onAsk({ verb, name: r.name })}>{VERBS[verb]}</button>}
    </StateRow>
  );
}

function Filters({ rows, filter, onFilter, starred }) {
  const counts = {};
  for (const r of rows) for (const c of r.categories || []) counts[c] = (counts[c] || 0) + 1;
  const total = { overview: null, starred: rows.filter((r) => starred.includes(r.name)).length, all: rows.length, installed: rows.filter((r) => r.state !== "none" && r.state !== "unknown" && r.state !== "unavailable").length, homecloud: rows.filter(isItem).length };
  const cats = Object.keys(counts).sort((a, b) => counts[b] - counts[a] || a.localeCompare(b));
  const chip = (key, name, n) => (
    <button key={key} type="button" className={`chip${filter === key ? " on" : ""}`} aria-pressed={filter === key} aria-label={name} title={`${n} packages`} onClick={() => onFilter(key)}>
      {name}{n !== null && <> <span className="muted">{n}</span></>}
    </button>
  );
  return (
    <div className="mods-filters" role="toolbar" aria-label="Filters">
      {Object.entries(FILTERS).map(([k, n]) => chip(k, n, total[k]))}
      {cats.map((c) => chip(c, label(c), counts[c]))}
    </div>
  );
}

// Overview's rows: the most downloaded and the newest of Vellum's packages a person picks (no frameworks), and this
// server's pieces, each not on the tablet yet
function overview(rows) {
  const open = rows.filter((r) => !isItem(r) && r.fits && r.state === "none" && !r.framework);
  const top = (key) => open.filter((r) => r[key] > 0).sort((a, b) => b[key] - a[key]).slice(0, OVERVIEW_ROWS);
  return [
    ["Popular this month", top("downloads"), "all"],
    ["Recently added", top("added"), "all"],
    ["Home cloud", rows.filter((r) => isItem(r) && choosable(r)), HOMECLOUD],
  ].filter(([, list]) => list.length);
}

function PackageList({ view, tablet, busy, onAsk, onInstall, filter, onFilter }) {
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState([]);
  const [starred, setStarred] = useState(tablet.starred || []);
  useEffect(() => setPicked([]), [tablet]);
  useEffect(() => setStarred(tablet.starred || []), [tablet]);
  const star = (name, on) => apiService.modsStar(name, on).then((r) => setStarred(r.starred)).catch((e) => toast.error(reason(e)));
  const rows = useMemo(() => {
    const q = search.trim().toLowerCase();
    return tablet.rows
      .filter((r) => view === "discover" || (r.state === "update" && !isItem(r)))
      .filter((r) => view !== "discover" || filter === "all" || filter === "overview"
        || (filter === "starred" ? starred.includes(r.name) : filter === "installed" ? !["none", "unknown", "unavailable"].includes(r.state)
          : filter === HOMECLOUD ? isItem(r) : (r.categories || []).includes(filter)))
      .filter((r) => !q || r.name.toLowerCase().includes(q) || shownName(r).toLowerCase().includes(q) || r.description.toLowerCase().includes(q));
  }, [tablet, view, search, filter, starred]);
  const pick = (name) => setPicked((p) => (p.includes(name) ? p.filter((n) => n !== name) : [...p, name]));
  return (
    <>
      {view === "discover" && <Filters rows={tablet.rows} filter={filter} onFilter={onFilter} starred={starred} />}
      <input className="mods-search" type="search" placeholder="Search" aria-label="Search the packages" value={search} onChange={(e) => setSearch(e.target.value)} />
      {view === "upgrades" && rows.length > 1 && (
        <div className="actions mods-all"><button type="button" className="btn primary" disabled={busy} onClick={() => onAsk({ verb: "upgrade", name: "all" })}>Upgrade all</button></div>
      )}
      {view === "discover" && filter === "overview" && !search.trim()
        ? overview(tablet.rows).map(([title, list, to]) => (
          <section key={title} className="mods-section" aria-label={title}>
            <div className="mods-section-head">
              <h3>{title}</h3>
              <button type="button" className="btn small" onClick={() => onFilter(to)}>View all</button>
            </div>
            <Group>{list.map((r) => <PackageRow key={r.name} r={r} view={view} busy={busy} picked={picked.includes(r.name)} onPick={pick} onAsk={onAsk} starred={starred.includes(r.name)} onStar={star} />)}</Group>
          </section>
        ))
        : rows.length === 0
          ? <div className="empty">{view === "upgrades" ? "Everything is up to date." : search ? "No package matches." : filter === "starred" ? "No stars yet: star a package with its \u2606." : "No packages."}</div>
          : <Group>{rows.map((r) => <PackageRow key={r.name} r={r} view={view} busy={busy} picked={picked.includes(r.name)} onPick={pick} onAsk={onAsk} starred={starred.includes(r.name)} onStar={view === "discover" ? star : null} />)}</Group>}
      {view === "discover" && picked.length > 0 && (
        <div className="mods-apply" role="region" aria-label="Chosen packages">
          <span>{picked.length === 1 ? "1 chosen" : `${picked.length} chosen`}</span>
          <button type="button" className="btn" onClick={() => setPicked([])}>Clear</button>
          <button type="button" className="btn primary" disabled={busy} onClick={() => onInstall(picked)}>Install</button>
        </div>
      )}
    </>
  );
}

export default function Mods() {
  const { page } = useParams();
  const history = useHistory();
  const query = new URLSearchParams(useLocation().search);
  const filter = query.get("filter") || "overview";
  // a tablet named in the address (from its page's Choose) is the one shown, when it is linked
  const asked = query.get("device") || "";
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

  // Installed is a filter of Discover now
  if (page === "installed") return <Redirect to="/integrations/mods/discover?filter=installed" />;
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
    history.push("/integrations");
  };
  const done = (r) => {
    setAsk(null);
    setInstalling(null);
    if (r?.ui === "down") toast.error("The tablet's interface did not start again: restart it from the tablet's page.");
    else if (r?.ui === "started") toast.info("The tablet's interface was started again.");
    else if (r?.restart) toast.info("Restart the tablet's interface from its page to load the mods.");
    readTablet(false);
    load();
  };

  const state = modsState(o);
  const current = o.tablets.find((t) => t.device === device);
  const upgrades = tablet ? tablet.rows.filter((r) => r.state === "update").length : current?.upgrades || 0;
  const installedCount = tablet ? tablet.rows.filter((r) => !["none", "unknown", "unavailable"].includes(r.state)).length : 0;
  const trail = [{ to: "/integrations/mods", label: "Package manager" }];
  if (page && VIEWS[page]) trail.push({ label: VIEWS[page] });
  const noVellum = tablet && !tablet.vellum;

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
      {noVellum && <div className="notice">Vellum is not on this tablet: only the Home cloud pieces that need none of its packages install.</div>}
      {!tablet && !tabletError && <p className="muted">Reading the tablet...</p>}
      {tablet && <PackageList view={page} tablet={tablet} busy={busy || tablet.busy} onAsk={setAsk} onInstall={setInstalling}
        filter={filter} onFilter={(f) => history.replace(`/integrations/mods/discover${f === "overview" ? "" : `?filter=${f}`}`)} />}
    </>
  ) : (
    <>
      <StatusCard mood={state.mood === "warn" ? "warn" : ""} line={o.checkedAt ? `Vellum's package list read ${ago(o.checkedAt)}, ${o.packages} versions.` : "Vellum's package list is not read yet."} error={o.checkError} />
      <Group heading="Tablet">
        {o.tablets.length > 1 && <Choice label="Tablet" value={device} options={Object.fromEntries(o.tablets.map((t) => [t.device, t.name || t.model]))} onChange={(d) => { setTablet(null); setDevice(d); }} />}
        {o.tablets.length === 1 && <Row name={current?.name || current?.model} desc={tablet ? `${tablet.model}, software ${tablet.os}.` : ""} />}
        {tabletError && <div className="notice error">{tabletError}</div>}
        {noVellum && <div className="notice error">Vellum is not installed on this tablet.</div>}
      </Group>
      <Group>
        {Object.entries(VIEWS).map(([id, name]) => (
          <NavRow key={id} icon="folder" name={name}
            desc={id === "upgrades" ? (upgrades ? `${upgrades} available` : "None") : tablet ? `${installedCount} installed` : ""}
            onOpen={() => history.push(`/integrations/mods/${id}`)} />
        ))}
      </Group>
      {settings}
    </>
  );

  return (
    <IntegrationPage title={page && VIEWS[page] ? VIEWS[page] : "Package manager"} status={page ? null : state} trail={trail}
      onBack={page ? () => history.push("/integrations/mods") : null}
      actions={page && tablet ? <button type="button" className="btn" disabled={busy} onClick={() => readTablet(true)}>Read the tablet</button> : null}>
      {body}
      {ask && <PlanDialog ask={ask} device={device} onClose={() => setAsk(null)} onDone={done} />}
      {installing && <SelectionDialog names={installing} device={device} onClose={() => setInstalling(null)} onDone={done} />}
    </IntegrationPage>
  );
}
