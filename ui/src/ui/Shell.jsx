import { useCallback, useEffect, useState } from "react";
import { Link, NavLink, useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import { useAuthState } from "../common/useAuthContext";
import { logout } from "../common/actions";
import Icon from "./Icon";
import Logo from "./Logo";
import Menu from "./Menu";
import { useLiveReload } from "./live";
import { ago, fullDate } from "./time";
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

// The tablet that talked to the server last, as a dot after the version: filled when it synced in the last 15 minutes,
// hollow otherwise. Its words, with the exact time, are its title and its label; it opens Devices.
function TabletDot() {
  const [devices, setDevices] = useState(null);
  const [, tick] = useState(0);
  const load = useCallback(() => {
    apiService.listDevices().then(setDevices).catch(() => setDevices([]));
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);
  useEffect(() => {
    const id = setInterval(() => tick((n) => n + 1), 60000);
    return () => clearInterval(id);
  }, []);
  if (devices === null) return null;
  const seen = (d) => new Date(d.lastSeen || d.pairedAt || 0).getTime();
  const latest = [...devices].sort((a, b) => seen(b) - seen(a))[0];
  const fresh = !!latest?.lastSeen && Date.now() - seen(latest) < 15 * 60 * 1000;
  const label = !latest ? "No tablet paired"
    : latest.lastSeen ? `${latest.description || "Tablet"}: synced ${ago(latest.lastSeen)}, ${fullDate(latest.lastSeen)}`
      : `${latest.description || "Tablet"}: paired, not synced yet`;
  return <Link className={`tablet-dot${fresh ? " fresh" : ""}`} to="/devices" aria-label={label} title={label} />;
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
  return <span className={`server-dot${up ? " up" : " down"}`} role="status" aria-label={label} title={label} />;
}

// Which server runs, at a glance: whether it answers, the version, and the commit for a build between releases;
// after it, whether the tablet synced lately.
function ServerVersion() {
  const [v, setV] = useState(null);
  const [up, setUp] = useState({ up: null, at: null });
  useEffect(() => {
    const ask = () => apiService.version()
      .then((r) => { setV(r); setUp({ up: true, at: new Date() }); })
      .catch(() => setUp({ up: false, at: new Date() }));
    ask();
    const id = setInterval(ask, 30000);
    return () => clearInterval(id);
  }, []);
  if (!v) return <div className="server-line"><ServerDot {...up} /><TabletDot /></div>;
  const built = v.built && !Number.isNaN(Date.parse(v.built)) ? new Date(v.built) : null;
  const release = `https://github.com/MaymiPR/rmfakecloud-rs/releases/tag/${v.version}`;
  return (
    <div className="server-line">
    <ServerDot {...up} />
    <a className="server-version" href={release} target="_blank" rel="noopener noreferrer"
      title={`${v.name} ${v.version}${v.channel ? `, the ${v.channel} image` : ""}${v.revision ? `, build ${v.revision}` : ""}${built ? `, made ${built.toLocaleString()}` : ""}: opens the release notes of ${v.version}`}>
      {v.version}
      {v.channel && <span className="server-channel">{v.channel}{built ? `, ${built.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${built.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}` : v.revision ? ` ${v.revision}` : ""}</span>}
    </a>
    <TabletDot />
    </div>
  );
}

export default function Shell({ children }) {
  const { state: { user }, dispatch } = useAuthState();
  const [theme, cycleTheme] = useTheme();
  const [open, setOpen] = useState(false);
  const location = useLocation();
  const history = useHistory();
  useEffect(() => setOpen(false), [location.pathname]);
  const admin = user && user.Roles && user.Roles[0] === "Admin";
  const signOut = async () => {
    if (await confirm({ title: "Sign out of rmfakecloud?", action: "Sign out" })) logout(dispatch);
  };
  const item = (to, icon, label) => (
    <NavLink to={to} activeClassName="active"><Icon name={icon} />{label}</NavLink>
  );
  return (
    <div className="shell">
      <div className="topbar">
        <button className="btn quiet icon" aria-label="Open the menu" onClick={() => setOpen(true)}><Icon name="menu" /></button>
        <Link className="brand" to="/documents"><Logo />rmfakecloud</Link>
      </div>
      {open && <button className="scrim" aria-label="Close the menu" onClick={() => setOpen(false)} />}
      <aside className={`side ${open ? "open" : ""}`}>
        <Link className="brand" to="/documents"><Logo />rmfakecloud</Link>
        <nav aria-label="Documents">
          {item("/documents", "files", "My files")}
          {item("/archive", "archive", "Archive")}
          {item("/trash", "trash", "Trash")}
          {item("/activity", "activity", "Activity")}
        </nav>
        <nav aria-label="Tablet">
          {item("/devices", "tablet", "Devices")}
          {item("/screenshare", "screen", "Screen share")}
          {item("/integrations", "plug", "Integrations")}
        </nav>
        {admin && <nav aria-label="Server">{item("/admin", "users", "Users and server")}</nav>}
        <div className="side-end">
          <ServerVersion />
          <div className="who">
            <Menu up className="btn quiet" label="Account menu" button={<><Icon name="user" />{user.UserID}</>}
              items={[
                { label: "Account", onClick: () => history.push("/account") },
                "-",
                { label: "Sign out", onClick: signOut },
              ]} />
            <button className="btn quiet icon" onClick={cycleTheme} title={themeLabel[theme]} aria-label={themeLabel[theme]}><Icon name={themeIcon[theme]} /></button>
          </div>
        </div>
      </aside>
      <main className="main">
        <PasscodeResets />
        {children}
      </main>
    </div>
  );
}
