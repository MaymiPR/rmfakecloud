import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useHistory, useParams } from "react-router-dom";
import apiService from "../services/api.service";
import Tip from "../ui/Tip";
import Icon from "../ui/Icon";
import { confirm, Dialog } from "../ui/Dialog";
import { useAuthState } from "../common/useAuthContext";
import { toast, reason } from "../ui/toast";
import TabletBackups from "../ui/TabletBackups";
import TabletConfig from "../ui/TabletConfig";
import TabletFiles from "../ui/TabletFiles";
import TabletSlots from "../ui/TabletSlots";
import { useLiveReload } from "../ui/live";
import { ago } from "../ui/time";
import { NameDialog } from "./documents/dialogs";
import { tabletWork, useTabletBusy } from "../ui/tabletBusy";
import { copy, useTablet } from "../ui/clientFiles";
import { Folder, Group, Mark, Row, StateRow, StatusDot, summarize, TabletField, TABLET_HELP, TERMINAL_WHERE, useFolders } from "../ui/integration";
import useWhileVisible from "../ui/useWhileVisible";
import PieceRow, { ANYWAY_TEXT, pieceMark, triedText, UpdateDot } from "../ui/PieceRow";

// The other ways to connect, tucked away behind one row of the Devices page: pairing with a code, and setting a
// tablet up from a computer with the setup script. One of the two is open at a time, none at first; opening one makes
// a new code, and a device that pairs with it brings the next one.
export const OTHER_WAYS = "other-ways";

function OtherWays() {
  const [open, setOpen] = useState(null);
  const [code, setCode] = useState("");
  const newCode = useCallback(() => {
    setCode("");
    apiService.getCode().then(setCode).catch((e) => toast.error(`Could not get a pairing code: ${reason(e)}`));
  }, []);
  const toggle = (which) => {
    const next = open === which ? null : which;
    setOpen(next);
    if (next) newCode();
  };
  // a code works once: when a device has used it, the next one shows
  useLiveReload(useCallback((event) => {
    if (open && event && event.kind === "device.paired") newCode();
  }, [open, newCode]));

  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          <div className="crumbs" role="heading" aria-level="1">
            <Link to="/devices">Devices</Link>
            <span><i>/</i> Other ways to connect</span>
          </div>
        </div>
      </div>
      <Group>
        <Way name="Pair with a code" desc="For apps and tools, or a tablet that is already set up" open={open === "code"} onToggle={() => toggle("code")}>
          <div className="way-head">
            <small>On the tablet: Settings, Account, Pair, then type the code. It works once.</small>
            <span className="way-buttons">
              <button type="button" className="btn small" onClick={newCode}>New code</button>
              <button type="button" className="btn small" disabled={!code} onClick={() => copy(code)}>Copy</button>
            </span>
          </div>
          <div className="code"><output aria-label="Pairing code" aria-live="polite">{code}</output></div>
        </Way>
        <Way name="Set up from a computer" desc="When this server cannot reach the tablet" open={open === "computer"} onToggle={() => toggle("computer")}>
          <SetupCommands code={code} />
        </Way>
      </Group>
    </div>
  );
}

// A row that opens below itself, like a folder.
function Way({ name, desc, open, onToggle, children }) {
  return (
    <div className={`way${open ? " open" : ""}`}>
      <button type="button" className="ob-row ob-nav way-row" aria-expanded={open} onClick={onToggle}>
        <span className="ob-row-text"><strong>{name}</strong><small>{desc}</small></span>
        <Icon name={open ? "down" : "right"} />
      </button>
      {open && <div className="way-body">{children}</div>}
    </div>
  );
}

// The reMarkable set up from a terminal: the setup script of this server, copied to the reMarkable's /home, which a
// software update keeps, so repairing after an update needs nothing downloaded again.
function SetupCommands({ code }) {
  const [tablet, setTablet, at] = useTablet();
  const script = "/home/root/homecloud-setup.sh";
  const setup = [
    `scp homecloud-setup.sh ${at}:${script}`,
    `ssh -t ${at} sh ${script} ${code || "CODE"}`,
  ].join("\n");
  const repair = `ssh -t ${at} sh ${script} --repair`;
  return (
    <>
      <TabletField value={tablet} onChange={setTablet} />
      <small className="way-note">{TABLET_HELP}</small>
      <div className="way-head">
        <small>{TERMINAL_WHERE}</small>
        <span className="way-buttons">
          <a className="btn small" href="/tablet/setup.sh" download="homecloud-setup.sh"><Icon name="download" />homecloud-setup.sh</a>
          <button type="button" className="btn small" disabled={!code} onClick={() => copy(setup)}>Copy</button>
        </span>
      </div>
      <pre className="way-command" aria-label="Commands to add a tablet">{setup}</pre>
      <div className="way-head">
        <small>After an update undid the cloud proxy:</small>
        <span className="way-buttons"><button type="button" className="btn small" onClick={() => copy(repair)}>Copy</button></span>
      </div>
      <pre className="way-command" aria-label="Command to repair after an update">{repair}</pre>
    </>
  );
}

// The tablet link: this server's own SSH key on the tablet, limited to the link's actions. Three ways first: the root
// password on the home network or over USB, used once and only when this server shares that network with the tablet;
// Tailscale SSH, with no password; or, under Other ways, the command to paste on the tablet, which proves to the server
// that the tablet that answered is the one it ran on. `again` opens it at the command for a linked tablet whose link
// software cannot be updated over its key.
const WAYS = [
  ["home", "Home network", "Same Wi-Fi as this server. Root password, once."],
  ["tailscale", "Tailscale", "Both on your tailnet. No password."],
  ["usb", "USB", "Cabled to this server. Root password, once."],
];
const NOT_HERE = "This server is not on the tablet's home network or cabled to it, so the root password is not sent. Link over Tailscale, cable the tablet to this server's machine, or run this command on the tablet.";
const UNKNOWN_HOME = "This server runs where it cannot see your home network (in a container), so it takes any private address as home. Set RM_HOME_NETWORKS to your home network (as 192.168.1.0/24), or link over USB or Tailscale. To link here anyway, compare the fingerprint over USB first.";
function LinkDialog({ device, title, steps, again, onClose, onLinked }) {
  const [way, setWay] = useState(again ? "command" : null);
  const [address, setAddress] = useState(again?.address || "");
  const [probed, setProbed] = useState(again ? { password: false, pasteCommand: again.pasteCommand } : null);
  const [password, setPassword] = useState("");
  // the owner says the key shown is their tablet's: only then is the password asked
  const [mine, setMine] = useState(false);
  const [error, setError] = useState(null);
  const [approve, setApprove] = useState(null);
  const [busy, setBusy] = useState(false);
  const [paste, setPaste] = useState(null);
  const run = async (work) => {
    setBusy(true);
    setError(null);
    setApprove(null);
    try {
      await work();
    } catch (e) {
      setError(e.message);
      if (e.approve) setApprove(e.approve);
      if (e.pasteCommand) setPaste(e.pasteCommand);
    }
    setBusy(false);
  };
  const pick = (w) => {
    setWay(w);
    setAddress(w === "usb" ? "10.11.99.1" : "");
    setError(null);
  };
  const probe = () => run(async () => {
    setMine(false);
    setProbed(await apiService.probeTablet(device.id, address));
  });
  const done = (info) => {
    // in Add a tablet the next step says it
    if (!steps) toast.success(`Linked, software ${info.version}`);
    onLinked(info);
  };
  const link = () => run(async () => {
    const pw = password;
    setPassword("");
    done(await apiService.linkTablet(device.id, pw, probed.fingerprint));
  });
  const tailscale = () => run(async () => done(await apiService.linkTabletOverTailscale(device.id, address)));
  const check = () => run(async () => done(await apiService.checkTablet(device.id)));
  const step = !way ? "way" : !probed ? "address" : paste || way === "command" || !probed.password ? "paste" : "password";
  const command = paste || probed?.pasteCommand;
  const submit = { way: null, address: way === "tailscale" ? tailscale : probe, password: link, paste: check }[step];
  const primary = { address: [way === "tailscale" ? "Link" : "Connect", !address.trim()], password: ["Link", !password || !mine], paste: ["Check link", false] }[step];
  const back = () => {
    setError(null);
    setApprove(null);
    if (step === "address") setWay(null);
    else if (step === "paste" && paste && probed?.password) setPaste(null);
    else {
      setProbed(null);
      setPaste(null);
    }
  };
  const footer = <>
    <button type="button" className="btn" onClick={onClose}>Cancel</button>
    {primary && <button type="submit" className="btn primary" disabled={busy || primary[1]}>{primary[0]}</button>}
  </>;
  return (
    <Dialog title={title || `Link ${nameOf(device)}`} onClose={onClose} onSubmit={submit || undefined} footer={footer}>
      {steps && <Steps at={0} />}
      <div className="step-body" data-step="link">
      {step === "way" && (
        <>
          <div className="choices link-ways">
            {WAYS.map(([w, name, when]) => (
              <button type="button" key={w} onClick={() => pick(w)}>
                <strong>{name}</strong>
                <span>{when}</span>
              </button>
            ))}
          </div>
          <p className="link-other"><small>Other ways: </small><button type="button" className="btn quiet small" onClick={() => pick("command")}>Run a command on the tablet</button></p>
        </>
      )}
      {step === "address" && (
        <>
          <button type="button" className="btn quiet small" onClick={back}><Icon name="left" />Back</button>
          {way === "tailscale" ? (
            <label className="field">
              <span>Tailscale name or address</span>
              <input type="text" value={address} autoFocus placeholder="remarkable" onChange={(e) => setAddress(e.target.value)} />
              <small>As the Tailscale admin console lists the tablet. Your tailnet's SSH rules must let this server in as root.</small>
            </label>
          ) : (
            <label className="field">
              <span>Tablet address</span>
              <input type="text" value={address} autoFocus placeholder={way === "usb" ? "10.11.99.1" : "192.168.1.10"} onChange={(e) => setAddress(e.target.value)} />
              <small>{way === "usb" ? "10.11.99.1 over the cable." : way === "command" ? "Its address on your home Wi-Fi, or 10.11.99.1 over USB." : "On the tablet: Settings, Help, About, its IP address."}</small>
            </label>
          )}
        </>
      )}
      {step === "password" && (
        <>
          {probed.home === "unknown" && <div className="notice" role="status">{UNKNOWN_HOME}</div>}
          <div className="field link-key">
            <span>The tablet's key</span>
            <code aria-label="Fingerprint of the key that answered">{probed.fingerprint}</code>
            <small>
              The fingerprint of the SSH host key that answered at this address. The server pins it: every later connection must show the
              same key. A device in the tablet's place on this Wi-Fi shows its own, so compare it where this network cannot reach: cable the
              tablet to this server and Connect over USB (10.11.99.1), which shows the same fingerprint for the same tablet.
            </small>
          </div>
          <label className="check">
            <input type="checkbox" checked={mine} onChange={(e) => setMine(e.target.checked)} />
            <span>This is my tablet</span>
          </label>
          <label className="field">
            <span>Root password</span>
            <input type="password" value={password} disabled={!mine} autoComplete="off" onChange={(e) => setPassword(e.target.value)} />
            <small>On the tablet: Settings, Help, About, Copyrights and licenses. Used once, never kept.</small>
          </label>
          <button type="button" className="btn quiet small" onClick={() => setPaste(probed.pasteCommand)}>Use a command instead</button>
        </>
      )}
      {step === "paste" && (
        <>
          <div className="paste-head">
            <button type="button" className="btn quiet small" onClick={back}><Icon name="left" />Back</button>
            <button type="button" className="btn small" disabled={!command} onClick={() => copy(command)}>Copy</button>
          </div>
          {again
            ? <p>The link software on the tablet is too old to be updated over its key. Run this once; later updates need nothing.</p>
            : way !== "command" && !probed.password && <p>{NOT_HERE}</p>}
          <p>Run it on the tablet over SSH (<code>ssh root@{address.trim()}</code>), then check the link.{again ? "" : " It holds a one-time code the tablet gives back, so the link is made only with the tablet it ran on."}</p>
          {command && <pre className="paste-command" aria-label="Command that links the tablet">{command}</pre>}
        </>
      )}
      {error && (
        <div className="notice error" role="alert">
          {approve ? <>{error}: <a href={approve} target="_blank" rel="noopener noreferrer">{approve}</a>. Approve it, then choose Link again.</> : error}
        </div>
      )}
      </div>
    </Dialog>
  );
}

// Restarts change system files: asked first, always.
const SYSTEM = "Changes /etc/hosts, the proxy's service and certificates, and restarts the interface.";

// Add a tablet, and Pair, as steps: link, pair, then pair on the tablet; the dialog waits for the tablet.
const STEPS = ["Link", "Pair", "On the tablet"];
function Steps({ at }) {
  return (
    <ol className="stepper">
      {STEPS.map((s, i) => (
        <li key={s} className={i < at ? "done" : i === at ? "now" : undefined} aria-current={i === at ? "step" : undefined}>
          <span className="stepper-dot">{i < at ? <Icon name="check" /> : i + 1}</span>
          <span className="stepper-name">{s}</span>
        </li>
      ))}
    </ol>
  );
}

// The one step left on the tablet. A tablet that still holds a device token thinks it is paired: it is
// disconnected first.
function nextStep(pairing) {
  return `Settings, Account, ${pairing.token ? "disconnect, then " : ""}pair${pairing.code ? ` with the code ${pairing.code}` : ""}.`;
}

// Pair through the link (the patches, a pairing code and the cloud proxy), then wait for the tablet to pair while its
// code works. Opened again while it waits, it shows the wait.
function PairDialog({ link, onClose, onLinks }) {
  const id = link.device;
  const [phase, setPhase] = useState(link.pairing ? "waiting" : "ready");
  const [pairing, setPairing] = useState(link.pairing || null);
  const [error, setError] = useState(link.pairExpired ? "The code ran out. Pair again for a new one." : null);
  const pair = async () => {
    if (link.tested === false && link.anyway && !await confirm({ title: "Pair anyway?", text: ANYWAY_TEXT(link.version), action: "Pair anyway" })) return;
    setPhase("pairing");
    setError(null);
    try {
      const r = await apiService.runTabletAction(id, "pair", false, link.tested === false && link.anyway);
      setPairing({ token: r.token, code: r.typed ? r.code : "" });
      setPhase("waiting");
    } catch (e) {
      setError(e.message);
      setPhase("ready");
    }
    onLinks();
  };
  // while it waits: the tablet pairs (its link becomes the device's), or the code runs out
  useEffect(() => {
    if (phase !== "waiting") return undefined;
    const look = setInterval(() => {
      apiService.listTabletLinks().then((r) => {
        const l = r.links.find((x) => x.device === id);
        if (!l) { setPhase("paired"); onLinks(); } else if (!l.pairing) { setError("The code ran out. Pair again for a new one."); setPhase("ready"); }
      }).catch(() => {});
    }, 3000);
    return () => clearInterval(look);
  }, [phase, id, onLinks]);
  const at = { ready: 1, pairing: 1, waiting: 2, paired: 3 }[phase];
  const busy = useTabletBusy();
  const footer = phase === "paired"
    ? <button type="submit" className="btn primary">Done</button>
    : <>
      <button type="button" className="btn" onClick={onClose}>{phase === "waiting" ? "Close" : "Later"}</button>
      {phase !== "waiting" && <button type="submit" className="btn primary" disabled={phase === "pairing" || busy}>{phase === "pairing" ? "Pairing…" : "Pair"}</button>}
    </>;
  return (
    <Dialog title="Add a tablet" onClose={onClose} onSubmit={phase === "paired" ? onClose : pair} footer={footer}>
      <Steps at={at} />
      <div className="step-body" data-step={at === 1 ? "pair" : "tablet"} aria-live="polite">
        {phase === "ready" && <p>{SYSTEM}</p>}
        {phase === "pairing" && <p><span className="spinner" /> Pairing, this takes a minute.</p>}
        {phase === "waiting" && <p><span className="spinner" /> On the tablet: {nextStep(pairing)}</p>}
        {phase === "paired" && <p className="step-ok"><Icon name="check" /> The tablet is paired.</p>}
        {error && <div className="notice error" role="alert">{error}</div>}
      </div>
    </Dialog>
  );
}

// The cloud proxy again, after a software update undid it.
async function reapplyProxy(id, replace, done) {
  if (!replace && !await confirm({ title: "Re-apply the cloud proxy?", text: SYSTEM, action: "Re-apply and restart" })) return;
  toast.info("Re-applying, this takes a minute");
  apiService.runTabletAction(id, "reapply", replace)
    .then(() => toast.success("The cloud proxy is set up again"))
    .catch((e) => toast.error(e.message))
    .finally(() => done && done());
}

// Devices, Add a tablet: a tablet is linked first, then paired through the link, so it needs no setup by hand.
function AddTabletDialog({ onClose, onLinked }) {
  const [id, setId] = useState(null);
  // one link for the whole dialog: the page around it renders again (every minute, on live events), and each render
  // hands a new onClose
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    apiService.addTablet().then((r) => setId(r.device)).catch((e) => { toast.error(e.message); close.current(); });
  }, []);
  if (!id) return null;
  return <LinkDialog device={{ id }} title="Add a tablet" steps onClose={onClose} onLinked={(info) => { if (info && info.linked) onLinked(id); }} />;
}

// A tablet linked and not paired yet: it waits for Pair.
function UnpairedPage({ link, onLinks, onPair }) {
  const history = useHistory();
  const busy = useTabletBusy();
  // while Pair waits for the tablet, look every few seconds: it pairs, or its code runs out
  const pairing = link.pairing;
  useEffect(() => {
    if (!pairing) return undefined;
    const id = setInterval(onLinks, 5000);
    return () => clearInterval(id);
  }, [pairing, onLinks]);
  const forget = async () => {
    if (!await confirm({ title: "Remove this tablet?", text: "Takes this server's key off the tablet.", action: "Remove", danger: true })) return;
    apiService.unlinkTablet(link.device)
      .then(() => { toast.success("Removed"); history.push("/devices"); })
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          <div className="crumbs" role="heading" aria-level="1">
            <Link to="/devices">Devices</Link>
            <span><i>/</i> {link.product}</span>
          </div>
        </div>
      </div>
      <Group>
        {pairing ? (
          <Row name="Waiting for the tablet" desc={nextStep(pairing)}>
            <button className="btn" onClick={onPair}>Steps</button>
          </Row>
        ) : (
          <Row name="Not paired yet" desc={[link.tested === false && misfit(link), triedText(link.tries?.patches), link.pairExpired ? "The code ran out. Pair again for a new one." : "Pair sets it up for this server."].filter(Boolean).join(" ")}>
            <button className="btn primary" disabled={busy || (link.tested === false && !link.anyway)} onClick={onPair}>{link.tested === false && link.anyway ? "Pair anyway" : "Pair"}</button>
          </Row>
        )}
        <Row name="Model" desc={link.product} />
        <Row name="Linked" desc={`Software ${link.version}`} />
        <Row name="Remove" desc="Takes this server's key off the tablet.">
          <button className="btn danger" disabled={busy} onClick={forget}>Remove</button>
        </Row>
      </Group>
    </div>
  );
}

// What the tablet's interface runs, as the last read found it: the mods and what they need, each a word with its
// colour. A row shows only what the tablet has; before anything is read, only triple-tap is shown.
// The clients whose config.qml the link writes, by the name the pages give them.
const CLIENTS = [
  { client: "homecloud", name: "Home cloud page" },
  { client: "rmobsidian", name: "Send to vault" },
  { client: "rmpaprika", name: "rMPaprika app" },
];

function interfaceRows(link) {
  const sys = link.system || {};
  const v = (name) => (sys[`${name}version`] || "").replace(/-r\d+$/, "");
  const ver = (name) => (v(name) ? `Version ${v(name)}.` : "");
  const table = () => {
    if (sys.hashtab !== "yes") return ["bad", "Missing", "Rebuild it on the tablet."];
    if (!sys.hashtabos) return ["unknown", "Present", ""];
    if (sys.os && sys.hashtabos !== sys.os) return ["warn", "Rebuild", `Built for ${sys.hashtabos}; the tablet runs ${sys.os}.`];
    return ["good", "Matches", `Built for ${sys.hashtabos}.`];
  };
  const vellumBehind = sys.vellumos && sys.os && sys.vellumos !== sys.os;
  const rows = [];
  if (sys.xovi === "yes") {
    rows.push({
      name: "Mods",
      desc: sys.mods === "yes" ? `xovi ${v("xovi")}`.trim() : "Triple-press the power button to start them.",
      ...(sys.mods === "yes" ? { tone: "good", word: "Running" } : sys.mods === "no" ? { tone: "bad", word: "Not running", brief: "Mods not running" } : { tone: "unknown", word: "Interface stopped" }),
    });
  }
  if (sys.qrr === "yes") {
    const [tone, word, why] = table();
    rows.push({ name: "Hash table", desc: why, tone, word });
    rows.push({ name: "qt-resource-rebuilder", desc: ver("qrr"), tone: "good", word: "Installed" });
  }
  if (sys.appload === "yes") rows.push({ name: "AppLoad", desc: ver("appload"), tone: "good", word: "Installed" });
  if (sys.vellum === "yes") {
    rows.push(vellumBehind
      ? { name: "Vellum", desc: `Set up on ${sys.vellumos}: run vellum upgrade on the tablet.`, tone: "warn", word: "Upgrade" }
      : { name: "Vellum", desc: ver("vellum"), tone: "good", word: "Installed" });
  }
  return rows;
}

// The tablet's system, read only but for the switch: the software, automatic updates, an update waiting, the boot
// slot. Shown once it is read.
function osRows(link) {
  const sys = link.system || {};
  const rows = [{
    name: "Software",
    desc: [link.version, link.tested === false && misfit(link)].filter(Boolean).join(". "),
    tone: link.tested === false ? "warn" : "good",
    word: link.tested === false ? "Not tested" : "Tested",
  }];
  if (!sys.os) return rows;
  const part = (p) => (p || "").replace(/^\/dev\//, "");
  // the tablet's own switch stops or starts the update service at once, and writes its settings file later: a
  // service that does not run says off before the file does
  const off = sys.autoupdate === "off" || (!!sys.engine && sys.engine !== "active");
  const stillRuns = sys.autoupdate === "off" && sys.engine === "active";
  rows.push({ name: "Automatic updates", desc: stillRuns ? "The update service still runs." : "", tone: stillRuns ? "warn" : "good", word: off ? "Off" : "On", off });
  if (sys.pending) {
    rows.push(sys.pending === "1"
      ? { name: "Update", desc: "Installs at the next restart.", tone: "warn", word: "Waiting", brief: "Update waiting" }
      : { name: "Update", desc: "", tone: "good", word: "None waiting" });
  }
  if (sys.active) {
    rows.push({ name: "Boot slot", desc: sys.next && sys.next !== sys.active ? `The next start uses ${part(sys.next)}.` : "The next start uses the same.", tone: "unknown", word: part(sys.active) });
  }
  return rows;
}

// The link as the last read found it, a word with its colour: linked, not reachable (asleep or away), or to be linked
// again.
const linkMark = (link) => ({
  ok: ["good", "Linked", ""],
  unreachable: ["unknown", "Not reachable", "Asleep or away; read again once it answers."],
  relink: ["warn", "Link again", "The tablet no longer takes this server's key."],
  changed: ["bad", "Host key changed", "Another device answers at its address, or the tablet was reset. Nothing was sent."],
  error: ["bad", "Error", ""],
}[link.reach] || ["unknown", "Reading", ""]);

// Templates or fonts: on the server (green, a quiet Fetch again), fetched from an older software (yellow), or none
// yet (yellow, Fetch). `held`: how many the server has, fetched from a tablet or added in the web ui; any of them is
// enough, unless the ones fetched from this tablet came from another OS.
function fetchRow({ name, fetched, held, stale }) {
  const have = !stale && (fetched || held > 0);
  const what = name.toLowerCase();
  return {
    name,
    have,
    desc: stale ? "The tablet's OS changed." : held > 0 ? `${held} ${held === 1 ? what.replace(/s$/, "") : what}.` : have ? "" : `Copies the tablet's ${what} here.`,
    tone: stale || !have ? "warn" : "good",
    word: stale ? "Outdated" : have ? "On the server" : "Not fetched",
  };
}

function FetchRow({ row, busy, disabled, onFetch }) {
  return (
    <StateRow name={row.name} desc={row.desc} tone={row.tone} word={row.word}>
      <button className={`btn${row.have ? " small quiet" : ""}`} disabled={busy || disabled} onClick={onFetch}>{row.have ? "Fetch again" : "Fetch"}</button>
    </StateRow>
  );
}

// A piece the owner's Rust tool does on the tablet: shown at its own version, never replaced with the original from
// here; after an OS update its own repair command puts its system files back.
const rustTool = (piece, repair) => !piece?.tool ? "" : `By ${piece.tool}.${piece.repair ? ` An OS update took its system files: run ${repair} on the tablet.` : ""}`;

const asSummary = (rows) => rows.map((r) => [r.tone, r.word, r.name, r.brief]);

// After a software update the patches may not fit: the link's actions wait for a server made for that software.
const misfit = (link) => `The interface patches are tested on ${link.patchesFor}.`;

// A device is shown green while it is connected (its notification socket is open, as the tablet keeps it while
// awake), or when it used the sync api in the last 15 minutes (an app without the socket).
const FRESH = 15 * 60 * 1000;
const status = (d) => {
  const recent = !!d.lastSeen && Date.now() - new Date(d.lastSeen).getTime() < FRESH;
  const said = d.connected ? "Connected now" : d.lastSeen ? `Active ${ago(d.lastSeen)}` : "Not active yet";
  return { mood: d.connected || recent ? "ok" : "off", title: said };
};
// the owner's name for it, or else its product ("reMarkable Paper Pro Move") or an app's own description
const nameOf = (d) => (d.named ? d.description : d.product || d.description || d.id);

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

// A device's own page: what it is, and what can be done with it; for an admin, the tablet link.
function DevicePage({ device, admin, link, onLinks, onChanged }) {
  const history = useHistory();
  const [renaming, setRenaming] = useState(false);
  const [linking, setLinking] = useState(false);
  const [configuring, setConfiguring] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  const busy = useTabletBusy();
  const name = nameOf(device);
  const state = status(device);
  // Link again for a linked tablet: its own key, no password; the command once when its link software is too old
  const [again, setAgain] = useState(null);
  const relink = () => {
    if (!link?.linked) return setLinking(true);
    toast.info("Linking again with this server's key");
    return apiService.relinkTablet(device.id)
      .then((info) => { toast.success(`Linked, software ${info.version}`); onLinks(); })
      .catch((e) => {
        if (e.pasteCommand) setAgain({ address: link.address, pasteCommand: e.pasteCommand });
        else if (e.reach === "changed") toast.error(e.message);
        else { toast.error(e.message); setLinking(true); }
      });
  };

  const rename = (n) => apiService.renameDevice(device.id, n)
    .then(() => toast.success(n ? `Renamed to "${n}"` : `Name removed, it shows as "${device.product}" again`))
    .catch((e) => toast.error(`Could not rename: ${reason(e)}`))
    .finally(() => { setRenaming(false); onChanged(); });
  // the link's own SSH port on the tablet's tailnet address, keys only
  const switchTailnet = async (on) => {
    if (on && !await confirm({ title: "Reach it over Tailscale?", text: "Starts a second SSH server on the tablet, on its Tailscale address only (port 2222), that takes this server's key and no passwords. Tailscale must run on the tablet.", action: "Turn on" })) return;
    tabletWork(apiService.switchTabletTailnet(device.id, on ? "on" : "off"))
      .then((r) => toast.success(on ? `Reached at ${r.address}` : "Not reached over Tailscale any more"))
      .catch((e) => toast.error(reason(e)))
      .finally(onLinks);
  };
  const unpair = async () => {
    if (!await confirm({ title: `Unpair ${name}?`, text: "It stops syncing until it is paired again.", action: "Unpair", danger: true })) return;
    apiService.removeDevice(device.id)
      .then(() => { toast.success(`Unpaired ${name}`); history.push("/devices"); })
      .catch((e) => toast.error(`Could not unpair: ${reason(e)}`))
      .finally(onChanged);
  };
  // the tablet is read as its page opens and every 15 seconds while it is in view, so what it shows is today's (a
  // switch changed on the tablet, the mods stopped); the server reads the tablet itself at most every 20 seconds, less
  // often while it does not answer, and never while an action holds it
  const linked = admin && !!link;
  const id = device.id;
  useWhileVisible(useCallback(() => { apiService.readTablet(id).catch(() => {}).finally(onLinks); }, [id, onLinks]), 15000, linked);
  const readNow = () => apiService.checkTablet(device.id).catch(() => {}).finally(onLinks);
  // an action shows what it does before it runs
  // the tablet's interface is read for its fonts; nothing on the tablet changes
  const fetchFonts = async () => {
    if (!await confirm({ title: "Fetch fonts?", text: "Copies the tablet's fonts here. Nothing on the tablet changes.", action: "Fetch" })) return;
    toast.info("Fetching fonts, this takes a minute");
    apiService.runTabletAction(device.id, "fetch-fonts")
      .then((r) => (r.saved.length
        ? toast.success(`Fetched ${r.saved.length} ${r.saved.length === 1 ? "font" : "fonts"}`)
        : toast.error("The tablet has no fonts typed text uses")))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  // xovi-tripletap: triple-pressing the power button starts xovi again
  const installTripletap = async () => {
    if (!await confirm({ title: "Install triple-tap?", text: "Adds its service to the system and restarts the interface.", action: "Install and restart" })) return;
    toast.info("Installing triple-tap, this takes a minute");
    apiService.runTabletAction(device.id, "install-tripletap")
      .then((r) => { toast.success(`Triple-tap ${r.tripletap} installed`); onLinks(); })
      .catch((e) => toast.error(e.message));
  };
  const installConverter = async () => {
    if (!await confirm({ title: "Install Convert?", text: "Adds Convert to a document's More menu and restarts the interface.", action: "Install and restart" })) return;
    toast.info("Installing Convert, this takes a minute");
    apiService.runTabletAction(device.id, "install-converter")
      .then(() => toast.success("Convert installed"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const removeConverter = async () => {
    if (!await confirm({ title: "Remove Convert?", text: "Takes Convert off the tablet and restarts the interface. Documents stay as they are.", action: "Remove and restart", danger: true })) return;
    apiService.runTabletAction(device.id, "remove-converter")
      .then(() => toast.success("Convert removed"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const fetchTemplates = async () => {
    let plan;
    try {
      plan = await apiService.tabletActionPlan(device.id, "fetch-templates");
    } catch (e) {
      return toast.error(e.message);
    }
    const writes = plan.steps.filter((s) => s.kind === "write").map((s) => s.path);
    const text = writes.length ? `Also changes ${writes.join(", ")} on the tablet.` : "Copies the tablet's templates here. Nothing on the tablet changes.";
    if (!await confirm({ title: "Fetch templates?", text, action: "Fetch" })) return;
    toast.info("Fetching templates");
    apiService.runTabletAction(device.id, "fetch-templates")
      .then((r) => {
        toast.success(`Fetched ${r.saved.length} ${r.saved.length === 1 ? "template" : "templates"}`);
        for (const f of r.refused) toast.error(`${f.file}: ${f.reason}`);
      })
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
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
    if (!replace && !await confirm({ title: "Install patches?", text: `Writes ${n} patches under /home/root. They load when the interface restarts.`, action: "Install" })) return;
    try {
      await apiService.runTabletAction(device.id, "install-patches", replace);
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
  // automatic updates: the tablet's own setting and its update service, only on this press and once confirmed
  const switchUpdates = async (off) => {
    const ok = await confirm(off
      ? { title: "Turn automatic updates off?", text: "The interface restarts, so the tablet's own Settings show it. A copy of its settings is kept first.", action: "Turn off and restart" }
      : { title: "Turn automatic updates on?", text: "The interface restarts, so the tablet's own Settings show it. A copy of its settings is kept first.", action: "Turn on and restart" });
    if (!ok) return;
    apiService.runConfirmedTabletAction(device.id, off ? "updates-off" : "updates-on")
      .then((r) => (r.mods === false
        ? toast.error(`Automatic updates are ${r.autoupdate}, but the mods did not load: restart the interface`)
        : toast.success(`Automatic updates are ${r.autoupdate}`)))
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
  // another host key answered: only this deliberate step links the tablet from the start
  const forget = async () => {
    if (!await confirm({ title: `Forget ${name}?`, text: "Another device may be answering at its address. Forget it only if this tablet was reset or replaced; then link it again.", action: "Forget", danger: true })) return;
    apiService.unlinkTablet(device.id)
      .then(() => toast.success("Forgotten here. Link it again to use it"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const unlink = async () => {
    if (!await confirm({ title: `Unlink ${name}?`, text: "Takes this server's key off the tablet. Syncing goes on, and its backups stay here.", action: "Unlink", danger: true })) return;
    apiService.unlinkTablet(device.id)
      .then((r) => (r.removedFromTablet ? toast.success("Unlinked") : toast.error("Unlinked here; the tablet was not reachable, so its key stays on it")))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };

  // the page as folders, each one line with its state while closed; which ones are open is remembered
  const [isOpen, toggle] = useFolders("tablet-folders");
  const fold = (folder, rows, fine) => {
    const [tone, word] = summarize(rows, fine);
    return { open: isOpen(folder), onToggle: () => toggle(folder), tone, word };
  };
  const sync = state.mood === "ok" ? ["good", "Active"] : ["unknown", "Idle"];
  // the header: the link's state once linked, else whether it syncs; its button reads the tablet now, or links again
  let head = sync;
  let headAction = null;
  if (admin && link) {
    head = linkMark(link);
    headAction = link.reach === "relink"
      ? <button className="btn" disabled={busy} onClick={relink}>Link again</button>
      : link.reach === "changed"
      ? <button className="btn" disabled={busy} onClick={forget}>Forget this tablet</button>
      : <button className="btn small quiet icon" aria-label="Read the tablet now" title="Read the tablet now" disabled={busy} onClick={readNow}><Icon name="refresh" /></button>;
  }
  // the integrations' clients whose token the server refuses: shown here too, each with its Repair
  const refused = link ? CLIENTS.filter((c) => c.client !== "homecloud" && link.configs?.[c.client] && link.configs[c.client].state !== "ok") : [];
  const patchesBroken = link?.configs?.homecloud && link.configs.homecloud.state !== "ok";
  const cloud = link ? [[...sync, "Sync"], patchesBroken ? ["bad", "token refused", "Patches"] : [...pieceMark(link.pieces?.patches), "Patches"], [...pieceMark(link.pieces?.proxy), "Cloud proxy"],
    ...refused.map((c) => ["bad", "token refused", c.name])] : [];
  const iface = link ? interfaceRows(link) : [];
  const ifaceFine = iface.some((r) => r.name === "Mods" && r.word === "Running") ? "Running" : "All set";
  const templates = fetchRow({ name: "Templates", fetched: link?.templatesFetched, held: link?.templatesHeld, stale: link?.templatesStale });
  const fonts = fetchRow({ name: "Fonts", fetched: link?.fontsFetched, held: link?.fontsHeld, stale: link?.fontsStale });
  const toFetch = [templates, fonts].filter((r) => r.tone !== "good").length;
  const os = link ? osRows(link) : [];
  const updatesRow = os.find((r) => r.name === "Automatic updates");

  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          <div className="crumbs" role="heading" aria-level="1">
            <Link to="/devices">Devices</Link>
            <span><i>/</i> {name}</span>
          </div>
        </div>
      </div>

      <div className="ob-group tablet-page">
        <div className="ob-group-rows">
          <StateRow name={name} desc={link ? [device.product, link.version].filter(Boolean).join(", ") : state.title} tone={head[0]} word={head[1]}>
            {headAction}
          </StateRow>
          {admin && !link && (
            <StateRow name="Tablet link" desc="Lets this server set up and read the tablet." tone="unknown" word="Not linked">
              <button className="btn primary" disabled={busy} onClick={() => setLinking(true)}>Link</button>
            </StateRow>
          )}
          {admin && !link?.current && <TabletBackups device={device.id} name={name} busy={busy} unlinked />}
          {admin && link && !link.current && (
            <PieceRow name="Link software" piece={link.pieces?.dispatcher || { state: "update", pinned: "" }} extra="Then everything below installs from here." busy={busy} onRun={relink} />
          )}
          {admin && link && (
            <>
              <Folder name="Cloud" {...fold("Cloud", cloud, "All set")}>
                <StateRow name="Sync" desc={state.title} tone={sync[0]} word={sync[1]} />
                <PieceRow name="Patches" piece={link.pieces?.patches} desc="The Home cloud page and pairing." button="Install patches" busy={busy}
                  untested={link.tested === false && link.anyway ? link.version : undefined} tried={link.tries?.patches}
                  config={link.configs?.homecloud} onRepair={link.current ? () => repair("homecloud", "the Home cloud page") : undefined}
                  onRun={link.current && (link.tested !== false || link.anyway) ? installPatches : undefined} />
                <PieceRow name="Cloud proxy" piece={link.pieces?.proxy} desc="Set it up again after a software update." button="Re-apply" busy={busy}
                  current="Re-apply" extra={rustTool(link.pieces?.proxy, "rmfakecloud-proxy repair")}
                  onRun={link.current && !link.pieces?.proxy?.tool ? (r) => reapplyProxy(device.id, r, onLinks) : undefined} />
                {refused.map((c) => (
                  <PieceRow key={c.client} name={c.name} piece={{ state: "current" }} config={link.configs[c.client]} busy={busy}
                    onRepair={link.current ? () => repair(c.client, c.name) : undefined} />
                ))}
              </Folder>
              <Folder name="Interface" {...fold("Interface", [...asSummary(iface), [...pieceMark(link.pieces?.tripletap), "Triple-tap"], ...(link.pieces?.converter ? [[...pieceMark(link.pieces.converter), "Convert"]] : [])], ifaceFine)}>
                {iface.map((r) => <StateRow key={r.name} name={r.name} desc={r.desc} tone={r.tone} word={r.word} />)}
                {link.pieces?.converter && (
                  <PieceRow name="Convert" piece={link.pieces.converter} desc="Turns a PDF into a notebook and back, on the tablet itself." button="Install"
                    extra={link.system?.webui === "false" ? "Needs the USB web interface on, in the tablet's Storage settings." : ""} busy={busy}
                    onRun={link.current && link.tested !== false ? installConverter : undefined}
                    onRemove={link.current && link.pieces.converter.state !== "none" ? removeConverter : undefined} />
                )}
                <PieceRow name="Triple-tap" piece={link.pieces?.tripletap} desc="Triple-press the power button to bring the mods back." button="Install triple-tap" busy={busy}
                  extra={rustTool(link.pieces?.tripletap, "xovi-tripletap repair")}
                  onRun={link.current && !link.pieces?.tripletap?.tool ? installTripletap : undefined} />
              </Folder>
              <Folder name="Fonts and templates" open={isOpen("Fonts and templates")} onToggle={() => toggle("Fonts and templates")}
                tone={toFetch ? "warn" : "good"} word={toFetch ? `${toFetch} to fetch` : "On the server"}>
                <FetchRow row={templates} busy={busy} onFetch={fetchTemplates} />
                <FetchRow row={fonts} busy={busy} onFetch={fetchFonts} />
              </Folder>
              <Folder name="OS" {...fold("OS", asSummary(os), updatesRow ? (updatesRow.off ? "Updates off" : "Updates on") : link.version)}>
                {os.map((r) => (
                  <StateRow key={r.name} name={r.name} desc={r.desc} tone={r.tone} word={r.word}>
                    {r === updatesRow && link.current && (
                      <button className="btn" disabled={busy} onClick={() => switchUpdates(!r.off)}>{r.off ? "Turn on" : "Turn off"}</button>
                    )}
                  </StateRow>
                ))}
                {link.current && link.system && <TabletSlots device={device.id} name={name} busy={busy} />}
              </Folder>
              <Folder name="Tools" desc="Settings, backups, files" open={isOpen("Tools")} onToggle={() => toggle("Tools")}>
                <StateRow name="Settings" desc={link.tested === false ? `Not tested on ${link.version}.` : "The tablet's own settings, one at a time. Secrets stay hidden."}>
                  <button className="btn" disabled={busy || !link.current || link.tested === false} onClick={() => setConfiguring(true)}>Open</button>
                </StateRow>
                {link.current && <TabletBackups device={device.id} name={name} busy={busy} canRestore={link.tested !== false} />}
                <StateRow name="Files" desc="Browse and download anything; change what is under /home/root.">
                  <button className="btn" disabled={busy || !link.current} onClick={() => setBrowsing(true)}>Open</button>
                </StateRow>
              </Folder>
            </>
          )}
          <Folder name="Manage" desc={admin && link ? "Rename, unlink, unpair" : "Rename, unpair"} open={isOpen("Manage")} onToggle={() => toggle("Manage")}>
            <StateRow name="Name" desc={device.named ? `Shown here instead of "${device.product}"` : "Shown as its model"}>
              <button className="btn" onClick={() => setRenaming(true)}>Rename</button>
            </StateRow>
            <div className="ob-row ob-row-pair">
              <span className="ob-row-text"><strong>Model</strong><small>{device.product || "reMarkable"}</small></span>
              <span className="ob-row-text"><strong>Device id</strong><small><code>{device.id}</code></small></span>
            </div>
            {admin && link && link.current && (
              <StateRow name="Over Tailscale" desc={link.tailnet ? "Reached at its Tailscale address too, when it is away from home." : "Reach the tablet away from home, through Tailscale on the tablet."}>
                <button className="btn" disabled={busy} onClick={() => switchTailnet(!link.tailnet)}>{link.tailnet ? "Turn off" : "Turn on"}</button>
              </StateRow>
            )}
            {admin && link && link.fingerprint && (
              <div className="ob-row">
                <span className="ob-row-text"><strong>Tablet's key</strong><small><code aria-label="The tablet's key">{link.fingerprint}</code></small></span>
              </div>
            )}
            {admin && link && (
              <StateRow name="Unlink" desc="Takes this server's key off the tablet. Syncing goes on.">
                <button className="btn danger" disabled={busy} onClick={unlink}>Unlink</button>
              </StateRow>
            )}
            <StateRow name="Unpair" desc="It stops syncing until it is paired again.">
              <button className="btn danger" onClick={unpair}>Unpair</button>
            </StateRow>
          </Folder>
        </div>
      </div>

      {linking && <LinkDialog device={device} onClose={() => setLinking(false)} onLinked={() => { setLinking(false); onLinks(); }} />}
      {again && <LinkDialog device={device} again={again} onClose={() => setAgain(null)} onLinked={() => { setAgain(null); onLinks(); }} />}
      {browsing && <TabletFiles device={device.id} name={name} onClose={() => setBrowsing(false)} />}
      {configuring && <TabletConfig device={device.id} name={name} onClose={() => setConfiguring(false)} onDone={onLinks} />}
      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={device.named ? device.description : ""}
          hint={`Leave empty to show "${device.product}".`} onClose={() => setRenaming(false)} onSave={rename} />
      )}
    </div>
  );
}

export default function Devices() {
  const { deviceId } = useParams();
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
        if (gone.includes(deviceId)) history.push("/devices");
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
    if (deviceId) {
      const unpaired = waiting.find((l) => l.device === deviceId);
      if (unpaired) return <UnpairedPage link={unpaired} onLinks={loadLinks} onPair={() => setPairingId(unpaired.device)} />;
      if (!devices) return <div className="page" />;
      const device = devices.find((d) => d.id === deviceId);
      if (!device) {
        return (
          <div className="page">
            <div className="empty"><strong>This device is not paired</strong><Link to="/devices">All devices</Link></div>
          </div>
        );
      }
      return <DevicePage device={device} admin={admin} link={links[device.id]} onLinks={loadLinks} onChanged={load} />;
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
            {devices.map((d) => <DeviceRow key={d.id} device={d} updates={links[d.id]?.updates || 0} onOpen={() => history.push(`/devices/${encodeURIComponent(d.id)}`)} />)}
            {waiting.map((l) => (
              <button key={l.device} type="button" className="ob-row ob-nav device-row" onClick={() => history.push(`/devices/${encodeURIComponent(l.device)}`)}>
                <StatusDot state={{ title: l.pairing ? "Waiting for the tablet" : "Not paired yet" }} still />
                <span className="ob-row-text"><strong>{l.product}</strong><small>{l.pairing ? "Waiting for the tablet" : "Not paired yet"}</small></span>
                <Icon name="right" />
              </button>
            ))}
          </Group>
        )}
        {admin && (
          <div className="ob-actions"><button className="btn primary" onClick={() => setAdding(true)}>Add a tablet</button></div>
        )}

        <div className="other-ways">
          <Group>
            <button type="button" className="ob-row ob-nav" onClick={() => history.push(`/devices/${OTHER_WAYS}`)}>
              <span className="ob-row-text"><strong>Other ways to connect</strong></span>
              <Icon name="right" />
            </button>
          </Group>
        </div>
      </div>
    );
  }
}
