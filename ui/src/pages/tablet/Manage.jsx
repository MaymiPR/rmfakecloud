import { useState } from "react";
import { useHistory } from "react-router-dom";
import apiService from "../../services/api.service";
import { confirm } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { NameDialog } from "../documents/dialogs";
import { tabletWork } from "../../ui/tabletBusy";
import { Group, StateRow } from "../../ui/integration";

// The Manage folder: the name, the model and id, Tailscale, the tablet's key, Unlink and Unpair.
export function Manage({ device, admin, link, busy, name, onLinks, onChanged, onUnpaired }) {
  const history = useHistory();
  const [renaming, setRenaming] = useState(false);
  const rename = (n) => apiService.renameDevice(device.id, n)
    .then(() => toast.success(n ? `Renamed to "${n}"` : `Name removed, it shows as "${device.product}" again`))
    .catch((e) => toast.error(`Could not rename: ${reason(e)}`))
    .finally(() => { setRenaming(false); onChanged(); });
  // the link's own SSH port on the tablet's Tailscale address, keys only
  const switchTailnet = async (on) => {
    if (on && !await confirm({ title: "Reach it over Tailscale?", text: "Starts a second SSH server on the tablet's Tailscale address, port 2222, that takes this server's key and no passwords. Tailscale must run on the tablet. Your own SSH to the tablet stays as it is.", action: "Turn on" })) return;
    tabletWork(apiService.switchTabletTailnet(device.id, on ? "on" : "off"))
      .then((r) => {
        toast.success(on ? `Reached at ${r.address}` : "Not reached over Tailscale any more");
        if (on && r.tssh === "no") toast.info("For your own SSH at its Tailscale address, turn Tailscale SSH on, on the tablet.");
      })
      .catch((e) => toast.error(reason(e)))
      .finally(onLinks);
  };
  // Unpair: its tokens stop working at once; a tablet linked here is told through the link, any other shows it at
  // its next sync. The row goes from the list; a failure stays on the row.
  const [unpairing, setUnpairing] = useState(false);
  const [unpairFailed, setUnpairFailed] = useState("");
  const tells = admin && !!link?.linked;
  const unpairDesc = tells ? "It stops syncing until it is paired again. The tablet is told now; its link and backups stay."
    : "It stops syncing until it is paired again. On the tablet it will show as disconnected at its next sync.";
  const unpair = async () => {
    const text = tells ? `${unpairDesc} Its interface restarts once.` : unpairDesc;
    if (!await confirm({ title: `Unpair ${name}?`, text, action: "Unpair", danger: true })) return;
    setUnpairing(true);
    setUnpairFailed("");
    apiService.removeDevice(device.id)
      .then((r) => {
        if (r?.tablet === "not-told") toast.info(`Unpaired ${name}. The tablet was not reached (${r.reason}), so it shows as disconnected at its next sync.`);
        else toast.success(`Unpaired ${name}`);
        onUnpaired(device.id);
        history.push("/settings/devices");
      })
      .catch((e) => { setUnpairFailed(`Could not unpair: ${reason(e)}`); setUnpairing(false); });
  };
  const unlink = async () => {
    if (!await confirm({ title: `Unlink ${name}?`, text: "Takes this server's key off the tablet. Syncing goes on, and its backups stay here.", action: "Unlink", danger: true })) return;
    apiService.unlinkTablet(device.id)
      .then((r) => (r.removedFromTablet ? toast.success("Unlinked") : toast.error("Unlinked here; the tablet was not reachable, so its key stays on it")))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // link keys on the tablet this server does not know: an old link's, or another server's
  const others = (link && link.otherKeys) || 0;
  const dropOthers = async () => {
    if (!await confirm({ title: "Remove the other link keys?", text: `Takes ${others === 1 ? "the link key" : `the ${others} link keys`} this server does not know off the tablet. A server still linked to this tablet with one loses its link and must link it again. This server's own key and every other key stay.`, action: "Remove", danger: true })) return;
    apiService.dropOtherKeys(device.id)
      .then((r) => toast.success(r.removed === 1 ? "1 link key removed" : `${r.removed} link keys removed`))
      .catch((e) => toast.error(reason(e)))
      .finally(onLinks);
  };

  return (
    <>
    <Group>
      <StateRow name="Name" desc={device.named ? `Shown here instead of "${device.product}"` : "Shown as its model"}>
        <button className="btn" onClick={() => setRenaming(true)}>Rename</button>
      </StateRow>
      <div className="ob-row ob-row-pair">
        <span className="ob-row-text"><strong>Model</strong><small>{device.product || "reMarkable"}</small></span>
        <span className="ob-row-text"><strong>Device id</strong><small><code>{device.id}</code></small></span>
      </div>
      {admin && link && link.current && (
        <StateRow name="Over Tailscale" desc={link.tailnet ? "Also reached at its Tailscale address, at home or away." : "Reach the tablet at its Tailscale address too, at home or away."}>
          <button className="btn" disabled={busy} onClick={() => switchTailnet(!link.tailnet)}>{link.tailnet ? "Turn off" : "Turn on"}</button>
        </StateRow>
      )}
      {admin && link && link.fingerprint && (
        <div className="ob-row">
          <span className="ob-row-text"><strong>Tablet's key</strong><small><code aria-label="The tablet's key">{link.fingerprint}</code></small></span>
        </div>
      )}
      {admin && link && others > 0 && (
        <StateRow name="Other link keys" desc={`The tablet holds ${others === 1 ? "a link key" : `${others} link keys`} this server does not know, from an old link or another server.`}>
          <button className="btn danger" disabled={busy} onClick={dropOthers}>Remove</button>
        </StateRow>
      )}
      {admin && link && (
        <StateRow name="Unlink" desc="Takes this server's key off the tablet. Syncing goes on.">
          <button className="btn danger" disabled={busy} onClick={unlink}>Unlink</button>
        </StateRow>
      )}
      <StateRow name="Unpair" desc={unpairFailed ? <span className="field-error" role="alert">{unpairFailed}</span> : unpairDesc}>
        <button className="btn danger" disabled={unpairing || (tells && busy)} onClick={unpair}>{unpairing ? "Unpairing" : "Unpair"}</button>
      </StateRow>
    </Group>
      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={device.named ? device.description : ""}
          hint={`Leave empty to show "${device.product}".`} onClose={() => setRenaming(false)} onSave={rename} />
      )}
    </>
  );
}
