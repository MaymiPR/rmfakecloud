import { useEffect, useRef, useState } from "react";
import apiService from "../../services/api.service";
import { confirm, Dialog } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import TabletConfig from "../../ui/TabletConfig";
import TabletFiles from "../../ui/TabletFiles";
import { tabletWork } from "../../ui/tabletBusy";
import { Group, Mark, Options, Row, StateRow } from "../../ui/integration";
import PieceRow from "../../ui/PieceRow";
import { misfit, rustTool, tabletView } from "./shared";
import { SYSTEM } from "./AddTablet";

// The cloud proxy again, after a software update undid it.
async function reapplyProxy(id, replace, done) {
  if (!replace && !await confirm({ title: "Reconnect the cloud proxy?", text: SYSTEM, action: "Reconnect and restart" })) return;
  toast.info("Reconnecting, this takes a minute");
  apiService.runTabletAction(id, "reapply", replace)
    .then(() => toast.success("The cloud proxy is set up again"))
    .catch((e) => toast.error(e.message))
    .finally(() => done && done());
}

// Check OS: whether the mods on the tablet work on another software, from the package list; nothing on the tablet is
// asked or changed.
const CHECKED = { works: ["good", "Works"], other: ["warn", "Other version"], none: ["bad", "Does not work"], unknown: ["unknown", "Not known"] };
function CheckOs({ device, now, onClose }) {
  const [version, setVersion] = useState("");
  const [result, setResult] = useState(null);
  const [working, setWorking] = useState(false);
  const check = () => {
    if (!version.trim()) return;
    setWorking(true);
    apiService.modsCheckOs(device, version.trim())
      .then(setResult)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(false));
  };
  return (
    <Dialog title="Check software" onClose={onClose} onSubmit={check}
      footer={<><button type="button" className="btn" onClick={onClose}>Close</button>
        <button type="submit" className="btn primary" disabled={!version.trim() || working}>Check</button></>}>
      <label className="field">
        <span>Software version</span>
        <input type="text" value={version} autoFocus placeholder="3.30.0.1" inputMode="decimal" onChange={(e) => setVersion(e.target.value)} />
        <small>Before an update: which of the tablet's mods work on it.{now ? ` It runs ${now} now.` : ""}</small>
      </label>
      {result && (
        result.rows.length === 0 ? <p className="sheet-text">No mods are installed.</p> : (
          <ul className="backup-list" aria-label="Mods on that software">
            {result.rows.map((r) => {
              const [tone, word] = CHECKED[r.state] || CHECKED.unknown;
              return (
                <li key={r.name}>
                  <span><strong>{r.name}</strong><small>{r.state === "other" ? `Needs version ${r.version}.` : r.why ? `${r.why[0].toUpperCase()}${r.why.slice(1)}.` : `Version ${r.installed}.`}</small></span>
                  <div className="state-st"><Mark tone={tone}>{word}</Mark></div>
                </li>
              );
            })}
          </ul>
        )
      )}
    </Dialog>
  );
}

// What a tool on the tablet printed: the hash table's build, xovi's debug start, Vellum's reenable.
function OutputDialog({ title, result, onClose }) {
  return (
    <Dialog title={title} onClose={onClose} footer={<button type="button" className="btn primary" onClick={onClose}>Close</button>}>
      <p className="sheet-text">{result.code === 0 ? "It finished." : `It ended with code ${result.code}.`}</p>
      {result.output ? <pre className="tool-output" aria-label="Output">{result.output}</pre> : <p className="sheet-text">It printed nothing.</p>}
    </Dialog>
  );
}

// Uninstall Vellum: the mods it installed stay, or go with it; the button names what is removed.
function UninstallVellum({ onClose, onUninstall }) {
  const [all, setAll] = useState(false);
  return (
    <Dialog title="Uninstall Vellum?" onClose={onClose} onSubmit={() => onUninstall(all)}
      footer={<><button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn danger">{all ? "Remove Vellum and its mods" : "Remove Vellum"}</button></>}>
      <Options label="What goes" stacked value={all ? "all" : "keep"} order={["keep", "all"]} onChange={(v) => setAll(v === "all")}
        options={{
          keep: <span className="ob-row-text"><strong>Keep the mods</strong><small>Only Vellum goes. The mods stay and keep working.</small></span>,
          all: <span className="ob-row-text"><strong>Remove the mods too</strong><small>Vellum and every mod it installed, xovi and AppLoad among them.</small></span>,
        }} />
    </Dialog>
  );
}

// A tool on the tablet whose output is worth reading, with the dialog that shows it.
function useTool(device, onLinks) {
  const [output, setOutput] = useState(null);
  // a tool on the tablet whose output is worth reading: the hash table's build, xovi's debug start, Vellum's reenable
  const runTool = async (action, ask, title) => {
    if (!await confirm(ask)) return;
    toast.info(`${title}: this can take a few minutes`);
    tabletWork(apiService.runTabletAction(device.id, action))
      .then((r) => setOutput({ title, result: r }))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const toolDialog = output && <OutputDialog title={output.title} result={output.result} onClose={() => setOutput(null)} />;
  return { runTool, setOutput, toolDialog };
}

// The Cloud folder: Sync now, what a software update undid, and the cloud connection's pieces.
export function Cloud({ device, link, busy, state, onLinks }) {
  const { sync, configs } = tabletView(link, state);
  // Sync now: the server tells the tablet to sync, as after a change made elsewhere
  const syncNow = () => apiService.syncDevice(device.id)
    .then(() => toast.success("The tablet syncs now"))
    .catch((e) => toast.error(reason(e)));
  // the patches are written first; the interface restarts only when the owner says so
  const installPatches = async (replace, anyway) => {
    // tried on software it was not tested on: one run installs, restarts and checks, and puts back what did not work
    if (anyway) {
      toast.info("Installing the patches and restarting the interface, this takes a minute");
      try {
        await apiService.runTabletAction(device.id, "install-patches", replace, true);
        toast.success("Patches installed: the interface runs with them");
      } catch (e) {
        toast.error(e.message);
      }
      return onLinks();
    }
    let plan;
    try {
      plan = await apiService.tabletActionPlan(device.id, "install-patches");
    } catch (e) {
      return toast.error(e.message);
    }
    const n = plan.steps.filter((s) => s.kind === "write").length;
    const again = link?.pieces?.patches?.state === "current";
    if (!replace && !await confirm({ title: again ? "Reinstall the patches?" : "Install patches?", text: `Writes ${n} patches under /home/root. They load when the interface restarts.`, action: again ? "Reinstall" : "Install" })) return;
    try {
      await apiService.runTabletAction(device.id, "install-patches", replace || again);
    } catch (e) {
      return toast.error(e.message);
    }
    toast.success("Patches installed");
    onLinks();
    if (!await confirm({ title: "Restart the interface now?", text: "Loads the patches. The screen goes blank for a moment.", action: "Restart" })) return;
    apiService.runTabletAction(device.id, "restart")
      .then(() => toast.success("The interface restarts"))
      .catch((e) => toast.error(e.message));
  };
  // after the software changed: what it undid, set up again on the owner's press only, never by itself. The patches go
  // first, then the cloud proxy, whose installer restarts the interface and so loads them; without it the interface
  // restarts on its own step
  const changed = link?.softwareChanged;
  // a restart into the other slot on the same software: that slot's system has none of the cloud connection either
  const slotOnly = !!changed?.slotFrom && changed.from === changed.to;
  const slotLetter = (n) => (n === 2 ? "A" : n === 3 ? "B" : String(n));
  const vellum = link?.system?.vellum === "yes";
  const redoAfterUpdate = async () => {
    const left = changed.left;
    const steps = [
      left.includes("patches") && "reinstalls the patches (the Home cloud page and pairing)",
      vellum && "re-enables the system partition mods (Vellum's packages, such as Tailscale)",
      left.includes("proxy") && "reconnects the cloud proxy: /etc/hosts, its service and certificates",
      "restarts the interface",
    ].filter(Boolean);
    const title = slotOnly ? `Reconnect in slot ${slotLetter(changed.slot)}?` : `Reconnect after the update to ${changed.to}?`;
    if (!await confirm({ title, text: `The tablet ${steps.join(", then ")}. The screen goes blank for a moment.`, action: "Reconnect" })) return;
    toast.info("Reconnecting, this takes a minute");
    try {
      if (left.includes("patches")) await tabletWork(apiService.runTabletAction(device.id, "install-patches", true));
      if (vellum) await tabletWork(apiService.runTabletAction(device.id, "vellum-reenable"));
      await tabletWork(left.includes("proxy") ? apiService.runTabletAction(device.id, "reapply", true) : apiService.runTabletAction(device.id, "restart"));
      toast.success("The cloud connection and patches are set up again");
    } catch (e) {
      toast.error(e.message);
    }
    onLinks();
  };
  // a client's config.qml written again with a new token, the interface restarted, the file checked
  const repair = (client, what) => {
    toast.info(`Repairing ${what}, this takes a minute`);
    apiService.repairTabletConfig(device.id, client)
      .then(() => toast.success(`${what} repaired`))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };

  return (
      <>
        <Group>
          <StateRow name="Sync" desc={state.title} tone={sync[0]} word={sync[1]}>
            <button className="btn" disabled={busy} onClick={syncNow}>Sync now</button>
          </StateRow>
        </Group>
        {changed && (
          <Group>
            {slotOnly ? (
              <StateRow name={`Restarted into slot ${slotLetter(changed.slot)}`}
                desc={`From slot ${slotLetter(changed.slotFrom)}, the same software. Reconnect to put the cloud connection and patches back: Restart brings the mods back, but not the cloud connection's hosts, proxy and certificate${vellum ? ", and Reconnect also re-enables Vellum's packages" : ""}.`}
                tone="warn" word="Reconnect">
                <button className="btn" disabled={busy || !link.current} onClick={redoAfterUpdate}>Reconnect</button>
              </StateRow>
            ) : (
            <StateRow name={`Software changed to ${changed.to}`} desc={`From ${changed.from}. Reconnect to put the cloud connection and patches back: an update undoes them.`} tone="warn" word="Reconnect">
              <button className="btn" disabled={busy || !link.current} onClick={redoAfterUpdate}>Reconnect</button>
            </StateRow>
            )}
          </Group>
        )}
        <Group heading="Cloud connection">
          <PieceRow name="Patches" piece={link.pieces?.patches} desc="The Home cloud page and pairing." button="Install patches" current="Reinstall patches" busy={busy}
            untested={link.tested === false && link.anyway ? link.version : undefined} tried={link.tries?.patches}
            extra={[link.pieces?.patches?.state === "current" ? "Reinstall reapplies the Home cloud patches only." : "", link.tested === false ? misfit(link) : ""].filter(Boolean).join(" ")} config={configs.homecloud} onRepair={link.current ? () => repair("homecloud", "the Home cloud page") : undefined}
            onRun={link.current && (link.tested !== false || link.anyway) ? installPatches : undefined} />
          <PieceRow name="Cloud proxy" piece={link.pieces?.proxy} desc="Set it up again after a software update." button="Reconnect" busy={busy}
            current="Reconnect" extra={rustTool(link.pieces?.proxy, "rmfakecloud-proxy repair")}
            onRun={link.current && !link.pieces?.proxy?.tool ? (r) => reapplyProxy(device.id, r, onLinks) : undefined} />
        </Group>
      </>
  );
}

// The Interface folder: what the interface runs, the sleep screen, and the Extras.
export function Interface({ device, link, busy, state, onLinks }) {
  const picker = useRef(null);
  const { configs, iface, pieces, offered, updatable } = tabletView(link, state);
  const { runTool, toolDialog } = useTool(device, onLinks);
  // the interface started again, through xovi when the tablet has it, so the mods load; each start counts against
  // the tablet's own limit, so it is asked first
  const restart = async (what) => {
    if (!await confirm({ title: `Restart ${what}?`, text: "The screen goes blank for a moment. The mods load when they are installed.", action: "Restart" })) return;
    apiService.runTabletAction(device.id, "restart")
      .then(() => toast.success("The interface restarts"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // the interface without the mods, until it restarts
  const stopMods = async () => {
    if (!await confirm({ title: "Stop the mods?", text: "The interface starts without them until its next restart. The screen goes blank for a moment.", action: "Stop the mods" })) return;
    tabletWork(apiService.runTabletAction(device.id, "stock-start"))
      .then(() => toast.success("The interface runs without the mods"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const rebuildTable = () => runTool("rebuild-hashtable",
    { title: "Rebuild the hash table?", text: "The tablet asks for its passcode: type it there. Then the interface restarts.", action: "Rebuild and restart" }, "Hash table");
  // the sleep screen: a PNG the owner picks, or the tablet's own again
  const setSleepScreen = async (file) => {
    if (!file) return;
    if (file.type !== "image/png") return toast.error("Choose a PNG picture.");
    if (!await confirm({ title: "Use this sleep screen?", text: `${file.name} shows while the tablet sleeps. The interface restarts to read it.`, action: "Set and restart" })) return;
    tabletWork(apiService.setSleepScreen(device.id, file))
      .then(() => toast.success("Sleep screen set"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const resetSleepScreen = async () => {
    if (!await confirm({ title: "Use the tablet's own sleep screen?", text: "The interface restarts to read it.", action: "Reset and restart" })) return;
    tabletWork(apiService.runTabletAction(device.id, "sleep-screen-reset"))
      .then(() => toast.success("The tablet's own sleep screen again"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // a client's config.qml written again with a new token, the interface restarted, the file checked
  const repair = (client, what) => {
    toast.info(`Repairing ${what}, this takes a minute`);
    apiService.repairTabletConfig(device.id, client)
      .then(() => toast.success(`${what} repaired`))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // an optional piece installed or updated on its own row: asked first, as its install restarts the interface
  const installPiece = async (p, replace, anyway) => {
    const verb = pieces[p.field]?.state === "update" ? "Update" : "Install";
    const token = p.client ? " A new token replaces the one before." : "";
    if (!replace && !anyway && !await confirm({ title: `${verb} ${p.name}?`, text: `Writes its files on the tablet and restarts the interface.${token}`, action: `${verb} and restart` })) return;
    toast.info(`${verb === "Update" ? "Updating" : "Installing"} ${p.name}, this takes a minute`);
    apiService.runTabletAction(device.id, p.action, replace, anyway)
      .then(() => toast.success(`${p.name} ${verb === "Update" ? "updated" : "installed"}`))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const removePiece = async (p) => {
    if (!await confirm({ title: `Remove ${p.name}?`, text: "Takes its files off the tablet and restarts the interface.", action: "Remove and restart", danger: true })) return;
    apiService.runTabletAction(device.id, p.remove)
      .then(() => toast.success(`${p.name} removed`))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // Update all: every installed piece with an update in one run, the interface restarted once by the last one
  // (triple-tap restarts it by itself, so it goes last)
  const updateAll = async () => {
    const list = updatable.map((p) => `${p.name} ${pieces[p.field].installed || ""} to ${pieces[p.field].pinned}`.replace("  ", " ")).join(", ");
    if (!await confirm({ title: "Update all?", text: `Updates ${list}. The interface restarts once.`, action: "Update all and restart" })) return;
    const order = [...updatable.filter((p) => p.field !== "tripletap"), ...updatable.filter((p) => p.field === "tripletap")];
    toast.info(`Updating ${order.map((p) => p.name).join(", ")}, this takes a few minutes`);
    let held = false;
    try {
      for (const [i, p] of order.entries()) {
        const later = i < order.length - 1;
        await apiService.runTabletAction(device.id, p.action, false, false, later);
        held = later;
      }
      toast.success(`Updated ${order.map((p) => p.name).join(", ")}`);
    } catch (e) {
      toast.error(held ? `${e.message}. Restart the interface to load what was updated.` : e.message);
    } finally {
      onLinks();
    }
  };

  return (
    <>
      <>
      <Group>
        {iface.map((r) => (
          <StateRow key={r.name} name={r.name} desc={r.desc} tone={r.tone} word={r.word}>
            {link.current && r.name === "reMarkable UI" && <button className="btn" disabled={busy} onClick={() => restart("the reMarkable UI")}>Restart</button>}
            {link.current && r.name === "Mods" && link.system?.mods === "yes" && <button className="btn quiet" disabled={busy} onClick={stopMods}>Stop</button>}
            {link.current && r.name === "Mods" && <button className="btn" disabled={busy} onClick={() => restart("with mods")}>Restart</button>}
            {link.current && r.name === "Hash table" && <button className={`btn${r.tone === "good" ? " quiet" : ""}`} disabled={busy} onClick={rebuildTable}>Rebuild</button>}
          </StateRow>
        ))}
        {link.current && (
          <StateRow name="Sleep screen" desc="A PNG the tablet shows while it sleeps.">
            <button className="btn quiet" disabled={busy} onClick={resetSleepScreen}>Reset</button>
            <button className="btn" disabled={busy} onClick={() => picker.current?.click()}>Choose</button>
            <input ref={picker} type="file" accept="image/png" hidden aria-label="Sleep screen picture"
              onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; setSleepScreen(f); }} />
          </StateRow>
        )}
      </Group>
      <Group heading="Extras">
        {link.current && updatable.length > 0 && link.tested !== false && (
          <StateRow name="Update all" desc={updatable.map((p) => p.name).join(", ")}>
            <button className="btn" disabled={busy} onClick={updateAll}>Update all</button>
          </StateRow>
        )}
        {offered.map((p) => {
          const piece = pieces[p.field];
          const untried = p.tried && link.tested === false;
          const extra = [
            p.rust ? rustTool(piece, p.rust) : "",
            untried && !link.anyway ? `Not tested on ${link.version}.` : "",
            p.field === "converter" && piece && piece.state !== "none" && link.system?.webui === "false" ? "Needs the USB web interface on, in the tablet's Storage settings." : "",
          ].filter(Boolean).join(" ");
          return (
            <PieceRow key={p.field} name={p.name} piece={piece} desc={p.desc} button="Install" busy={busy} extra={extra} optional
              config={p.client ? configs[p.client] : undefined} onRepair={link.current && p.client ? () => repair(p.client, p.name) : undefined}
              untested={untried && link.anyway ? link.version : undefined} tried={link.tries?.[p.field]}
              onRemove={link.current && p.remove && piece && piece.state !== "none" ? () => removePiece(p) : undefined}
              onRun={link.current && !piece?.tool && !(untried && !link.anyway) ? (replace, anyway) => installPiece(p, replace, anyway) : undefined} />
          );
        })}
      </Group>
      </>
      {toolDialog}
    </>
  );
}

// The Tools folder: Keep awake, the tablet's settings and files, and the tools for the mods.
export function Tools({ device, link, busy, name, onLinks }) {
  const [configuring, setConfiguring] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  const [checkingOs, setCheckingOs] = useState(false);
  const [uninstalling, setUninstalling] = useState(false);
  const { runTool, setOutput, toolDialog } = useTool(device, onLinks);
  const debugXovi = () => runTool("xovi-debug",
    { title: "Start with xovi's debug output?", text: "The interface runs 30 seconds in debug mode, then restarts with the mods.", action: "Start debug" }, "xovi debug");
  const reenable = () => runTool("vellum-reenable",
    { title: "Re-enable the system partition mods?", text: "After a software update: puts back what the mods keep on the system partition.", action: "Re-enable" }, "System partition mods");
  const uninstallVellum = (all) => {
    setUninstalling(false);
    tabletWork(apiService.runConfirmedTabletAction(device.id, all ? "vellum-uninstall-all" : "vellum-uninstall"))
      .then((r) => setOutput({ title: all ? "Vellum and its mods removed" : "Vellum removed", result: r }))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // Keep awake: the switch is the owner's, as the server keeps it; while it is on, its line says when the tablet is not
  // awake now, as the server's last poke says, never assumed. After a press it waits a few seconds for the first poke
  const [awake, setAwake] = useState(null);
  const awakeRead = link?.keepAwake;
  useEffect(() => { setAwake((a) => (a?.waiting ? a : awakeRead ?? null)); }, [awakeRead]);
  const switchAwake = async (on) => {
    setAwake((a) => ({ ...a, on, awake: false, error: "", waiting: on }));
    try {
      let now = await apiService.setKeepAwake(device.id, on);
      for (let i = 0; on && i < 10 && !now.awake && !now.error; i++) {
        await new Promise((r) => setTimeout(r, 1000));
        now = await apiService.keepAwake(device.id);
      }
      setAwake(now);
      if (on && !now.awake) toast.error(`The tablet is not kept awake yet: ${now.error || "it does not answer"}`);
    } catch (e) {
      setAwake(awakeRead ?? null);
      toast.error(`Keep awake stays ${on ? "off" : "on"}: ${e.message}`);
    }
  };

  return (
    <>
      <Group>
        {link.current && (
          <Row name="Keep awake" desc={awake?.on && !awake.awake && !awake.waiting ? `Not awake now: ${awake.error || "the tablet does not answer."}` : "The tablet does not go to sleep. Uses more battery. No sleep screen, so no passcode prompt."}>
            <input type="checkbox" className="ob-switch" role="switch" aria-label="Keep awake" checked={!!awake?.on} disabled={!!awake?.waiting}
              onChange={(e) => switchAwake(e.target.checked)} />
          </Row>
        )}
        {link.current && awake?.heldUntil > Date.now() / 1000 && (
          <StateRow name="Paprika timer" desc={`Kept awake by a Paprika timer until ${new Date(awake.heldUntil * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}.`} />
        )}
        <StateRow name="Settings" desc={link.tested === false ? `Not tested on ${link.version}.` : "The tablet's own settings. Secrets stay hidden."}>
          <button className="btn" disabled={busy || !link.current || link.tested === false} onClick={() => setConfiguring(true)}>Open</button>
        </StateRow>
        <StateRow name="Files" desc="Browse and download; change what is under /home/root.">
          <button className="btn" disabled={busy || !link.current} onClick={() => setBrowsing(true)}>Open</button>
        </StateRow>
        {link.system?.vellum === "yes" && (
          <StateRow name="Check software" desc="Before an update: which mods work on it.">
            <button className="btn" onClick={() => setCheckingOs(true)}>Check</button>
          </StateRow>
        )}
        {link.current && link.system?.vellum === "yes" && (
          <StateRow name="System partition mods" desc="After a software update, sets them up again.">
            <button className="btn" disabled={busy} onClick={reenable}>Re-enable</button>
          </StateRow>
        )}
        {link.current && link.system?.xovi === "yes" && (
          <StateRow name="xovi-extensions" desc="When a mod misbehaves: 30 seconds of xovi's debug output.">
            <button className="btn" disabled={busy} onClick={debugXovi}>Debug</button>
          </StateRow>
        )}
        {link.current && link.system?.vellum === "yes" && (
          <StateRow name="Vellum" desc="Where the mods come from.">
            <button className="btn danger" disabled={busy} onClick={() => setUninstalling(true)}>Uninstall</button>
          </StateRow>
        )}
      </Group>
      {browsing && <TabletFiles device={device.id} name={name} onClose={() => setBrowsing(false)} />}
      {configuring && <TabletConfig device={device.id} name={name} onClose={() => setConfiguring(false)} onDone={onLinks} />}
      {checkingOs && <CheckOs device={device.id} now={link?.system?.os} onClose={() => setCheckingOs(false)} />}
      {uninstalling && <UninstallVellum onClose={() => setUninstalling(false)} onUninstall={uninstallVellum} />}
      {toolDialog}
    </>
  );
}
