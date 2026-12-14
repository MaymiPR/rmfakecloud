import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import Icon from "../ui/Icon";
import { confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate } from "../ui/time";
import { NameDialog } from "./documents/dialogs";
import { useTablet } from "../ui/clientFiles";
import { Commands, TabletField, TABLET_HELP } from "../ui/integration";

// The reMarkable set up from a terminal: the setup script of this server, copied to the reMarkable's /home, which a
// software update keeps, so "Repair after update" needs nothing downloaded again.
function AddTablet({ code }) {
  const [tablet, setTablet, at] = useTablet();
  const script = "/home/root/homecloud-setup.sh";
  const setup = [
    `scp homecloud-setup.sh ${at}:${script}`,
    `ssh -t ${at} sh ${script} ${code || "CODE"}`,
  ].join("\n");
  return (
    <section className="add-tablet" aria-label="Add a tablet">
      <h2>Add a tablet</h2>
      <p>For a reMarkable with SSH, from a computer. The script prints each change and makes it only after you answer y: the patches for the Home cloud panel and pairing (software 3.29.1 with xovi), the cloud proxy's hosts entries and certificate (through the proxy's own installer), and the code above, so the reMarkable pairs without typing it. It never touches the reMarkable's updates or system partitions.</p>
      <p><a className="btn" href="/tablet/setup.sh" download="homecloud-setup.sh"><Icon name="download" />Download homecloud-setup.sh</a></p>
      <TabletField value={tablet} onChange={setTablet} />
      <p className="muted">{TABLET_HELP}</p>
      <Commands label="Commands to add a tablet" text={setup} />
      <h3>Repair after update</h3>
      <p>A software update undoes the hosts entries and the certificate. This runs the cloud proxy step again:</p>
      <Commands label="Command to repair after an update" text={`ssh -t ${at} sh ${script} --repair`} where="" />
    </section>
  );
}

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
          <p>Pair a tablet or an app with this code. It works once and for a few minutes.</p>
        </div>
      </div>

      <div className="code">
        <output aria-label="Pairing code" aria-live="polite">{code}</output>
        <button className="btn" onClick={newCode}><Icon name="refresh" />New code</button>
      </div>
      <ol className="steps">
        <li>On the tablet, open Settings, then Account (on older software: General, then Account).</li>
        <li>Choose to pair or connect the device and type the code above.</li>
        <li>The tablet shows up below and starts syncing.</li>
      </ol>

      <AddTablet code={code} />

      <h2>Paired devices</h2>
      {devices && devices.length === 0 && <div className="empty"><strong>Nothing is paired yet</strong>Use the code above on your tablet.</div>}
      {devices && devices.length > 0 && (
        <table className="ruled">
          <thead><tr><th>Device</th><th className="hide-small">Paired</th><th>Last sync</th><th /></tr></thead>
          <tbody>
            {devices.map((d) => (
              <tr key={d.id}>
                <td>
                  <span className="name-cell"><Icon name="tablet" /><span title={d.id}>{d.description || d.id}{d.named && <small className="muted"> ({d.model})</small>}</span></span>
                </td>
                <td className="num hide-small" title={fullDate(d.pairedAt)}>{d.pairedAt ? ago(d.pairedAt) : "Before this was tracked"}</td>
                <td className="num" title={fullDate(d.lastSeen)}>{d.lastSeen ? ago(d.lastSeen) : "Not yet"}</td>
                <td className="row-actions">
                  <button className="btn small" onClick={() => setRenaming(d)}>Rename</button>
                  <button className="btn small danger" onClick={() => unpair(d)}>Unpair</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={renaming.named ? renaming.description : ""}
          hint={`Shown here and in the sidebar. Leave empty to show "${renaming.model}". The device itself is not changed.`}
          onClose={() => setRenaming(null)} onSave={(name) => rename(renaming, name)} />
      )}
    </div>
  );
}
