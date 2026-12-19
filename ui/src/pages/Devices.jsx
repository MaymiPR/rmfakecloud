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
import { Group, Mark, NavRow, Options, Row, StateRow, StatusDot, summarize, TabletField, TABLET_HELP, TERMINAL_WHERE } from "../ui/integration";
import useWhileVisible from "../ui/useWhileVisible";
import PieceRow, { ANYWAY_TEXT, pieceMark, triedText, UpdateDot } from "../ui/PieceRow";
import TabletFrame from "../ui/TabletSwitcher";
import { SECTION_OF, SLUG_OF, tabletPath } from "../routes";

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
            <Link to="/settings/devices">Devices</Link>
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
  // the script runs as root on the reMarkable only when it is the one this server serves: its sha256 is checked there
  const [sum, setSum] = useState("");
  useEffect(() => {
    apiService.setupSum().then((s) => setSum(s.sha256 || "")).catch(() => setSum(""));
  }, []);
  const setup = [
    `scp homecloud-setup.sh ${at}:${script}`,
    `ssh -t ${at} "echo '${sum || "SHA256"}  ${script}' | sha256sum -c && sh ${script} ${code || "CODE"}"`,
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
          <button type="button" className="btn small" disabled={!code || !sum} onClick={() => copy(setup)}>Copy</button>
        </span>
      </div>
      <pre className="way-command" aria-label="Commands to add a tablet">{setup}</pre>
      <small className="way-note">The reMarkable checks the script&apos;s sha256 before it runs it: {sum || "being read"}.</small>
      <div className="way-head">
        <small>After an update undid the cloud proxy:</small>
        <span className="way-buttons"><button type="button" className="btn small" onClick={() => copy(repair)}>Copy</button></span>
      </div>
      <pre className="way-command" aria-label="Command to repair after an update">{repair}</pre>
    </>
  );
}

// The tablet link: this server's own SSH key on the tablet, limited to the link's actions. Over the home network or
// USB: the address and the root password, used once. The server reads the tablet's key first and pins it, so every
// later connection must show the same key; the page shows it in one line. Over Tailscale: no password.
const WAYS = [
  ["home", "Home network", "Same Wi-Fi as this server. Root password, once."],
  ["tailscale", "Tailscale", "Both on your tailnet. No password."],
  ["usb", "USB", "Cabled to this server. Root password, once."],
];
const NOT_HERE = "This address is not on your home network: link over Tailscale or USB.";
function LinkDialog({ device, title, steps, onClose, onLinked }) {
  const [way, setWay] = useState(null);
  const [address, setAddress] = useState("");
  // the key that answered at the address, kept while the address stays: a second try does not read it again
  const [probed, setProbed] = useState(null);
  const [password, setPassword] = useState("");
  const [error, setError] = useState(null);
  const [approve, setApprove] = useState(null);
  const [busy, setBusy] = useState(false);
  const run = async (work) => {
    setBusy(true);
    setError(null);
    setApprove(null);
    try {
      await work();
    } catch (e) {
      setError(e.message);
      if (e.approve) setApprove(e.approve);
    }
    setBusy(false);
  };
  const pick = (w) => {
    setWay(w);
    setAddress(w === "usb" ? "10.11.99.1" : "");
    setProbed(null);
    setError(null);
  };
  const done = (info) => {
    // in Add a tablet the next step says it
    if (!steps) toast.success(info.fingerprint ? `Linked, software ${info.version}. Tablet key ${info.fingerprint}, pinned` : `Linked, software ${info.version}`);
    onLinked(info);
  };
  // the key first, then the password once; a wrong password keeps the form
  const link = () => run(async () => {
    const at = address.trim();
    let key = probed?.address === at ? probed : null;
    if (!key) {
      const answer = await apiService.probeTablet(device.id, at);
      if (!answer.password) throw new Error(NOT_HERE);
      key = { address: at, fingerprint: answer.fingerprint };
      setProbed(key);
    }
    const pw = password;
    setPassword("");
    done(await apiService.linkTablet(device.id, pw, key.fingerprint));
  });
  const tailscale = () => run(async () => done(await apiService.linkTabletOverTailscale(device.id, address)));
  const submit = !way ? null : way === "tailscale" ? tailscale : link;
  const primary = way && ["Link", !address.trim() || (way !== "tailscale" && !password)];
  const footer = <>
    <button type="button" className="btn" onClick={onClose}>Cancel</button>
    {primary && <button type="submit" className="btn primary" disabled={busy || primary[1]}>{primary[0]}</button>}
  </>;
  return (
    <Dialog title={title || `Link ${nameOf(device)}`} onClose={onClose} onSubmit={submit || undefined} footer={footer}>
      {steps && <Steps at={0} />}
      <div className="step-body" data-step="link">
      {!way && (
        <div className="choices link-ways">
          {WAYS.map(([w, name, when]) => (
            <button type="button" key={w} onClick={() => pick(w)}>
              <strong>{name}</strong>
              <span>{when}</span>
            </button>
          ))}
        </div>
      )}
      {way && <button type="button" className="btn quiet small" onClick={() => { setError(null); setApprove(null); setWay(null); }}><Icon name="left" />Back</button>}
      {way === "tailscale" && (
        <label className="field">
          <span>Tailscale name or address</span>
          <input type="text" value={address} autoFocus placeholder="remarkable" onChange={(e) => setAddress(e.target.value)} />
          <small>As the Tailscale admin console lists the tablet. Your tailnet's SSH rules must let this server in as root.</small>
        </label>
      )}
      {way && way !== "tailscale" && (
        <>
          <label className="field">
            <span>Tablet address</span>
            <input type="text" value={address} autoFocus={way !== "usb"} placeholder={way === "usb" ? "10.11.99.1" : "192.168.1.10"} onChange={(e) => setAddress(e.target.value)} />
          </label>
          <label className="field">
            <span>Root password</span>
            <input type="password" value={password} autoFocus={way === "usb"} autoComplete="off" onChange={(e) => setPassword(e.target.value)} />
            <small>On the tablet: Settings, Help, About, Copyrights and licenses.</small>
          </label>
          {probed?.address === address.trim() && probed.fingerprint && (
            <div className="field link-key">
              <span>Tablet key <code aria-label="The tablet's key">{probed.fingerprint}</code></span>
              <details className="link-compare">
                <summary>Check it (optional)</summary>
                <ol>
                  <li>Cable the tablet to your own computer with USB.</li>
                  <li>In a terminal there (PowerShell, or Terminal on a Mac), run <code>ssh-keyscan 10.11.99.1 &gt; tablet-keys.txt</code></li>
                  <li>Then run <code>ssh-keygen -lf tablet-keys.txt</code></li>
                  <li>One line must show this same <code>SHA256:</code>. If none does, something else answered: do not link.</li>
                </ol>
              </details>
            </div>
          )}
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
// The tablet's key, pinned at Link: it stays to read after the link, where the page goes on to Pair.
function PinnedKey({ fingerprint }) {
  if (!fingerprint) return null;
  return <p className="pinned-key">Tablet key <code aria-label="The tablet's key">{fingerprint}</code>, pinned</p>;
}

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
      <PinnedKey fingerprint={link.fingerprint} />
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
      .then(() => { toast.success("Removed"); history.push("/settings/devices"); })
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          <div className="crumbs" role="heading" aria-level="1">
            <Link to="/settings/devices">Devices</Link>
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
        {link.fingerprint && <Row name="Tablet's key" desc={<><code aria-label="The tablet's key">{link.fingerprint}</code>, pinned</>} />}
        <Row name="Remove" desc="Takes this server's key off the tablet.">
          <button className="btn danger" disabled={busy} onClick={forget}>Remove</button>
        </Row>
      </Group>
    </div>
  );
}

// The optional pieces this server puts on a tablet itself, by the names the Integrations pages give them: each with
// its state and its own Install, Update, Repair or Remove, on the tablet's page. Vellum's packages are the package
// manager's. `client`: the piece's config.qml, which Repair writes again; `remove`: the action that takes it off.
const OPTIONAL = [
  { field: "tripletap", name: "Triple-tap", action: "install-tripletap", desc: "Brings the mods back after a restart: press the power button three times.", rust: "xovi-tripletap repair" },
  { field: "obsidian", name: "Send to vault", action: "install-obsidian", client: "rmobsidian", desc: "The Obsidian entry in a document's menu. Needs the Obsidian integration.", tried: true },
  { field: "paprika", name: "rMPaprika app", action: "install-paprika", client: "rmpaprika", desc: "Recipes, pantry and groceries from Paprika. Needs the Paprika integration.", tried: true },
  { field: "converter", name: "Convert", action: "install-converter", remove: "remove-converter", desc: "Turns a PDF into a notebook, and back, from a document's More menu.", tried: true },
];

// A client's config.qml, checked by the server against the token it accepts.
const CONFIG = {
  ok: ["good", "Connected", ""],
  refused: ["bad", "Token refused", "The tablet's token no longer works."],
  address: ["bad", "Old address", "The tablet calls another address."],
  lately: ["bad", "Token refused", "The tablet still sends an older token."],
};

// What the tablet's interface runs, as the last read found it: the mods and what they need, each a word with its
// colour. A row shows only what the tablet has.
function interfaceRows(link) {
  const sys = link.system || {};
  const v = (name) => (sys[`${name}version`] || "").replace(/-r\d+$/, "");
  const ver = (name) => (v(name) ? `Version ${v(name)}.` : "");
  const table = () => {
    if (sys.hashtab !== "yes") return ["bad", "Missing", "Rebuild it."];
    if (!sys.hashtabos) return ["unknown", "Present", ""];
    if (sys.os && sys.hashtabos !== sys.os) return ["warn", "Rebuild", `Built for ${sys.hashtabos}; the tablet runs ${sys.os}.`];
    return ["good", "Matches", `Built for ${sys.hashtabos}.`];
  };
  const vellumBehind = sys.vellumos && sys.os && sys.vellumos !== sys.os;
  const rows = [];
  if (sys.mods) {
    rows.push(sys.mods === "none"
      ? { name: "reMarkable UI", desc: "Restart it to bring it back.", tone: "bad", word: "Stopped", brief: "Interface stopped" }
      : { name: "reMarkable UI", desc: "", tone: "good", word: "Running" });
  }
  if (sys.xovi === "yes") {
    rows.push({
      name: "Mods",
      desc: sys.mods === "yes" ? `xovi ${v("xovi")}`.trim() : "Restart to load them.",
      ...(sys.mods === "yes" ? { tone: "good", word: "Running" } : sys.mods === "no" ? { tone: "bad", word: "Not running", brief: "Mods not running" } : { tone: "unknown", word: "Interface stopped" }),
    });
  }
  if (sys.qrr === "yes") {
    const [tone, word, why] = table();
    rows.push({ name: "Hash table", desc: [why, v("qrr") && `qt-resource-rebuilder ${v("qrr")}.`].filter(Boolean).join(" "), tone, word });
  }
  if (sys.appload === "yes") rows.push({ name: "AppLoad", desc: ver("appload"), tone: "good", word: "Installed" });
  if (sys.vellum === "yes") {
    rows.push(vellumBehind
      ? { name: "Vellum", desc: `Set up on ${sys.vellumos}: run vellum upgrade on the tablet.`, tone: "warn", word: "Upgrade" }
      : { name: "Vellum", desc: ver("vellum"), tone: "good", word: "Installed" });
  }
  return rows;
}

// The tablet's system, read only but for the switch: the software, an update waiting, the boot slot. Shown once it
// is read.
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

// Automatic updates as the tablet has them: its own switch stops or starts the update service at once, and writes its
// settings file later, so a service that does not run says off before the file does.
function updatesOf(link) {
  const sys = link.system || {};
  if (!sys.os) return null;
  const off = sys.autoupdate === "off" || (!!sys.engine && sys.engine !== "active");
  return { off, stillRuns: sys.autoupdate === "off" && sys.engine === "active" };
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

// The folders of a tablet's page, each a page of its own, as the integrations' settings are.
export const SECTIONS = {
  cloud: { name: "Cloud", icon: "sync", desc: "Sync, patches, repairs" },
  interface: { name: "Interface", icon: "screen", desc: "The reMarkable UI and its mods" },
  os: { name: "OS", icon: "tablet", desc: "Updates and boot slots" },
  tools: { name: "Tools", icon: "gear", desc: "Settings, files" },
  manage: { name: "Manage", icon: "user", desc: "Rename, unlink, unpair" },
};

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
    <Dialog title="Check OS" onClose={onClose} onSubmit={check}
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
          all: <span className="ob-row-text"><strong>Remove the mods too</strong><small>Vellum and every package it installed, xovi and AppLoad among them.</small></span>,
        }} />
    </Dialog>
  );
}

// A device's own page: what it is, and its folders, each opening a page of its own; for an admin, the tablet link.
function DevicePage({ device, admin, link, section, onLinks, onChanged, onUnpaired }) {
  const history = useHistory();
  const [renaming, setRenaming] = useState(false);
  const [linking, setLinking] = useState(false);
  const [configuring, setConfiguring] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  const [checkingOs, setCheckingOs] = useState(false);
  const [output, setOutput] = useState(null);
  const [uninstalling, setUninstalling] = useState(false);
  const picker = useRef(null);
  const busy = useTabletBusy();
  const name = nameOf(device);
  const state = status(device);
  const base = tabletPath(device.id);
  const go = (s) => { history.push(tabletPath(device.id, SLUG_OF[s] || s)); window.scrollTo(0, 0); };
  // Link again for a linked tablet: its own key, no password; the password form when that does not work
  const relink = () => {
    if (!link?.linked) return setLinking(true);
    toast.info("Linking again with this server's key");
    return apiService.relinkTablet(device.id)
      .then((info) => { toast.success(`Linked, software ${info.version}`); onLinks(); })
      .catch((e) => {
        if (e.reach === "changed") toast.error(e.message);
        else { toast.error(e.message); setLinking(true); }
      });
  };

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
  // the tablet is read as its page opens and every 15 seconds while it is in view, so what it shows is today's (a
  // switch changed on the tablet, the mods stopped); the server reads the tablet itself at most every 20 seconds, less
  // often while it does not answer, and never while an action holds it
  const linked = admin && !!link;
  const id = device.id;
  useWhileVisible(useCallback(() => { apiService.readTablet(id).catch(() => {}).finally(onLinks); }, [id, onLinks]), 15000, linked);
  const readNow = () => apiService.checkTablet(device.id).catch(() => {}).finally(onLinks);
  // Sync now: the server tells the tablet to sync, as after a change made elsewhere
  const syncNow = () => apiService.syncDevice(device.id)
    .then(() => toast.success("The tablet syncs now"))
    .catch((e) => toast.error(reason(e)));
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
  // a tool on the tablet whose output is worth reading: the hash table's build, xovi's debug start, Vellum's reenable
  const runTool = async (action, ask, title) => {
    if (!await confirm(ask)) return;
    toast.info(`${title}: this can take a few minutes`);
    tabletWork(apiService.runTabletAction(device.id, action))
      .then((r) => setOutput({ title, result: r }))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };
  const rebuildTable = () => runTool("rebuild-hashtable",
    { title: "Rebuild the hash table?", text: "The tablet asks for its passcode: type it there. Then the interface restarts.", action: "Rebuild and restart" }, "Hash table");
  const debugXovi = () => runTool("xovi-debug",
    { title: "Start with xovi's debug output?", text: "The interface runs 30 seconds in debug mode, then restarts with the mods.", action: "Start debug" }, "xovi debug");
  const reenable = () => runTool("vellum-reenable",
    { title: "Re-enable the system partition mods?", text: "After an OS update: puts back what the mods keep on the system partition.", action: "Re-enable" }, "System partition mods");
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
  const uninstallVellum = (all) => {
    setUninstalling(false);
    tabletWork(apiService.runConfirmedTabletAction(device.id, all ? "vellum-uninstall-all" : "vellum-uninstall"))
      .then((r) => setOutput({ title: all ? "Vellum and its mods removed" : "Vellum removed", result: r }))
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
      left.includes("proxy") && "re-applies the cloud proxy: /etc/hosts, its service and certificates",
      "restarts the interface",
    ].filter(Boolean);
    const title = slotOnly ? `Reconnect in slot ${slotLetter(changed.slot)}?` : `Re-apply after the update to ${changed.to}?`;
    if (!await confirm({ title, text: `The tablet ${steps.join(", then ")}. The screen goes blank for a moment.`, action: slotOnly ? "Reconnect" : "Re-apply" })) return;
    toast.info(slotOnly ? "Reconnecting, this takes a minute" : "Re-applying, this takes a minute");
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
  // automatic updates: the tablet's own setting and its update service, only on this press and once confirmed. The
  // switch moves at once and holds there until a read of the tablet says the same; a failure puts it back.
  const [wantOff, setWantOff] = useState(null);
  const updates = link ? updatesOf(link) : null;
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
  // each client's config.qml, in the group it belongs to; the Home cloud page's is the patches' own
  const configs = link?.configs || {};
  const patchesBroken = configs.homecloud && configs.homecloud.state !== "ok";
  const cloud = link ? [[...sync, "Sync"], patchesBroken ? ["bad", "token refused", "Patches"] : [...pieceMark(link.pieces?.patches), "Patches"], [...pieceMark(link.pieces?.proxy), "Cloud proxy"]] : [];
  const iface = link ? interfaceRows(link) : [];
  const ifaceFine = iface.some((r) => r.name === "Mods" && r.word === "Running") ? "Running" : "All set";
  const os = link ? osRows(link) : [];
  const shownOff = wantOff ?? updates?.off;
  // the optional pieces: the ones this server has for the tablet (all, before the link's first read); an installed
  // one counts in Interface's state, a refused token as red
  const pieces = link?.pieces || {};
  const offered = OPTIONAL.filter((p) => !Object.keys(pieces).length || pieces[p.field]);
  const optionalMarks = offered.filter((p) => pieces[p.field] && pieces[p.field].state !== "none").map((p) => {
    const cfg = p.client && CONFIG[configs[p.client]?.state];
    return cfg && cfg[0] === "bad" ? [cfg[0], cfg[1], p.name] : [...pieceMark(pieces[p.field]), p.name];
  });
  // Update all: the installed pieces with an update, never one that is not installed
  const updatable = offered.filter((p) => pieces[p.field]?.state === "update" && !pieces[p.field].tool);
  const ifaceRows = [...asSummary(iface), ...optionalMarks];
  // each folder's state in a few words, from its worst row
  const marks = !link ? {} : {
    cloud: summarize(cloud, "All set"),
    interface: summarize(ifaceRows, ifaceFine),
    os: summarize(asSummary(os), updates ? (shownOff ? "Updates off" : "Updates on") : link.version),
    tools: ["", ""],
    manage: ["", ""],
  };
  const shown = admin && link ? Object.keys(SECTIONS) : ["manage"];
  const open = shown.includes(section) || (section === "backups" && admin && link) ? section : null;

  const crumbs = (
    <div className="crumbs" role="heading" aria-level="1">
      <Link to="/settings/devices">Devices</Link>
      {open ? <><span><i>/</i> <Link to={base}>{name}</Link></span><span><i>/</i> {(SECTIONS[open] || { name: "Backups" }).name}</span></> : <span><i>/</i> {name}</span>}
    </div>
  );

  const pages = admin && link ? {
    cloud: (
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
            <StateRow name={`Software changed to ${changed.to}`} desc={`From ${changed.from}. Re-apply the cloud connection and patches: an update undoes them.`} tone="warn" word="Re-apply">
              <button className="btn" disabled={busy || !link.current} onClick={redoAfterUpdate}>Re-apply</button>
            </StateRow>
            )}
          </Group>
        )}
        <Group heading="Cloud connection">
          <PieceRow name="Patches" piece={link.pieces?.patches} desc="The Home cloud page and pairing." button="Install patches" current="Reinstall patches" busy={busy}
            untested={link.tested === false && link.anyway ? link.version : undefined} tried={link.tries?.patches}
            extra={[link.pieces?.patches?.state === "current" ? "Reinstall reapplies the Home cloud patches only." : "", link.tested === false ? misfit(link) : ""].filter(Boolean).join(" ")} config={configs.homecloud} onRepair={link.current ? () => repair("homecloud", "the Home cloud page") : undefined}
            onRun={link.current && (link.tested !== false || link.anyway) ? installPatches : undefined} />
          <PieceRow name="Cloud proxy" piece={link.pieces?.proxy} desc="Set it up again after a software update." button="Re-apply" busy={busy}
            current="Re-apply" extra={rustTool(link.pieces?.proxy, "rmfakecloud-proxy repair")}
            onRun={link.current && !link.pieces?.proxy?.tool ? (r) => reapplyProxy(device.id, r, onLinks) : undefined} />
        </Group>
      </>
    ),
    interface: (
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
      <Group heading="Optional pieces">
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
    ),
    os: (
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
    ),
    tools: (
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
          <StateRow name="Check OS" desc="Before an update: which mods work on it.">
            <button className="btn" onClick={() => setCheckingOs(true)}>Check</button>
          </StateRow>
        )}
        {link.current && link.system?.vellum === "yes" && (
          <StateRow name="System partition mods" desc="After an OS update, sets them up again.">
            <button className="btn" disabled={busy} onClick={reenable}>Re-enable</button>
          </StateRow>
        )}
        {link.current && link.system?.xovi === "yes" && (
          <StateRow name="xovi-extensions" desc="When a mod misbehaves: 30 seconds of xovi's debug output.">
            <button className="btn" disabled={busy} onClick={debugXovi}>Debug</button>
          </StateRow>
        )}
        {link.current && link.system?.vellum === "yes" && (
          <StateRow name="Vellum" desc="The package manager the mods come from.">
            <button className="btn danger" disabled={busy} onClick={() => setUninstalling(true)}>Uninstall</button>
          </StateRow>
        )}
      </Group>
    ),
    backups: (
      <Group>
        {link.current ? <TabletBackups device={device.id} name={name} busy={busy} canRestore={link.tested !== false} />
          : <TabletBackups device={device.id} name={name} busy={busy} unlinked />}
      </Group>
    ),
  } : {};
  pages.manage = (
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
      {admin && link && (
        <StateRow name="Unlink" desc="Takes this server's key off the tablet. Syncing goes on.">
          <button className="btn danger" disabled={busy} onClick={unlink}>Unlink</button>
        </StateRow>
      )}
      <StateRow name="Unpair" desc={unpairFailed ? <span className="field-error" role="alert">{unpairFailed}</span> : unpairDesc}>
        <button className="btn danger" disabled={unpairing || (tells && busy)} onClick={unpair}>{unpairing ? "Unpairing" : "Unpair"}</button>
      </StateRow>
    </Group>
  );

  return (
    <div className="page ob">
      <div className="page-head">
        <div>
          {crumbs}
          {open && <button type="button" className="btn quiet ob-back" onClick={() => go(null)}><Icon name="left" />Back</button>}
        </div>
      </div>

      {!open && (
        <>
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
            </div>
          </div>
          <div className="ob-group tablet-page">
            <div className="ob-group-rows">
              {shown.map((s) => (
                <NavRow key={s} icon={SECTIONS[s].icon} name={SECTIONS[s].name} desc={s === "manage" && !(admin && link) ? "Rename, unpair" : SECTIONS[s].desc}
                  tone={marks[s]?.[0]} word={marks[s]?.[1] || ""} onOpen={() => go(s)} />
              ))}
            </div>
          </div>
        </>
      )}
      {open && <div className="tablet-page tablet-section" data-section={open}>{pages[open]}</div>}

      {linking && <LinkDialog device={device} onClose={() => setLinking(false)} onLinked={() => { setLinking(false); onLinks(); }} />}
      {browsing && <TabletFiles device={device.id} name={name} onClose={() => setBrowsing(false)} />}
      {configuring && <TabletConfig device={device.id} name={name} onClose={() => setConfiguring(false)} onDone={onLinks} />}
      {checkingOs && <CheckOs device={device.id} now={link?.system?.os} onClose={() => setCheckingOs(false)} />}
      {output && <OutputDialog title={output.title} result={output.result} onClose={() => setOutput(null)} />}
      {uninstalling && <UninstallVellum onClose={() => setUninstalling(false)} onUninstall={uninstallVellum} />}
      {renaming && (
        <NameDialog title="Rename device" label="Name" action="Save name" allowEmpty initial={device.named ? device.description : ""}
          hint={`Leave empty to show "${device.product}".`} onClose={() => setRenaming(false)} onSave={rename} />
      )}
    </div>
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
          <TabletFrame device={device.id} section={section} tabs={admin && links[device.id] ? undefined : [""]} />
          <DevicePage device={device} admin={admin} link={links[device.id]} section={section} onLinks={loadLinks} onChanged={load} onUnpaired={dropDevice} />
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
          <div className="ob-actions"><button className="btn primary" onClick={() => setAdding(true)}>Add a tablet</button></div>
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
