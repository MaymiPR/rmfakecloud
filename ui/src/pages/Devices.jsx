import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate } from "../ui/time";
import { NameDialog } from "./documents/dialogs";
import { useTablet } from "../ui/clientFiles";
import { Commands, StatusDot, TabletField, TABLET_HELP } from "../ui/integration";

// The reMarkable set up from a terminal, folded away: the setup script of this server, copied to the reMarkable's
// /home, which a software update keeps, so "Repair after update" needs nothing downloaded again.
function AddTablet({ code }) {
  const [tablet, setTablet, at] = useTablet();
  const script = "/home/root/homecloud-setup.sh";
  const setup = [
    `scp homecloud-setup.sh ${at}:${script}`,
    `ssh -t ${at} sh ${script} ${code || "CODE"}`,
  ].join("\n");
  return (
    <details className="fold add-tablet">
      <summary>Add a tablet from a computer</summary>
      <p>For a reMarkable with SSH. The script asks before each change: the Home cloud and pairing patches (software 3.29.1 with xovi), the cloud proxy, and the code above. It never touches the reMarkable's updates or system partitions.</p>
      <p><a className="btn" href="/tablet/setup.sh" download="homecloud-setup.sh"><Icon name="download" />Download homecloud-setup.sh</a></p>
      <TabletField value={tablet} onChange={setTablet} />
      <p className="muted">{TABLET_HELP}</p>
      <Commands label="Commands to add a tablet" text={setup} />
      <h3>Repair after update</h3>
      <p>An update undoes the cloud proxy. This sets it up again:</p>
      <Commands label="Command to repair after an update" text={`ssh -t ${at} sh ${script} --repair`} where="" />
    </details>
  );
}

// A device synced in the last 15 minutes is shown as syncing.
const FRESH = 15 * 60 * 1000;

export default function Devices() {
  const [code, setCode] = useState("");
  const [devices, setDevices] = useState(null);
  const [renaming, setRenaming] = useState(null);

  const newCode = useCallback(() => {
    setCode("");
    apiService.getCode().then(setCode).catch((e) => toast.error(`Could not get a pairing code: ${reason(e)}`));
  }, []);
  const load = useCallback((event) => {
    apiService.listDevices().then(setDevices).catch((e) => toast.error(`Could not load the devices: ${reason(e)}`));
    // a code works once: when a device has used it, show the next one
    if (event && event.kind === "device.paired") newCode();
  }, [newCode]);
  useEffect(() => { newCode(); load(); }, [newCode, load]);
  useLiveReload(load);

  const unpair = async (d) => {
    const name = d.description || "this device";
    if (!await confirm({ title: `Unpair ${name}?`, text: "It stops syncing until it is paired again with a new code. Documents on it stay.", action: "Unpair", danger: true })) return;
    apiService.removeDevice(d.id)
      .then(() => toast.success(`Unpaired ${name}`))
      .catch((e) => toast.error(`Could not unpair: ${reason(e)}`))
      .finally(load);
  };

  const rename = (d, name) => apiService.renameDevice(d.id, name)
    .then(() => toast.success(name ? `Renamed to "${name}"` : `Name removed, it shows as "${d.model}" again`))
    .catch((e) => toast.error(`Could not rename: ${reason(e)}`))
    .finally(() => { setRenaming(null); load(); });

  return (
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Devices</h1>
          <p>Your paired tablets and apps.</p>
        </div>
      </div>

      {devices && devices.length === 0 && <div className="empty"><strong>Nothing is paired yet</strong>Pair a tablet with the code below.</div>}
      {devices && devices.length > 0 && (
        <table className="ruled">
          <thead><tr><th>Device</th><th>Status</th><th className="hide-small">Paired</th><th /></tr></thead>
          <tbody>
            {devices.map((d) => {
              const fresh = !!d.lastSeen && Date.now() - new Date(d.lastSeen).getTime() < FRESH;
              return (
                <tr key={d.id}>
                  <td>
                    <span className="name-cell"><Icon name="tablet" /><span title={d.id}>{d.description || d.id}{d.named && <small className="muted"> ({d.model})</small>}</span></span>
                  </td>
                  <td className="num" title={fullDate(d.lastSeen)}>
                    <span className="device-status"><StatusDot state={fresh ? { mood: "ok", title: "Syncing" } : { mood: "off", title: "Not synced lately" }} />{d.lastSeen ? `Synced ${ago(d.lastSeen)}` : "Not synced yet"}</span>
                  </td>
                  <td className="num hide-small" title={fullDate(d.pairedAt)}>{d.pairedAt ? ago(d.pairedAt) : "Before this was tracked"}</td>
                  <td className="row-actions">
                    <button className="btn small" onClick={() => setRenaming(d)}>Rename</button>
                    <button className="btn small danger" onClick={() => unpair(d)}>Unpair</button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}

      <h2>Add a device</h2>
      <p>On the tablet: Settings, Account, then pair and type this code. It works once, for a few minutes.</p>
      <div className="code">
        <output aria-label="Pairing code" aria-live="polite">{code}</output>
        <button className="btn" onClick={newCode}><Icon name="refresh" />New code</button>
      </div>

      <AddTablet code={code} />

      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={renaming.named ? renaming.description : ""}
          hint={`Shown here. Leave empty to show "${renaming.model}". The device itself is not changed.`}
          onClose={() => setRenaming(null)} onSave={(name) => rename(renaming, name)} />
      )}
    </div>
  );
}
