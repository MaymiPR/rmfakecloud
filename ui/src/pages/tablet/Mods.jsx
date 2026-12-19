import { useCallback, useEffect, useMemo, useState } from "react";
import { Redirect, useParams } from "react-router-dom";
import apiService from "../../services/api.service";
import { Dialog } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { ago, size } from "../../ui/time";
import { useTabletBusy } from "../../ui/tabletBusy";
import { Action } from "../../ui/action";
import { Button, Chips, Check, Empty, ErrorBox, Group, LinkButton, Loading, Notice, Row, Select, Star, Status, Switch, Tag, What } from "../../ui/kit";
import "./mods.css";

// A tablet's Mods tab (docs/design/spec.html, Mods): Vellum's mods for this tablet in one clean list, each with its
// star and a box to choose it on the left; a click opens its preview beside the list (a sheet on a narrow screen).
// Every change goes through the action pattern with the plan the server reads from the tablet: what it installs,
// updates or removes, and what the tablet will do. An action the tablet holds back offers to run later, and the
// waiting action shows at the top with Cancel.

const VIEWS = [["all", "All"], ["installed", "Installed"], ["updates", "Updates"], ["starred", "Starred"]];
const ORDERS = { popular: "Popular", recent: "Recently updated", added: "New", name: "Name" };
const byTime = (key) => (a, b) => String(b[key] || "").localeCompare(String(a[key] || ""));
const ORDER = {
  popular: (a, b) => (b.downloads || 0) - (a.downloads || 0),
  recent: byTime("released"),
  added: (a, b) => byTime("firstReleased")(a, b) || (b.added || 0) - (a.added || 0),
  name: (a, b) => shown(a).localeCompare(shown(b)),
};
const VERBS = { add: "Install", remove: "Remove", upgrade: "Update" };
const DONE = { add: "installed", remove: "removed", upgrade: "updated" };

function shown(r) { return r.title || r.name; }
const isItem = (r) => r.source === "homecloud";
const isOld = (r) => r.status === "unmaintained" || r.status === "deprecated";
const onTablet = (r) => !["none", "unknown", "unavailable"].includes(r.state);
const installable = (r) => r.fits && r.state === "none";
const removable = (r) => onTablet(r) && !r.kept;
const clock = (at) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
const named = (names) => (names.length <= 3 ? names.join(", ") : `${names.length} mods`);
const web = (u) => /^https?:\/\//i.test(u || "");
const day = (t) => (t ? new Date(t).toLocaleDateString() : "");
const wide = () => window.matchMedia("(min-width: 900px)").matches;

// What the tablet will do, in the grey line: an extra restarts its app; a mod that loads into the app needs a restart
// the person starts.
const tabletLine = (extras, loads) => (extras
  ? "Restarts its app once at the end · about 1 minute"
  : loads ? "Its app keeps running: restart it from Tools afterwards to load the change · about 1 minute" : "Its app keeps running · about 1 minute");

// The sentence after an action, from what the tablet's app did.
function after(r) {
  if (r.ui === "down") return "Its app did not start again: restart it from Tools.";
  if (r.ui === "held") return "Its app was not started again, as it was started often lately: restart it from Tools later.";
  if (r.ui === "started" || r.ui === "restored") return "Its app was started again.";
  if (r.restart) return "Its app kept running: restart it from Tools to load the change.";
  return "Its app kept running.";
}

// One line of a plan.
const PLAN_WORDS = { add: "Installs", upgrade: "Updates", remove: "Removes", auto: "Adds" };
function PlanList({ steps, items }) {
  return (
    <ul className="mods-plan">
      {steps.map((s) => (
        <li key={s.verb + s.name}>
          <span className="k">{PLAN_WORDS[s.verb]}</span>{" "}
          <span className="mods-body">{s.name} {s.verb === "upgrade" ? `${s.from} to ${s.to}` : s.to || s.from}{s.why && <span className="muted"> · {s.why}</span>}</span>
        </li>
      ))}
      {(items || []).map((i) => <li key={i.name}><span className="k">Installs</span>{" "}<span className="mods-body">{i.title} <span className="muted">· from this server</span></span></li>)}
    </ul>
  );
}

// The rest of an action the tablet held back, run when the tablet lets Vellum through: its own press.
function RunLater({ device, held, onDone }) {
  const [at, setAt] = useState("");
  const when = clock(Date.now() + (held.seconds + 20) * 1000);
  if (at) return <span className="muted">Runs at {at}</span>;
  const go = () => apiService.modsQueue(device, held.verb, held.names, held.seconds)
    .then((q) => { setAt(clock(q.at)); onDone(); })
    .catch((e) => toast.error(reason(e)));
  return <Button small variant="primary" onClick={go}>Run {named(held.names)} at {when}</Button>;
}

// A change of mods through the action pattern: the press reads the plan from the tablet first, then asks with it.
// `verb` add (one or several names, with what they need and the extras), upgrade (one or "all") or remove.
function ModsAction({ device, verb, names, label, variant, small, clearAt, onDone }) {
  const [plan, setPlan] = useState(null);
  const [problem, setProblem] = useState(null);
  const [tripletap, setTripletap] = useState(true);
  const all = names.length === 1 && names[0] === "all";
  const read = async (press) => {
    try {
      const p = verb === "add" ? await apiService.modsSelection(device, names) : await apiService.modsPlan(device, verb, names.join(","));
      if (p.problems.length) setProblem(p);
      else { setPlan(p); setTimeout(press, 0); }
    } catch (e) {
      toast.error(reason(e));
    }
  };
  const extras = plan && verb === "add" ? [...plan.items, ...(plan.offerTripletap && tripletap ? [{ name: "homecloud-tripletap", title: "Triple-tap", install: "install-tripletap" }] : [])] : [];
  const restart = extras.length > 0;
  const held = clearAt && new Date(clearAt) > new Date();
  const count = plan ? plan.steps.length : 0;
  const title = all ? (count === 1 ? "Update 1 mod?" : count ? `Update ${count} mods?` : "Update the mods?") : `${VERBS[verb]} ${named(names)}?`;
  const run = async (report) => {
    const out = { restart: false, ui: "" };
    const done = [];
    if (verb === "add") {
      if (plan.offerTripletap) await apiService.modsOffer(device, tripletap);
      let at = 0;
      for (const name of plan.vellum) {
        report(at++);
        try {
          const r = await apiService.modsRun(device, "add", name);
          if (r.ui) out.ui = r.ui;
          if (!r.ok) throw new Error(r.error);
          out.restart = out.restart || r.restart;
          done.push(name);
        } catch (e) {
          // brought in by a mod before it in this plan
          if (!/ is installed$/.test(reason(e))) throw e;
        }
      }
      for (const it of extras) {
        report(at++);
        await apiService.runTabletAction(device, it.install);
        done.push(it.title);
        out.ui = "started";
      }
    } else {
      report(0);
      const r = await apiService.modsRun(device, verb, names.join(","));
      // the tablet's start guard held the rest back: where the server can wait for it, a press runs the rest then
      if (r.held && r.held.names.length && r.held.queueable) {
        // what is chosen stays, so this line and its press stay
        onDone(true);
        return { done: r.error, sub: "Run it then waits on this server; its app stops then while Vellum works.", next: <RunLater device={device} held={r.held} onDone={onDone} /> };
      }
      if (!r.ok) throw new Error(r.error);
      Object.assign(out, r);
    }
    onDone();
    const what = verb === "add" ? `Installed ${named(done)}` : all ? "Mods updated" : `${named(names)} ${DONE[verb]}`;
    return { done: `${what}. ${after(out)}`, sub: "" };
  };
  const steps = !plan ? ["Working"] : verb === "add"
    ? [...plan.vellum.map((n) => `Installing ${n}`), ...extras.map((i) => `Installing ${i.title}`)]
    : [all ? "Updating the mods" : `${verb === "remove" ? "Removing" : "Updating"} ${named(names)}`];
  const spec = {
    title,
    does: verb === "remove" ? "Their files leave the tablet." : verb === "add" ? "Each from Vellum, checked by the tablet against its keys." : "The newest version of each that fits this tablet.",
    tablet: tabletLine(extras.length > 0, !!plan?.restart),
    restart,
    danger: verb === "remove",
    go: all ? "Update all" : VERBS[verb],
    steps,
    extra: plan && (
      <>
        {held && <What icon="clock" warn>Its app was started several times in the last 10 minutes, so the tablet holds Vellum back until {clock(clearAt)}. What it holds back can run then.</What>}
        <PlanList steps={plan.steps} items={verb === "add" ? extras : []} />
        {plan.notes.map((n) => <p key={n} className="sheet-text muted">{n}</p>)}
        {verb === "add" && plan.offerTripletap && (
          <label className="mods-offer"><Check checked={tripletap} onChange={setTripletap} label="Also install triple-tap" />
            <span>Also bring mods back with three presses of power <span className="muted">(triple-tap)</span></span></label>
        )}
      </>
    ),
    run,
  };
  return (
    <>
      <Action spec={spec} label={label}>
        {(press) => <Button variant={variant} small={small} onClick={() => read(press)}>{label}</Button>}
      </Action>
      {problem && (
        <Dialog title={title} onClose={() => setProblem(null)} footer={<Button onClick={() => setProblem(null)}>Close</Button>}>
          {problem.problems.map((p) => <What key={p} icon="alert" warn>{p}</What>)}
          {problem.steps.length > 0 && <PlanList steps={problem.steps} />}
        </Dialog>
      )}
    </>
  );
}

// A README or changelog as the server read and rendered it: its HTML is the server's own, from a fixed set of tags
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
  if (error) return <><What icon="alert" warn>{error}</What>{link}</>;
  if (html === null) return <p className="muted">Reading...</p>;
  return <div className="mods-readme" dangerouslySetInnerHTML={{ __html: html }} />;
}

// A mod's preview: what it does, its actions, and its README, changes and facts.
function Preview({ r, tablet, starred, onStar, onDeveloper, onDone }) {
  const [p, setP] = useState(null);
  const [error, setError] = useState("");
  const [tab, setTab] = useState("about");
  useEffect(() => {
    setP(null);
    setTab("about");
    apiService.modsPackage(tablet.device, r.name).then(setP).catch((e) => setError(reason(e)));
  }, [tablet.device, r.name]);
  const tabs = [["about", "About"], ["readme", "Readme"], ["changelog", "Changes"]].filter(([id]) => id === "about" || p?.[id]?.link);
  const fit = p?.versions.find((v) => v.fits);
  const act = (verb, label, variant) => <ModsAction device={tablet.device} verb={verb} names={[r.name]} label={label} variant={variant} clearAt={tablet.startsClearAt} onDone={onDone} />;
  return (
    <div className="mods-pv">
      <div className="mods-pv-head">
        <div className="mods-body">
          <h2>{shown(r)}</h2>
          <div className="muted">{r.author && <>by <button type="button" className="mods-link" onClick={() => onDeveloper(r.author)}>{r.author}</button></>}</div>
        </div>
        <Star on={starred} onChange={(on) => onStar(r.name, on)} label={`Star ${shown(r)}`} />
      </div>
      <p>{r.description}</p>
      <div className="mods-pv-acts">
        {installable(r) && act("add", "Install", "primary")}
        {r.state === "update" && !isItem(r) && act("upgrade", `Update to ${r.version}`, "primary")}
        {removable(r) && act("remove", "Remove", r.state === "update" ? "quiet" : undefined)}
      </div>
      {isOld(r) && <What icon="alert" warn>{r.status === "deprecated" ? "Deprecated" : "Not kept up"}: Vellum says it is no longer looked after.</What>}
      {tabs.length > 1 && (
        <div className="mods-tabs" role="tablist">
          {tabs.map(([id, name]) => <button key={id} type="button" role="tab" aria-selected={tab === id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>{name}</button>)}
        </div>
      )}
      {p && tab !== "about" && <PackageText key={tab} device={tablet.device} name={r.name} kind={tab} text={p[tab]} />}
      {error && <What icon="alert" warn>{error}</What>}
      {tab === "about" && (
        <dl className="mods-facts">
          <dt>On yours</dt><dd>{r.fits ? <Status mood="ok">{`Works on ${tablet.os}${fit && fit.version !== r.installed && fit.version !== r.version ? `, as ${fit.version}` : ""}`}</Status> : <Status mood="bad">{`Does not fit: ${r.why}`}</Status>}</dd>
          <dt>Version</dt><dd>{r.installed || r.version}{r.state === "update" ? ` · ${r.version} is out` : ""}</dd>
          {(r.downloads || r.downloadsAll) ? <><dt>Used by</dt><dd>{(r.downloads || 0).toLocaleString()} downloads in 30 days</dd></> : null}
          <dt>Needs</dt><dd>{r.needs.length ? `${r.needs.join(", ")}, installed with it` : "Nothing else"}</dd>
          {r.notWith.length > 0 && <><dt>Clashes with</dt><dd>{r.notWith.join(", ")}</dd></>}
          {r.released && <><dt>Updated</dt><dd>{day(r.released)}</dd></>}
          {r.size ? <><dt>Size</dt><dd>{size(r.size)}</dd></> : null}
          {r.license && <><dt>Licence</dt><dd>{r.license}</dd></>}
          {p?.maintainer && <><dt>Kept in Vellum by</dt><dd>{p.maintainer}</dd></>}
          {(web(r.url) || p?.donate) && <><dt>More</dt><dd className="mods-more">
            {web(r.url) && <a href={r.url} target="_blank" rel="noopener noreferrer">Project page</a>}
            {p?.donate && <a href={p.donate} target="_blank" rel="noopener noreferrer">Support the developer</a>}
          </dd></>}
        </dl>
      )}
    </div>
  );
}

// One mod in the list: its box and star on the left, its name and one line, and its tags.
function ModRow({ r, chosen, onChoose, starred, onStar, open, onOpen }) {
  const can = installable(r) || removable(r);
  return (
    <div className={`mods-row${chosen ? " sel" : ""}${open ? " open" : ""}`} role="button" tabIndex={0} aria-label={`${shown(r)}, open its preview`}
      onClick={() => onOpen(r)} onKeyDown={(e) => { if (e.key === "Enter") onOpen(r); }}>
      <span className="lead" onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()} role="presentation">
        {can ? <Check checked={chosen} onChange={() => onChoose(r.name)} label={`Choose ${shown(r)}`} /> : <span className="mods-nobox" />}
        <Star on={starred} onChange={(on) => onStar(r.name, on)} label={`Star ${shown(r)}`} />
      </span>
      <span className="mods-body"><span className="n">{shown(r)}</span><span className="l">{r.description}</span></span>
      <span className="tags">
        {r.state === "update" ? <Tag kind="accent">Update</Tag> : onTablet(r) ? <Tag>Installed</Tag> : null}
        {isOld(r) && <Tag kind="warn">Not kept up</Tag>}
        {!r.fits && !onTablet(r) && <Tag kind="bad">Does not fit</Tag>}
      </span>
    </div>
  );
}

export default function Mods() {
  const { deviceId: device, page } = useParams();
  const [o, setO] = useState(null);
  const [loadError, setLoadError] = useState("");
  const [tablet, setTablet] = useState(null);
  const [tabletError, setTabletError] = useState("");
  const [view, setView] = useState("all");
  const [order, setOrder] = useState("popular");
  const [search, setSearch] = useState("");
  const [fitOnly, setFitOnly] = useState(true);
  const [developer, setDeveloper] = useState("");
  const [chosen, setChosen] = useState([]);
  const [starred, setStarred] = useState([]);
  const [open, setOpen] = useState(null);
  const [checking, setChecking] = useState(false);
  const busy = useTabletBusy();

  const load = useCallback(() => {
    setLoadError("");
    apiService.mods().then(setO).catch((e) => setLoadError(reason(e)));
  }, []);
  useEffect(load, [load]);
  const readTablet = useCallback((fresh) => {
    setTabletError("");
    apiService.modsTablet(device, fresh)
      .then((t) => { setTablet(t); setStarred(t.starred || []); if (t.error) setTabletError(t.error); })
      .catch((e) => setTabletError(reason(e)));
  }, [device]);
  const known = o?.added && o.tablets.some((t) => t.device === device);
  useEffect(() => { if (known) readTablet(false); }, [known, readTablet]);
  useEffect(() => { setChosen([]); setOpen(null); }, [device]);
  // while an action waits on the server for the tablet, what it kept is read again now and then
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

  const rows = useMemo(() => {
    if (!tablet) return [];
    const q = search.trim().toLowerCase();
    return tablet.rows
      .filter((r) => !isItem(r))
      .filter((r) => view === "all" || (view === "installed" && onTablet(r)) || (view === "updates" && r.state === "update") || (view === "starred" && starred.includes(r.name)))
      .filter((r) => !developer || r.author === developer)
      // what is on the tablet always shows; of the rest, what fits it, unless asked otherwise
      .filter((r) => onTablet(r) || !fitOnly || (r.fits && !isOld(r)))
      .filter((r) => !q || `${r.name} ${shown(r)} ${r.description} ${r.author || ""} ${(r.categories || []).join(" ")}`.toLowerCase().includes(q))
      .sort((a, b) => ORDER[order](a, b) || a.name.localeCompare(b.name));
  }, [tablet, view, developer, fitOnly, search, order, starred]);

  // the old folders' addresses
  if (page) return <Redirect to={`/tablet/${encodeURIComponent(device)}/mods`} />;
  if (loadError) return <div className="page"><ErrorBox what="the mods" why={loadError} onRetry={load} /></div>;
  if (!o) return <div className="page"><Loading rows={6} label="Reading the mods" /></div>;
  if (!o.added) {
    return (
      <div className="page"><Group><Empty icon="box" title="Mods are off on this server" action={<LinkButton to="/connections" variant="primary">Turn on mods</LinkButton>}>
        Mods add to what the tablet does, from Vellum's list. Turn them on under Connections.
      </Empty></Group></div>
    );
  }
  const working = busy || tablet?.busy;
  const check = async () => {
    setChecking(true);
    try {
      setO(await apiService.modsCheck());
      readTablet(false);
      toast.success("The mod list is read");
    } catch (e) {
      toast.error(reason(e));
    }
    setChecking(false);
  };
  const settings = (
    <>
      <h2 className="mods-h">Settings for mods</h2>
      <Group>
        <Row title="Look for updates every day" sub="Reads Vellum's mod list once a day. Nothing about your tablets is sent.">
          <Switch checked={o.autoCheck} label="Look for updates every day" onChange={(v) => apiService.modsSettings({ autoCheck: v }).then(setO).catch((e) => toast.error(reason(e)))} />
        </Row>
        <Row title="Mod list" sub={o.checkedAt ? `Read ${ago(o.checkedAt)} from Vellum · ${o.packages} versions` : "Not read yet"}>
          <Button small disabled={checking} onClick={check}>{checking ? "Reading..." : "Read again"}</Button>
        </Row>
        {tablet && (
          <Row title="Read the tablet again" sub="What Vellum has on it, read now.">
            <Button small disabled={working} onClick={() => readTablet(true)}>Read</Button>
          </Row>
        )}
        <Row title="Turn off mods on this server" sub="The tablets keep what they have.">
          <Action label="Turn off" variant="quiet" small spec={{
            title: "Turn off mods here?", does: "This server stops showing and installing mods. Tablets keep theirs.",
            tablet: "Nothing changes on the tablets", danger: true, go: "Turn off", steps: ["Turning off"],
            run: async () => { await apiService.modsRemove(); load(); return { done: "Mods are off here" }; },
          }} />
        </Row>
      </Group>
    </>
  );
  const done = () => { readTablet(false); load(); };
  if (!known) {
    return <div className="page"><Group><Empty icon="link" title="Not linked yet">Link this tablet on its Tools tab to add mods to it from here.</Empty></Group>{settings}</div>;
  }

  const star = (name, on) => apiService.modsStar(name, on).then((r) => { setStarred(r.starred); toast.info(on ? "Starred" : "Unstarred"); }).catch((e) => toast.error(reason(e)));
  const choose = (name) => setChosen((c) => (c.includes(name) ? c.filter((n) => n !== name) : [...c, name]));
  const openRow = (r) => setOpen(r);
  const all = tablet ? tablet.rows.filter((r) => !isItem(r)) : [];
  const updates = all.filter((r) => r.state === "update");
  const picked = all.filter((r) => chosen.includes(r.name));
  const toInstall = picked.filter(installable).map((r) => r.name);
  const toRemove = picked.filter(removable).map((r) => r.name);
  const counts = { all: all.length, installed: all.filter(onTablet).length, updates: updates.length, starred: all.filter((r) => starred.includes(r.name)).length };
  // the open mod as the tablet was read last
  const fresh = open && (all.find((r) => r.name === open.name) || open);
  const preview = fresh && tablet && <Preview r={fresh} tablet={tablet} starred={starred.includes(fresh.name)} onStar={star} onDeveloper={(d) => { setDeveloper(d); if (!wide()) setOpen(null); }} onDone={done} />;
  const cancelQueued = () => apiService.modsUnqueue(device)
    .then((r) => { toast.info(r.running ? "Cancelled: the try that runs now finishes, and nothing runs after it" : "Cancelled"); readTablet(false); })
    .catch((e) => toast.error(reason(e)));

  return (
    <div className="page mods-page">
      {tabletError && <Notice kind="bad" action={<Button small onClick={() => readTablet(true)}>Try again</Button>}>{tabletError}</Notice>}
      {tablet && !tablet.vellum && <Notice kind="info" icon="box"><b>Vellum is not on this tablet.</b> Install it from Tools to add mods.</Notice>}
      {queued && (
        <Group className="mods-gap">
          <Row icon="clock" title={`${VERBS[queued.verb]} ${named(queued.names)}`}
            sub={queued.running ? "Runs now. Its app stops while Vellum works." : `Runs at ${clock(queued.at)}, when the tablet lets Vellum through. Its app stops then while Vellum works.`}>
            <Button small onClick={cancelQueued}>Cancel</Button>
          </Row>
        </Group>
      )}
      {!tablet && !tabletError && <Loading rows={6} label="Reading the tablet" />}
      {tablet && (
        <>
          <div className="mods-tools">
            <label className="mods-find"><input type="search" placeholder="Search mods" aria-label="Search mods" value={search} onChange={(e) => setSearch(e.target.value)} /></label>
            <Select label="Order" value={order} options={Object.entries(ORDERS).map(([value, label]) => ({ value, label }))} onChange={setOrder} />
          </div>
          <div className="mods-tools spread">
            <Chips label="Show" value={view} onChange={setView} options={VIEWS.map(([value, label]) => ({ value, label, count: counts[value] }))} />
            {developer && <button type="button" className="k-chip on" onClick={() => setDeveloper("")} aria-label={`By ${developer}: show every developer`}>By {developer} ×</button>}
            <label className="mods-fit"><Switch checked={fitOnly} onChange={setFitOnly} label={`Only what fits ${tablet.os}`} />Only what fits {tablet.os}</label>
          </div>
          {updates.length > 0 && (
            <Group className="mods-gap">
              <Row icon="refresh" title={updates.length === 1 ? "1 update" : `${updates.length} updates`} sub={`${named(updates.map(shown))} · one run`}>
                <ModsAction device={device} verb="upgrade" names={["all"]} label="Update all" variant="primary" small clearAt={tablet.startsClearAt} onDone={done} />
              </Row>
            </Group>
          )}
          <div className="mods-split">
            <div>
              {rows.length === 0 ? (
                <Group><Empty icon="search" title="No mod matches" action={<Button onClick={() => { setView("all"); setSearch(""); setDeveloper(""); setFitOnly(true); }}>Clear the filters</Button>}>
                  {view === "starred" ? "Star a mod with its star to find it here." : view === "updates" ? "Everything is up to date." : "Try another word, or All."}
                </Empty></Group>
              ) : (
                <div className="k-group mods-list" aria-label="Mods">
                  {rows.map((r) => <ModRow key={r.name} r={r} chosen={chosen.includes(r.name)} onChoose={choose} starred={starred.includes(r.name)} onStar={star} open={open?.name === r.name} onOpen={openRow} />)}
                </div>
              )}
              {chosen.length > 0 && (
                <div className="mods-selbar" role="region" aria-label="Chosen mods">
                  <b>{chosen.length === 1 ? "1 chosen" : `${chosen.length} chosen`}</b>
                  <span className="spacer" />
                  <Button small variant="quiet" onClick={() => setChosen([])}>Clear</Button>
                  {toRemove.length > 0 && <ModsAction device={device} verb="remove" names={toRemove} label={toInstall.length ? `Remove ${toRemove.length}` : "Remove"} small clearAt={tablet.startsClearAt} onDone={(keep) => { if (!keep) setChosen([]); done(); }} />}
                  {toInstall.length > 0 && <ModsAction device={device} verb="add" names={toInstall} label={toRemove.length ? `Install ${toInstall.length}` : "Install"} variant="primary" small clearAt={tablet.startsClearAt} onDone={(keep) => { if (!keep) setChosen([]); done(); }} />}
                </div>
              )}
            </div>
            <aside className="mods-pane" aria-label="Mod details">
              {preview || <Empty icon="box" title="Choose a mod">What it does, its pictures and changes, and whether it works on yours.</Empty>}
            </aside>
          </div>
          {open && !wide() && (
            // a sheet of its own, not a dialog: the preview's actions open their own dialogs
            <div className="mods-sheet" role="dialog" aria-modal="true" aria-label={shown(open)}>
              <div className="mods-sheet-head"><Button small onClick={() => setOpen(null)}>Close</Button></div>
              {preview}
            </div>
          )}
        </>
      )}
      {settings}
    </div>
  );
}
