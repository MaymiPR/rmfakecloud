import { useCallback, useEffect, useState } from "react";
import { Link, NavLink, useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import { needs as readNeeds } from "../services/tablet.api";
import { useAuthState } from "../common/useAuthContext";
import { logout } from "../common/actions";
import Icon from "./Icon";
import Logo from "./Logo";
import Menu from "./Menu";
import Tip from "./Tip";
import FindAnything from "./FindAnything";
import { ago } from "./time";
import { confirm } from "./Dialog";
import { toast, reason } from "./toast";

const themes = ["auto", "light", "dark"];
const themeIcon = { auto: "auto", light: "sun", dark: "moon" };
const themeLabel = { auto: "Theme: same as this device", light: "Theme: light", dark: "Theme: dark" };

function useTheme() {
  const [theme, setTheme] = useState(() => localStorage.getItem("theme") || "auto");
  const cycle = () => {
    const next = themes[(themes.indexOf(theme) + 1) % themes.length];
    setTheme(next);
    if (next === "auto") {
      localStorage.removeItem("theme");
      delete document.documentElement.dataset.theme;
    } else {
      localStorage.setItem("theme", next);
      document.documentElement.dataset.theme = next;
    }
  };
  return [theme, cycle];
}

// Passcode resets asked for on a tablet wait here until someone approves them.
function PasscodeResets() {
  const [resets, setResets] = useState([]);
  const load = useCallback(() => {
    apiService.listPasscodeResets().then((l) => setResets(l || [])).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const id = setInterval(load, 5000);
    return () => clearInterval(id);
  }, [load]);
  const answer = (call, id) => call.call(apiService, id).then(load).catch((e) => toast.error(reason(e)));
  return resets.map((r) => (
    <div className="banner" key={r.RequestID}>
      <div>
        <strong>{r.DeviceName || "A tablet"} asks to reset its passcode.</strong>{" "}
        <span className="muted">Asked {ago(r.Created)}</span>
      </div>
      <button className="btn small" onClick={() => answer(apiService.dismissPasscodeReset, r.RequestID)}>Dismiss</button>
      <button className="btn small primary" onClick={() => answer(apiService.approvePasscodeReset, r.RequestID)}>Approve reset</button>
    </div>
  ));
}

// Whether the server answers, as a dot before the version: green while it does, red when it stopped answering. Asked
// again every 30 seconds.
function ServerDot({ up, at }) {
  if (up === null) return null;
  const label = up ? `The server is up, checked ${at.toLocaleTimeString()}` : `The server does not answer, checked ${at.toLocaleTimeString()}`;
  return <Tip text={label}><span className={`server-dot${up ? " up" : " down"}`} role="status" aria-label={label} tabIndex={0} /></Tip>;
}

// Which server runs, at a glance: whether it answers, then the version; below them, for an image between releases,
// its channel and when it was built, on one line that does not wrap.
function ServerVersion({ admin }) {
  const [v, setV] = useState(null);
  // for an admin, a newer release or image: one quiet line that opens Settings, Server at its updates
  const [update, setUpdate] = useState(null);
  useEffect(() => {
    if (!admin) return undefined;
    const ask = () => apiService.updates().then((r) => setUpdate(r.available || null)).catch(() => {});
    ask();
    const id = setInterval(ask, 60 * 60 * 1000);
    window.addEventListener("rm-updates", ask);
    return () => { clearInterval(id); window.removeEventListener("rm-updates", ask); };
  }, [admin]);
  const [up, setUp] = useState({ up: null, at: null });
  useEffect(() => {
    const ask = () => apiService.version()
      .then((r) => { setV(r); setUp({ up: true, at: new Date() }); })
      .catch(() => setUp({ up: false, at: new Date() }));
    ask();
    const id = setInterval(ask, 30000);
    return () => clearInterval(id);
  }, []);
  if (!v) return <div className="server-line"><div className="server-top"><ServerDot {...up} /></div></div>;
  const built = v.built && !Number.isNaN(Date.parse(v.built)) ? new Date(v.built) : null;
  const release = `https://github.com/MaymiPR/rmfakecloud-rs/releases/tag/${v.version}`;
  const when = built ? `${built.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${built.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}` : v.revision || "";
  return (
    <div className="server-line">
      <div className="server-top">
        <ServerDot {...up} />
        <Tip text={`${v.name} ${v.version}${v.channel ? `, the ${v.channel} image` : ""}${v.revision ? `, build ${v.revision}` : ""}${built ? `, made ${built.toLocaleString()}` : ""}: opens the release notes of ${v.version}`}>
          <a className="server-version" href={release} target="_blank" rel="noopener noreferrer">{v.version}</a>
        </Tip>
      </div>
      {v.channel && <div className="server-channel">{when ? `${v.channel}, ${when}` : v.channel}</div>}
      {update && <Link className="server-update" to="/settings/server#updates"><span className="update-dot" aria-hidden="true" />Update available: {update}</Link>}
    </div>
  );
}

// The documents' own tabs, under the top bar on each of their pages.
const DOCS = [["/documents", "My files"], ["/archive", "Archive"], ["/trash", "Trash"], ["/activity", "Activity"]];
function DocTabs({ path }) {
  if (!DOCS.some(([to]) => path === to || path.startsWith(`${to}/`))) return null;
  return (
    <nav className="doc-tabs" aria-label="Documents">
      {DOCS.map(([to, label]) => <NavLink key={to} to={to} activeClassName="on">{label}</NavLink>)}
    </nav>
  );
}

// The four places, in the top bar and, on a phone, in the bar at the bottom (docs/design/spec.html, Decisions).
const PLACES = [
  ["/tablet", "tablet", "Tablet", (p) => p.startsWith("/tablet") || p.startsWith("/screenshare")],
  ["/documents", "files", "Documents", (p) => DOCS.some(([to]) => p === to || p.startsWith(`${to}/`))],
  ["/connections", "plug", "Connections", (p) => p.startsWith("/connections")],
  ["/settings", "gear", "Settings", (p) => p.startsWith("/settings") || p.startsWith("/design")],
];

// How many things wait for the signed-in person (Needs you), read again on every live change; 0 while the server
// has no answer for it.
function useNeedsCount() {
  const [n, setN] = useState(0);
  useEffect(() => {
    let live = true;
    const read = () => readNeeds().then((l) => live && setN((l || []).length)).catch(() => live && setN(0));
    read();
    window.addEventListener("rmfakecloud:changed", read);
    return () => { live = false; window.removeEventListener("rmfakecloud:changed", read); };
  }, []);
  return n;
}

export default function Shell({ children }) {
  const { state: { user }, dispatch } = useAuthState();
  const [theme, cycleTheme] = useTheme();
  const location = useLocation();
  const history = useHistory();
  const path = location.pathname;
  const waiting = useNeedsCount();
  const admin = user && user.Roles && user.Roles[0] === "Admin";
  const signOut = async () => {
    if (await confirm({ title: "Sign out of rmfakecloud?", action: "Sign out" })) logout(dispatch);
  };
  const place = (bottom) => PLACES.map(([to, icon, label, on]) => (
    <NavLink key={to} to={to} isActive={() => on(path)} activeClassName="on" aria-current={on(path) ? "page" : undefined}>
      {bottom && <Icon name={icon} />}{label}
      {to === "/tablet" && waiting > 0 && <span className="needs-count" aria-label={`${waiting} ${waiting === 1 ? "thing needs" : "things need"} you`}>{waiting}</span>}
    </NavLink>
  ));
  return (
    <div className="shell">
      <header className="top">
        <Link className="brand" to="/tablet"><Logo />rmfakecloud</Link>
        <nav className="places" aria-label="Main">{place(false)}</nav>
        <span className="top-space" />
        <FindAnything admin={admin} />
        <ServerVersion admin={admin} />
        <div className="who">
          <Tip text={themeLabel[theme]}><button className="btn quiet icon" onClick={cycleTheme} aria-label={themeLabel[theme]}><Icon name={themeIcon[theme]} /></button></Tip>
          <Menu className="btn quiet" label="Account menu" button={<><Icon name="user" /><span className="who-name">{user.UserID}</span></>}
            items={[
              { label: "Your account", onClick: () => history.push("/settings/account") },
              "-",
              { label: "Sign out", onClick: signOut },
            ]} />
        </div>
      </header>
      <main className="main" id="main">
        <PasscodeResets />
        <DocTabs path={path} />
        {children}
      </main>
      <nav className="bottom-places" aria-label="Main">{place(true)}</nav>
    </div>
  );
}
