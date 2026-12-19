import { useHistory, useLocation } from "react-router-dom";
import { Users } from "./Users";
import { ServerLog } from "./ServerLog";
import { FontsAndTemplates } from "./FontsAndTemplates";
import { Updates } from "./Updates";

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
          <button key={id} role="tab" aria-selected={tab === id} onClick={() => history.replace(id === "users" ? "/settings/server" : `/settings/server#${id}`)}>{name}</button>
        ))}
      </div>
      {tab === "users" ? <Users /> : tab === "fonts" ? <FontsAndTemplates /> : tab === "updates" ? <div className="ob"><Updates /></div> : <ServerLog />}
    </div>
  );
}
