import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useHistory, useParams } from "react-router-dom";
import apiService from "../../services/api.service";
import Icon from "../../ui/Icon";
import { useAuthState } from "../../common/useAuthContext";
import { toast, reason } from "../../ui/toast";
import { useLiveReload } from "../../ui/live";
import { Group, StatusDot } from "../../ui/integration";
import useWhileVisible from "../../ui/useWhileVisible";
import { UpdateDot } from "../../ui/PieceRow";
import TabletFrame from "../../ui/TabletSwitcher";
import { SECTION_OF, tabletPath } from "../../routes";
import { nameOf, status } from "../tablet/shared";
import { ADD, AddTabletDialog, AddTabletPage, OTHER_WAYS, OtherWays, PairDialog, UnpairedPage } from "../tablet/AddTablet";
import TabletPage from "../tablet/Overview";

// One device on the list: its dot, its name and the way to its page.
function DeviceRow({ device, updates, onOpen }) {
  return (
    <button type="button" className="ob-row ob-nav device-row" onClick={onOpen}>
      <StatusDot state={status(device)} still />
      <span className="ob-row-text"><strong>{nameOf(device)}{updates > 0 && <UpdateDot count={updates} />}</strong></span>
      <Icon name="right" />
    </button>
  );
}

export default function Devices() {
  const { deviceId, section: slug } = useParams();
  // the software folder is "software" in the address
  const section = SECTION_OF[slug] || slug;
  const history = useHistory();
  const [devices, setDevices] = useState(null);
  const [links, setLinks] = useState({});
  const [waiting, setWaiting] = useState([]);
  const [adding, setAdding] = useState(false);
  // the tablet whose Pair steps are open
  const [pairingId, setPairingId] = useState(null);
  const { state: { user } } = useAuthState();
  const admin = !!user && !!user.Roles && user.Roles[0] === "Admin";
  // a tablet Pair waited for: when its link becomes the paired device's, its page goes to Devices
  const waited = useRef(new Set());
  const loadLinks = useCallback(() => {
    if (!admin) return;
    apiService.listTabletLinks()
      .then((r) => {
        setLinks(Object.fromEntries(r.links.filter((l) => l.linked && !l.unpaired).map((l) => [l.device, l])));
        const now = r.links.filter((l) => l.linked && l.unpaired);
        setWaiting(now);
        const gone = [...waited.current].filter((d) => !now.some((l) => l.device === d));
        if (gone.includes(deviceId)) history.push("/settings/devices");
        waited.current = new Set(now.filter((l) => l.pairing).map((l) => l.device));
      })
      .catch(() => { setLinks({}); setWaiting([]); });
  }, [admin, deviceId, history]);
  useEffect(loadLinks, [loadLinks]);

  const load = useCallback((event) => {
    apiService.listDevices().then(setDevices).catch((e) => toast.error(`Could not load the devices: ${reason(e)}`));
    // a tablet paired through the link has its link now
    if (event && event.kind === "device.paired") loadLinks();
  }, [loadLinks]);
  useEffect(() => { load(); }, [load]);
  useLiveReload(load);
  // an unpaired device leaves the list at once
  const dropDevice = (id) => { setDevices((d) => d && d.filter((x) => x.id !== id)); load(); };
  // a tablet that sleeps or wakes changes nothing else: look again every half minute while the page is in view, the
  // links too (their state and updates, as the server last read them; this asks no tablet)
  useWhileVisible(useCallback(() => {
    apiService.listDevices().then(setDevices).catch(() => {});
    loadLinks();
  }, [loadLinks]), 30000);

  const pairingLink = pairingId && (waiting.find((l) => l.device === pairingId) || { device: pairingId });
  const steps = <>
    {adding && <AddTabletDialog onClose={() => { setAdding(false); loadLinks(); }} onLinked={(id) => { setAdding(false); loadLinks(); setPairingId(id); }} />}
    {pairingLink && <PairDialog key={pairingId} link={pairingLink} onClose={() => { setPairingId(null); loadLinks(); }} onLinks={loadLinks} />}
  </>;

  // the steps stay in one place whatever the page shows, so they keep their state while the page changes under them
  // (the tablet pairs, and its page goes to Devices)
  return <>{steps}{view()}</>;

  function view() {
    if (deviceId === OTHER_WAYS) return <OtherWays />;
    if (deviceId === ADD && admin) return <AddTabletPage onDone={loadLinks} />;
    if (deviceId) {
      const unpaired = waiting.find((l) => l.device === deviceId);
      if (unpaired) return <UnpairedPage link={unpaired} onLinks={loadLinks} onPair={() => setPairingId(unpaired.device)} />;
      if (!devices) return <div className="page" />;
      const device = devices.find((d) => d.id === deviceId);
      if (!device) {
        return (
          <div className="page">
            <div className="empty"><strong>This device is not paired</strong><Link to="/settings/devices">All devices</Link></div>
          </div>
        );
      }
      return (
        <>
          <TabletFrame device={device.id} section={section} tabs={admin && links[device.id] ? undefined : [""]} hint={admin && !!links[device.id]} />
          <TabletPage device={device} admin={admin} link={links[device.id]} section={section} onLinks={loadLinks} onChanged={load} onUnpaired={dropDevice} />
        </>
      );
    }

    return (
      <div className="page ob">
        <div className="page-head">
          <div>
            <h1>Devices</h1>
            <p>Your paired tablets and apps.</p>
          </div>
        </div>

        {devices && devices.length === 0 && waiting.length === 0 && <div className="empty"><strong>Nothing is paired yet</strong>{admin ? "Add a tablet to start." : "Pair a tablet with a code, under Other ways to connect."}</div>}
        {devices && (devices.length > 0 || waiting.length > 0) && (
          <Group>
            {devices.map((d) => <DeviceRow key={d.id} device={d} updates={links[d.id]?.updates || 0} onOpen={() => history.push(tabletPath(d.id))} />)}
            {waiting.map((l) => (
              <button key={l.device} type="button" className="ob-row ob-nav device-row" onClick={() => history.push(tabletPath(l.device))}>
                <StatusDot state={{ title: l.pairing ? "Waiting for the tablet" : "Not paired yet" }} still />
                <span className="ob-row-text"><strong>{l.product}</strong><small>{l.pairing ? "Waiting for the tablet" : "Not paired yet"}</small></span>
                <Icon name="right" />
              </button>
            ))}
          </Group>
        )}
        {admin && (
          <div className="ob-actions"><button className="btn primary" onClick={() => history.push(`/settings/devices/${ADD}`)}>Add a tablet</button></div>
        )}

        <div className="other-ways">
          <Group>
            <button type="button" className="ob-row ob-nav" onClick={() => history.push(`/settings/devices/${OTHER_WAYS}`)}>
              <span className="ob-row-text"><strong>Other ways to connect</strong></span>
              <Icon name="right" />
            </button>
          </Group>
        </div>
      </div>
    );
  }
}
