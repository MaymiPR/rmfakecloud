import { useCallback, useState } from "react";
import { Link } from "react-router-dom";
import apiService from "../services/api.service";
import { confirm } from "./Dialog";
import { toast } from "./toast";
import { Group, Row } from "./integration";
import PieceRow from "./PieceRow";
import useWhileVisible from "./useWhileVisible";
import { useTabletBusy } from "./tabletBusy";

// An integration's client, installed on the linked tablets through the tablet link: one row per tablet, in the
// install rows' states (PieceRow). Only an admin links tablets; others see nothing here.
export default function TabletInstall({ action, field, client, name, desc, onDone }) {
  const [links, setLinks] = useState(null);
  const [busy, setBusy] = useState(null);
  const working = useTabletBusy();
  const load = useCallback(() => {
    apiService.listTabletLinks()
      .then((r) => setLinks(r.links.filter((l) => l.linked && !l.unpaired)))
      .catch(() => setLinks(false));
  }, []);
  // what the tablet has, as the server last read it, kept current while the page is in view
  useWhileVisible(load, 30000);
  if (!links) return null;
  if (!links.length) {
    return (
      <Group heading="On the tablet">
        <Row name={name} desc={<>Link the tablet in <Link to="/settings/devices">Devices</Link> to install it from here.</>} />
      </Group>
    );
  }
  const install = async (l, replace, anyway) => {
    if (!replace && !anyway && !await confirm({ title: `Install ${name}?`, text: "Writes its files on the tablet and restarts the interface. A new token replaces the one before.", action: "Install and restart" })) return;
    setBusy(l.device);
    toast.info(`Installing ${name}, this takes a minute`);
    apiService.runTabletAction(l.device, action, replace, anyway)
      .then(() => { toast.success(`${name} installed`); if (onDone) onDone(); })
      .catch((e) => toast.error(e.message))
      .finally(() => { setBusy(null); load(); });
  };
  const repair = (l) => {
    setBusy(l.device);
    toast.info(`Repairing ${name}, this takes a minute`);
    apiService.repairTabletConfig(l.device, client)
      .then(() => { toast.success(`${name} repaired`); if (onDone) onDone(); })
      .catch((e) => toast.error(e.message))
      .finally(() => { setBusy(null); load(); });
  };
  return (
    <Group heading="On the tablet">
      {links.map((l) => (
        l.current
          ? <PieceRow key={l.device} name={links.length > 1 ? `${name}, ${l.product}` : name} piece={l.pieces?.[field]} desc={desc} button="Install" current="Reinstall"
            config={l.configs?.[client]} onRepair={() => repair(l)}
            untested={l.tested === false && l.anyway ? l.version : undefined} tried={l.tries?.[field]}
            extra={l.tested === false && !l.anyway ? `Not tested on ${l.version}.` : ""}
            busy={!!busy || working} onRun={l.tested === false && !l.anyway ? undefined : (replace, anyway) => install(l, replace, anyway)} />
          : (
            <Row key={l.device} name={links.length > 1 ? `${name}, ${l.product}` : name} desc="The tablet link has an update first.">
              <Link className="btn" to={`/tablet/${encodeURIComponent(l.device)}`}>Update the link</Link>
            </Row>
          )
      ))}
    </Group>
  );
}
