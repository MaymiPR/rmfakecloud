import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import Tip from "../ui/Tip";
import Icon from "../ui/Icon";
import { confirm, Dialog } from "../ui/Dialog";
import { useAuthState } from "../common/useAuthContext";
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

// The tablet link: this server's own SSH key on the tablet, limited to the link's actions. First the address, which
// pins the tablet's host key; then the root password, used once, or a command to paste on the tablet instead.
function LinkDialog({ device, onClose, onLinked }) {
  const [address, setAddress] = useState("");
  const [probed, setProbed] = useState(null);
  const [password, setPassword] = useState("");
  const [error, setError] = useState(null);
  const [busy, setBusy] = useState(false);
  const [paste, setPaste] = useState(null);
  const run = async (work) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(e.message);
      if (e.pasteCommand) setPaste(e.pasteCommand);
    }
    setBusy(false);
  };
  const probe = () => run(async () => {
    const p = await apiService.probeTablet(device.id, address);
    setProbed(p);
    setPaste(null);
  });
  const done = (info) => {
    toast.success(`Linked, software ${info.version}`);
    onLinked();
  };
  const link = () => run(async () => {
    const pw = password;
    setPassword("");
    done(await apiService.linkTablet(device.id, pw));
  });
  const check = () => run(async () => done(await apiService.checkTablet(device.id)));
  const name = device.description || "this tablet";
  const footer = !probed
    ? <><button type="button" className="btn" onClick={onClose}>Cancel</button><button type="submit" className="btn primary" disabled={busy || !address.trim()}>Connect</button></>
    : <><button type="button" className="btn" onClick={onClose}>Cancel</button><button type="submit" className="btn primary" disabled={busy || !password}>Link</button></>;
  return (
    <Dialog title={`Link ${name}`} onClose={onClose} onSubmit={probed ? link : probe} footer={footer}>
      <p className="muted">Lets this server run fixed actions on the tablet from here. It puts its own key on the tablet, limited to those actions; Unlink takes it off.</p>
      {!probed && (
        <label className="field">
          <span>Tablet address</span>
          <input type="text" value={address} autoFocus placeholder="10.11.99.1" onChange={(e) => setAddress(e.target.value)} />
          <small>{TABLET_HELP} Not a Tailscale address: Tailscale SSH answers there instead of the tablet.</small>
        </label>
      )}
      {probed && (
        <>
          <p>Host key <code className="fingerprint">{probed.fingerprint}</code>, kept: a tablet answering with another key is refused.</p>
          <p>Linking writes on the tablet:</p>
          <ul className="link-plan">
            {probed.plan.steps.map((s) => <li key={s.path}><code>{s.path}</code>: {s.what}</li>)}
          </ul>
          <label className="field">
            <span>The tablet's root password</span>
            <input type="password" value={password} autoFocus autoComplete="off" onChange={(e) => setPassword(e.target.value)} />
            <small>Settings, Help, About, Copyrights and licenses. Used once to put the key on the tablet, never kept.</small>
          </label>
        </>
      )}
      {error && <div className="notice error" role="alert">{error}</div>}
      {(paste || probed?.pasteCommand) && probed && (
        <details className="fold" open={!!paste}>
          <summary>Without the password</summary>
          <p>In an SSH session on the tablet (<code>ssh root@{address.trim() || "10.11.99.1"}</code>), paste this, then check the link:</p>
          <Commands label="Command that links the tablet" text={paste || probed.pasteCommand} where="" />
          <p><button type="button" className="btn" onClick={check} disabled={busy}>Check the link</button></p>
        </details>
      )}
    </Dialog>
  );
}

// A device is shown green while it is connected (its notification socket is open, as the tablet keeps it while
// awake), or when it used the sync api in the last 15 minutes (an app without the socket).
const FRESH = 15 * 60 * 1000;

export default function Devices() {
  const [code, setCode] = useState("");
  const [devices, setDevices] = useState(null);
  const [renaming, setRenaming] = useState(null);
  const [linking, setLinking] = useState(null);
  const [links, setLinks] = useState({});
  const { state: { user } } = useAuthState();
  const admin = !!user && !!user.Roles && user.Roles[0] === "Admin";
  const loadLinks = useCallback(() => {
    if (!admin) return;
    apiService.listTabletLinks()
      .then((r) => setLinks(Object.fromEntries(r.links.filter((l) => l.linked).map((l) => [l.device, l]))))
      .catch(() => setLinks({}));
  }, [admin]);
  useEffect(loadLinks, [loadLinks]);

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
  // a tablet that sleeps or wakes changes nothing else: look again every minute
  useEffect(() => {
    const id = setInterval(() => apiService.listDevices().then(setDevices).catch(() => {}), 60000);
    return () => clearInterval(id);
  }, []);

  const unpair = async (d) => {
    const name = d.description || "this device";
    if (!await confirm({ title: `Unpair ${name}?`, text: "It stops syncing until it is paired again with a new code. Documents on it stay.", action: "Unpair", danger: true })) return;
    apiService.removeDevice(d.id)
      .then(() => toast.success(`Unpaired ${name}`))
      .catch((e) => toast.error(`Could not unpair: ${reason(e)}`))
      .finally(load);
  };

  const checkLink = (d) => apiService.checkTablet(d.id)
    .then((i) => toast.success(`The link works, software ${i.version}`))
    .catch((e) => toast.error(e.message))
    .finally(loadLinks);
  // An action says what it reads and writes before it runs.
  const fetchTemplates = async (d) => {
    let plan;
    try {
      plan = await apiService.tabletActionPlan(d.id, "fetch-templates");
    } catch (e) {
      return toast.error(e.message);
    }
    const said = plan.steps.map((s) => (s.kind === "read" ? `Reads ${s.path}: ${s.what}.` : s.kind === "write" ? `Writes ${s.path}: ${s.what}.` : `Keeps ${s.what}.`));
    const writes = plan.steps.some((s) => s.kind === "write");
    if (!await confirm({ title: `Fetch the templates of ${d.description || "this tablet"}?`, text: [...said, writes ? "" : "Nothing on the tablet changes."].join(" ").trim(), action: "Fetch templates" })) return;
    toast.info("Fetching the templates");
    apiService.runTabletAction(d.id, "fetch-templates")
      .then((r) => {
        toast.success(`Fetched ${r.saved.length} ${r.saved.length === 1 ? "template" : "templates"}`);
        for (const f of r.refused) toast.error(`${f.file}: ${f.reason}`);
      })
      .catch((e) => toast.error(e.message));
  };
  const unlink = async (d) => {
    if (!await confirm({ title: `Unlink ${d.description || "this tablet"}?`, text: "Takes this server's key off the tablet. Syncing is not changed.", action: "Unlink", danger: true })) return;
    apiService.unlinkTablet(d.id)
      .then((r) => (r.removedFromTablet ? toast.success("Unlinked") : toast.error("Unlinked here; the tablet was not reachable, so its key stays on it until it is linked again")))
      .catch((e) => toast.error(e.message))
      .finally(loadLinks);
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
          <thead><tr><th>Device</th><th /></tr></thead>
          <tbody>
            {devices.map((d) => {
              const recent = !!d.lastSeen && Date.now() - new Date(d.lastSeen).getTime() < FRESH;
              const online = d.connected || recent;
              const said = d.connected ? "Connected now" : d.lastSeen ? `Active ${ago(d.lastSeen)}, ${fullDate(d.lastSeen)}` : "Not active yet";
              const paired = d.pairedAt ? `paired ${ago(d.pairedAt)}` : "paired before this was tracked";
              return (
                <tr key={d.id}>
                  <td>
                    <span className="name-cell device-name">
                      <StatusDot state={online ? { mood: "ok", title: `${said}; ${paired}` } : { mood: "off", title: `${said}; ${paired}` }} />
                      <Tip text={d.id}><span>{d.description || d.id}{d.named && <small className="muted"> ({d.model})</small>}</span></Tip>
                    </span>
                    {links[d.id] && <Tip text={`Host key ${links[d.id].fingerprint}`}><small className="muted device-link">Linked, software {links[d.id].version}</small></Tip>}
                  </td>
                  <td className="row-actions">
                    {admin && !links[d.id] && <button className="btn small" onClick={() => setLinking(d)}>Link</button>}
                    {admin && links[d.id] && <button className="btn small" onClick={() => fetchTemplates(d)}>Fetch templates</button>}
                    {admin && links[d.id] && <button className="btn small" onClick={() => checkLink(d)}>Check link</button>}
                    {admin && links[d.id] && <button className="btn small" onClick={() => unlink(d)}>Unlink</button>}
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

      {linking && <LinkDialog device={linking} onClose={() => setLinking(null)} onLinked={() => { setLinking(null); loadLinks(); }} />}
      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={renaming.named ? renaming.description : ""}
          hint={`Shown here. Leave empty to show "${renaming.model}". The device itself is not changed.`}
          onClose={() => setRenaming(null)} onSave={(name) => rename(renaming, name)} />
      )}
    </div>
  );
}
