import { useEffect, useState } from "react";
import apiService from "../../services/api.service";
import { confirm } from "../../ui/Dialog";
import { toast } from "../../ui/toast";
import TabletSlots from "../../ui/TabletSlots";
import { copy } from "../../ui/clientFiles";
import { Group, Row, StateRow } from "../../ui/integration";
import { tabletView } from "./shared";

// The Software folder: automatic updates, the software and the tablet's way back.
export function Software({ device, link, busy, name, state, onLinks }) {
  const { os, updates } = tabletView(link, state);
  // automatic updates: the tablet's own setting and its update service, only on this press and once confirmed. The
  // switch moves at once and holds there until a read of the tablet says the same; a failure puts it back.
  const [wantOff, setWantOff] = useState(null);
  const readOff = updates?.off;
  useEffect(() => { if (wantOff !== null && readOff === wantOff) setWantOff(null); }, [readOff, wantOff]);
  const switchUpdates = async (off) => {
    const ok = await confirm(off
      ? { title: "Turn automatic updates off?", text: "The interface restarts, so the tablet's own Settings show it. A copy of its settings is kept first.", action: "Turn off and restart" }
      : { title: "Turn automatic updates on?", text: "The interface restarts, so the tablet's own Settings show it. A copy of its settings is kept first.", action: "Turn on and restart" });
    if (!ok) return;
    setWantOff(off);
    apiService.runConfirmedTabletAction(device.id, off ? "updates-off" : "updates-on")
      .then((r) => {
        if (r.mods === false) toast.error(`Automatic updates are ${r.autoupdate}, but the mods did not load: restart the interface`);
        else toast.success(`Automatic updates are ${r.autoupdate}`);
        if (r.autoupdate !== (off ? "off" : "on")) setWantOff(null);
        return apiService.readTablet(device.id).catch(() => {});
      })
      .catch((e) => { setWantOff(null); toast.error(`Automatic updates stay ${off ? "on" : "off"}: ${e.message}`); })
      .finally(onLinks);
  };
  const shownOff = wantOff ?? updates?.off;

  return (
      <>
        {updates && (
          <Group>
            <Row name="Automatic updates" desc={wantOff !== null ? "Switching; the interface restarts." : updates.stillRuns ? "Off in its settings, but the update service still runs." : shownOff ? "Updates wait until you install them." : "The tablet installs updates by itself."}>
              <input type="checkbox" className="ob-switch" role="switch" aria-label="Automatic updates" checked={!shownOff} disabled={busy || !link.current || wantOff !== null}
                onChange={(e) => switchUpdates(!e.target.checked)} />
            </Row>
          </Group>
        )}
        <Group>
          {os.map((r) => <StateRow key={r.name} name={r.name} desc={r.desc} tone={r.tone} word={r.word} />)}
          {link.current && link.system && <TabletSlots device={device.id} name={name} busy={busy} />}
        </Group>
      </>
  );
}
