import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useHistory } from "react-router-dom";
import apiService from "../../services/api.service";
import Icon from "../../ui/Icon";
import { confirm, Dialog } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { useLiveReload } from "../../ui/live";
import { useTabletBusy } from "../../ui/tabletBusy";
import { copy, useTablet } from "../../ui/clientFiles";
import { Group, Row, TabletField, TABLET_HELP, TERMINAL_WHERE } from "../../ui/integration";
import { ANYWAY_TEXT, triedText } from "../../ui/PieceRow";
import { misfit, nameOf } from "./shared";

// The other ways to connect, tucked away behind one row of the Devices page: pairing with a code, and setting a
// tablet up from a computer with the setup script. One of the two is open at a time, none at first; opening one makes
// a new code, and a device that pairs with it brings the next one.
export const OTHER_WAYS = "other-ways";

export function OtherWays() {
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
export function LinkDialog({ device, title, steps, onClose, onLinked }) {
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
export const SYSTEM = "Changes /etc/hosts, the proxy's service and certificates, and restarts the interface.";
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

export function PairDialog({ link, onClose, onLinks }) {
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

// Devices, Add a tablet: a tablet is linked first, then paired through the link, so it needs no setup by hand.
export function AddTabletDialog({ onClose, onLinked }) {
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
export function UnpairedPage({ link, onLinks, onPair }) {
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
