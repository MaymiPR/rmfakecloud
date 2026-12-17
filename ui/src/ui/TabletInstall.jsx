import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import apiService from "../services/api.service";
import { confirm } from "./Dialog";
import { toast } from "./toast";
import { Group, Row } from "./integration";
import { useTabletBusy } from "./tabletBusy";

// An integration's client, installed on the linked tablets through the tablet link: one row per tablet, with its
// version once installed. Only an admin links tablets; others see nothing here.
export default function TabletInstall({ action, field, name, desc, version, onDone }) {
  const [links, setLinks] = useState(null);
  const [busy, setBusy] = useState(null);
  const working = useTabletBusy();
  const load = useCallback(() => {
    apiService.listTabletLinks()
      .then((r) => setLinks(r.links.filter((l) => l.linked && !l.unpaired)))
      .catch(() => setLinks(false));
  }, []);
  useEffect(load, [load]);
  if (!links) return null;
  if (!links.length) {
    return (
      <Group heading="On the tablet">
        <Row name={name} desc={<>Link the tablet in <Link to="/devices">Devices</Link> to install it from here.</>} />
      </Group>
    );
  }
  const install = async (l) => {
    if (!await confirm({ title: `Install ${name}?`, text: "Writes its files on the tablet and restarts the interface. A new token replaces the one before.", action: "Install and restart" })) return;
    setBusy(l.device);
    toast.info(`Installing ${name}, this takes a minute`);
    apiService.runTabletAction(l.device, action)
      .then(() => { toast.success(`${name} installed`); load(); if (onDone) onDone(); })
      .catch((e) => toast.error(e.message))
      .finally(() => setBusy(null));
  };
  return (
    <Group heading="On the tablet">
      {links.map((l) => {
        const has = l[field];
        return (
          <Row key={l.device} name={links.length > 1 ? `${name}, ${l.product}` : name} desc={has ? `Installed, ${has}.` : desc}>
            {!l.current
              ? <Link className="btn" to={`/devices/${l.device}`}>Link again first</Link>
              : has !== version && (
                <button type="button" className="btn" disabled={!!busy || working} onClick={() => install(l)}>
                  {busy === l.device ? "Installing…" : has ? "Update" : "Install"}
                </button>
              )}
          </Row>
        );
      })}
    </Group>
  );
}
