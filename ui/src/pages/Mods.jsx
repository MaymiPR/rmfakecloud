import { useCallback, useEffect, useMemo, useState } from "react";
import { useHistory, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import { Dialog, confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { ago } from "../ui/time";
import { useTabletBusy } from "../ui/tabletBusy";
import { Choice, Group, IntegrationPage, NavRow, NotConnected, Row, StateRow, StatusCard, Toggle } from "../ui/integration";
import { modsState } from "./integrationStates";

// The package manager, opened from its row in Integrations: Vellum's mods for a linked tablet, in three folders
// (Discover, Installed, Upgrades). Every action shows what it does, with its dependencies, before it runs.

const VIEWS = {
  discover: "Discover",
  installed: "Installed",
  upgrades: "Upgrades",
};

// each state a word with its colour: grey, green, yellow, red
const STATES = {
  none: ["unknown", "Not installed"],
  installed: ["good", "Installed"],
  update: ["warn", "Update available"],
  changed: ["bad", "Changed on the tablet"],
};

const VERBS = { add: "Install", remove: "Remove", upgrade: "Upgrade" };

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

// What an action does, from the server's plan, to confirm.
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
  const line = (s) => {
    const word = { add: "Installs", upgrade: "Upgrades", remove: "Removes", auto: "Adds" }[s.verb];
    const version = s.verb === "upgrade" ? `${s.from} to ${s.to}` : s.to || s.from;
    return <li key={s.verb + s.name}><b>{word} {s.name}</b> {version}{s.why && <span className="muted">, {s.why}</span>}</li>;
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
          {plan.steps.length > 0 && <ul className="mods-plan">{plan.steps.map(line)}</ul>}
          {plan.notes.map((n) => <p key={n} className="muted">{n}</p>)}
        </>
      )}
    </Dialog>
  );
}

// One package: its state, and the one button the view needs.
function PackageRow({ r, view, busy, onAsk }) {
  const [tone, word] = STATES[r.state];
  let verb = null;
  if (view === "discover" && r.state === "none" && r.fits) verb = "add";
  if (view === "upgrades" && r.state === "update") verb = "upgrade";
  if (view === "installed" && r.state !== "none" && !r.kept) verb = "remove";
  return (
    <StateRow name={r.name} desc={detail(r)} tone={tone} word={word}>
      {verb && <button type="button" className={`btn small${verb === "remove" ? " danger" : ""}`} disabled={busy} onClick={() => onAsk({ verb, name: r.name })}>{VERBS[verb]}</button>}
    </StateRow>
  );
}

function PackageList({ view, tablet, busy, onAsk }) {
  const [search, setSearch] = useState("");
  const rows = useMemo(() => {
    const q = search.trim().toLowerCase();
    return tablet.rows
      .filter((r) => view === "discover" || (view === "installed" ? r.state !== "none" : r.state === "update"))
      .filter((r) => !q || r.name.toLowerCase().includes(q) || r.description.toLowerCase().includes(q));
  }, [tablet, view, search]);
  return (
    <>
      <input className="mods-search" type="search" placeholder="Search" aria-label="Search the packages" value={search} onChange={(e) => setSearch(e.target.value)} />
      {view === "upgrades" && rows.length > 1 && (
        <div className="actions mods-all"><button type="button" className="btn primary" disabled={busy} onClick={() => onAsk({ verb: "upgrade", name: "all" })}>Upgrade all</button></div>
      )}
      {rows.length === 0
        ? <div className="empty">{view === "upgrades" ? "Everything is up to date." : search ? "No package matches." : "No packages."}</div>
        : <Group>{rows.map((r) => <PackageRow key={r.name} r={r} view={view} busy={busy} onAsk={onAsk} />)}</Group>}
    </>
  );
}

export default function Mods() {
  const { page } = useParams();
  const history = useHistory();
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
      setDevice((d) => d || r.tablets[0]?.device || "");
    }).catch((e) => toast.error(`Could not load the package manager: ${reason(e)}`));
  }, []);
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
    if (r?.ui === "down") toast.error("The tablet's interface did not start again: restart it from the tablet's page.");
    else if (r?.ui === "started") toast.info("The tablet's interface was started again.");
    else if (r?.restart) toast.info("Restart the tablet's interface from its page to load the mods.");
    readTablet(false);
    load();
  };

  const state = modsState(o);
  const current = o.tablets.find((t) => t.device === device);
  const upgrades = tablet ? tablet.rows.filter((r) => r.state === "update").length : current?.upgrades || 0;
  const installedCount = tablet ? tablet.rows.filter((r) => r.state !== "none").length : 0;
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
      {noVellum && <div className="notice error">Vellum is not installed on this tablet.</div>}
      {!tablet && !tabletError && <p className="muted">Reading the tablet...</p>}
      {tablet && !noVellum && <PackageList view={page} tablet={tablet} busy={busy || tablet.busy} onAsk={setAsk} />}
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
            desc={id === "upgrades" ? (upgrades ? `${upgrades} available` : "None") : id === "installed" && tablet ? `${installedCount} packages` : ""}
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
    </IntegrationPage>
  );
}
