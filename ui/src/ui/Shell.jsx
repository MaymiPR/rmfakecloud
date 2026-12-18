import { useCallback, useEffect, useState } from "react";
import { Link, NavLink, useHistory, useLocation } from "react-router-dom";
import apiService from "../services/api.service";
import { useAuthState } from "../common/useAuthContext";
import { logout } from "../common/actions";
import Icon from "./Icon";
import Logo from "./Logo";
import Menu from "./Menu";
import Tip from "./Tip";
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
  // for an admin, a newer release or image: one quiet line that opens Users and server at Updates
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
      {update && <Link className="server-update" to="/admin#updates"><span className="update-dot" aria-hidden="true" />Update available: {update}</Link>}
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
          <ServerVersion admin={admin} />
          <div className="who">
            <Menu up className="btn quiet" label="Account menu" button={<><Icon name="user" />{user.UserID}</>}
              items={[
                { label: "Account", onClick: () => history.push("/account") },
                "-",
                { label: "Sign out", onClick: signOut },
              ]} />
            <Tip text={themeLabel[theme]}><button className="btn quiet icon" onClick={cycleTheme} aria-label={themeLabel[theme]}><Icon name={themeIcon[theme]} /></button></Tip>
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
