// The head of every tablet page: the tablet's name, which opens the list of tablets to switch to, and its five tabs
// (docs/design/spec.html: Tablet). The tab that is open is the one of the folder shown.
import { useEffect, useState } from "react";
import { Link, NavLink, useHistory } from "react-router-dom";
import apiService from "../services/api.service";
import Icon from "./Icon";
import Menu from "./Menu";
import TabletHint from "./TabletHint";
import { rememberTablet, TAB_OF, TABLET_TABS, tabletPath } from "../routes";

const nameOf = (d) => (d.named ? d.description : d.product || d.description || d.id);

// `hint`: the line that says whether now is a good time for changes, for a linked tablet
// `label`: the tablet's name when the page already has it, so a rename shows at once
export default function TabletFrame({ device, section, tabs, hint, label }) {
  const history = useHistory();
  const [list, setList] = useState([]);
  useEffect(() => {
    apiService.listDevices().then((l) => setList(l || [])).catch(() => setList([]));
  }, []);
  useEffect(() => { if (device) rememberTablet(device); }, [device]);
  const here = list.find((d) => d.id === device);
  const name = label || (here ? nameOf(here) : "");
  const shown = TABLET_TABS.filter(([t]) => !tabs || tabs.includes(t));
  // a folder whose tab is not shown (an unlinked tablet's Manage) is part of Overview
  const open = shown.some(([t]) => t === TAB_OF[section]) ? TAB_OF[section] : "";
  const others = list.filter((d) => d.id !== device);
  return (
    <div className="tablet-frame">
      <div className="tablet-head">
        {others.length > 0 ? (
          <Menu className="btn quiet tablet-switch" label="Switch tablet" button={<><span className="tablet-name">{name}</span><Icon name="down" /></>}
            items={[
              ...others.map((d) => ({ label: nameOf(d), onClick: () => history.push(tabletPath(d.id, open)) })),
              "-",
              { label: "Add a tablet", onClick: () => history.push("/settings/devices") },
            ]} />
        ) : <span className="tablet-name">{name}</span>}
        <Link className="btn quiet small" to="/screenshare"><Icon name="screen" />Screen share</Link>
      </div>
      {hint && <TabletHint device={device} />}
      <nav className="tablet-tabs" aria-label={name || "Tablet"}>
        {shown.map(([t, label]) => (
          <NavLink key={t || "overview"} to={tabletPath(device, t)} isActive={() => open === t} aria-current={open === t ? "page" : undefined}
            activeClassName="on">{label}</NavLink>
        ))}
      </nav>
    </div>
  );
}
