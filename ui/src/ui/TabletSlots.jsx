import { useCallback, useEffect, useRef, useState } from "react";
import apiService from "../services/api.service";
import { confirm } from "./Dialog";
import { StateRow } from "./integration";
import { tabletWork } from "./tabletBusy";
import useWhileVisible from "./useWhileVisible";
import { toast, reason } from "./toast";

// the version in a reMarkable image's name
const imageVersion = (file) => /^remarkable-production-image-(\d+\.\d+\.\d+\.\d+)-[a-z]+-public\.swu$/.exec(file)?.[1];
// whether version a is older than b, part by part
const older = (a, b) => {
  const pa = (a || "").split(".").map(Number), pb = (b || "").split(".").map(Number);
  if (!a || !b || pa.some(isNaN) || pb.some(isNaN)) return false;
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) < (pb[i] || 0);
  return false;
};
const OLDER = "Documents written since may not open in it.";
const mb = (bytes) => `${Math.round(bytes / 1048576)} MB`;
const AFTER = "After that restart, link the tablet again and reconnect the cloud proxy, the mods and triple-tap.";
// reManager's names for the two system slots: A is partition 2, B is partition 3
const letter = (slot) => (slot === 2 ? "A" : slot === 3 ? "B" : String(slot));
// how far an install is, from 0 to 1: the download is the first half, the send the second
const share = (job) => {
  if (!job) return 0;
  const part = job.total ? Math.min(1, (job.done || 0) / job.total) : 0;
  if (job.steps === 3) return job.step === 1 ? part / 2 : job.step === 2 ? 0.5 + part / 2 : 1;
  return part;
};

// The OS tab as reManager has it: the two slot cards, reMarkable's versions for this tablet with one Install press
// each (download, check, send, write the slot that is not running), one progress bar, then Reboot as a press of its
// own. Each change names what it does and asks first; only Reboot restarts the tablet.
export default function TabletSlots({ device, name, busy }) {
  const [slots, setSlots] = useState(null);
  const [checked, setChecked] = useState(null);
  const [working, setWorking] = useState("");
  const [offer, setOffer] = useState(null);
  // whether the installed mods fit each version, from the tablet's last Vellum read (Mods): {fits, packages}; a
  // version not answered for (Mods never opened, the index not read) has no mark
  const [fits, setFits] = useState({});
  const chooser = useRef(null);
  const job = slots?.job;
  const installing = !!slots && (slots.install === "running" || (job && !job.ended));
  const read = useCallback(() => apiService.tabletSlots(device).then((s) => {
    setSlots(s);
    // an install that ended is read once: how it went, and the image is removed from the tablet
    if (s.install === "done" || s.install === "failed") {
      apiService.tabletSlotsDone(device).then((d) => {
        if (d.worked) toast.success(`Installed into slot ${letter(s.other)}. Reboot to finish the install.`);
        else toast.error(`The install did not finish: ${d.log.slice(-1)[0] || "the updater failed"}. The running slot is untouched.`);
        read();
      }).catch(() => {});
    }
    // a read refused while another action holds the tablet keeps what the rows showed
  }).catch((e) => setSlots((before) => (before && !before.error ? before : { error: reason(e) }))), [device]);
  useWhileVisible(read, installing ? 3000 : 30000);
  // a restart waits: the next boot is not the running slot, or an installed update waits for it
  const waiting = !!slots?.running && (slots.pending || slots.next !== slots.running);
  // reMarkable's versions, read once the slots are, while nothing waits for a restart
  const shown = !!slots?.running && !waiting;
  useEffect(() => {
    if (!shown || offer) return;
    apiService.tabletImages(device).then(setOffer).catch((e) => setOffer({ error: reason(e), images: [] }));
  }, [device, shown, offer]);

  const wanted = [...new Set([...(offer?.images || []).map((i) => i.version), slots?.os, slots?.versions?.[2], slots?.versions?.[3]].filter(Boolean))].join(" ");
  useEffect(() => {
    for (const version of wanted.split(" ").filter(Boolean)) {
      if (version in fits) continue;
      setFits((f) => ({ ...f, [version]: null }));
      apiService.modsCheckOs(device, version)
        .then((r) => {
          const misfits = (r.rows || []).filter((row) => row.state === "none").map((row) => row.name);
          setFits((f) => ({ ...f, [version]: { fits: misfits.length === 0, packages: misfits } }));
        })
        .catch(() => {});
    }
  }, [device, wanted, fits]);
  const compat = (version) => fits[version] || null;

  // the rows at once, while the first read runs; a tablet whose slots are not read (another model, a link to update,
  // not reachable) has no rows here once it is answered
  if (!slots) return <StateRow name="Slots" desc="Reading the tablet…" />;
  if (slots.error || !slots.running) return null;
  const other = slots.other;
  // what holds the tablet now, as the server says ("a backup"): a read lets an Install wait for it, anything else
  // says itself here instead of a refusal after the press
  const holder = slots.heldBy && !slots.heldBy.startsWith("a read of") ? slots.heldBy : "";
  const free = !busy && !working && !installing && !holder;
  // the tablet's own battery, as Install and Reboot check it: 50% on battery, or 20% while it charges
  const bat = slots.battery;
  const power = bat ? `Battery ${bat.percent}%${bat.charging ? ", charging" : ""}${bat.percent < (bat.charging ? 20 : 50) ? (bat.charging ? ": Install waits until 20%." : ": plug in the charger, or wait until 50%, to install.") : "."}` : "";
  const versionOf = (slot) => (slot === slots.running ? slots.os : (checked?.slot === slot && checked.version) || slots.versions?.[slot] || "");

  const switchTo = async (target, version) => {
    const back = target === slots.running;
    if (!await confirm({
      title: `Boot slot ${letter(target)} at the next restart?`,
      text: back
        ? `The tablet keeps ${slots.os} from slot ${letter(target)}. Nothing restarts now.`
        : `The tablet starts ${version} from slot ${letter(target)} the next time it restarts.${older(version, slots.os) ? ` That is older than ${slots.os}, which runs now. ${OLDER}` : ""} Nothing restarts now: Reboot is a press of its own. Until then, choosing slot ${letter(slots.running)} undoes it.`,
      action: "Switch boot slot",
      danger: !back,
    })) return;
    setWorking("switch");
    tabletWork(apiService.switchTabletSlot(device, target))
      .then(() => { toast.success(`Slot ${letter(target)} boots at the next restart`); read(); })
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  // the card that is not next boot asks to switch to it: the other slot only once it is checked sound, and only when
  // it ran here before or its last install ended well
  const chooseSlot = async (slot) => {
    if (slot === slots.running) { switchTo(slot); return; }
    setWorking("check");
    let check;
    try {
      check = await tabletWork(apiService.checkTabletSlot(device, slot));
      setChecked(check);
    } catch (e) {
      toast.error(reason(e));
      return;
    } finally {
      setWorking("");
    }
    if (slots.switch === "unsupported") { toast.error("Switching slots is not supported on this model"); return; }
    if (!check.sound || !check.version) { toast.error(`Slot ${letter(slot)} holds ${check.version || "no version"}, filesystem ${check.fsck}: it is not booted`); return; }
    if (!(slots.bootable || []).includes(slot)) { toast.error(`Slot ${letter(slot)} holds ${check.version}, but it was not seen running here and no install into it ended well, so it is not booted from here`); return; }
    switchTo(slot, check.version);
  };

  // reManager's one press: every step it runs is named before it starts, and an older version, or one that does not
  // fit the installed mods, is said in the same confirmation; an older one is then confirmed on its own
  const install = async (image) => {
    const fit = compat(image.version);
    const misfit = fit && !fit.fits;
    if (!await confirm({
      title: `Install ${image.version} into slot ${letter(other)}${misfit ? " anyway" : ""}?`,
      text: `One press runs these steps. 1: this server downloads ${image.version} (${mb(image.size)}) from ${offer.host}. 2: it checks the download against reMarkable's checksum; a mismatch stops here. 3: it sends the image to ${name}, which checks it whole. 4: the tablet's own updater checks reMarkable's signature and writes slot ${letter(other)}. Cancel works during steps 1 to 3; once the tablet writes, nothing stops it. It takes about ten minutes: keep the tablet charging and awake. Slot ${letter(slots.running)} stays as it is. Nothing switches or restarts by itself: then Reboot to finish the install, a press of its own. ${AFTER}${misfit ? ` Not every installed mod fits ${image.version}: ${fit.packages.join(", ")}.` : ""}${image.older ? ` ${image.version} is older than what runs now. ${OLDER}` : ""}`,
      action: misfit ? "Install anyway" : "Install",
      danger: true,
    })) return;
    if (image.older && !await confirm({
      title: `Install ${image.version}, an older version?`,
      text: `${image.version} is older than what the tablet runs, or that version is not known. ${OLDER}`,
      action: "Install the older version",
      danger: true,
    })) return;
    setWorking("install");
    apiService.installTabletVersion(device, image.version, image.older ? image.confirm : "")
      .then(read)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const cancel = () => {
    apiService.cancelTabletInstall(device)
      .then(read)
      .catch((e) => toast.error(reason(e)));
  };
  // a file of reManager's image name: the same steps from the send on
  const installFile = async (file) => {
    if (!file) return;
    const version = imageVersion(file.name);
    if (!version) { toast.error(`${file.name} is not a reMarkable image (remarkable-production-image-<version>-<model>-public.swu)`); return; }
    if (!await confirm({
      title: `Install ${version} into slot ${letter(other)}?`,
      text: `Sends ${file.name} to ${name}, which checks it whole; then the tablet's own updater checks reMarkable's signature and writes slot ${letter(other)}. It takes about ten minutes and cannot be stopped once it writes. Keep the tablet charging and awake. Slot ${letter(slots.running)} stays as it is. Nothing switches or restarts by itself: then Reboot to finish the install. ${AFTER}`,
      action: `Install into slot ${letter(other)}`,
      danger: true,
    })) return;
    // an older version is asked for on its own
    const downgrade = older(version, slots.os);
    if (downgrade && !await confirm({
      title: `Install an older version?`,
      text: `${version} is older than ${slots.os}, which runs now. ${OLDER}`,
      action: "Install the older version",
      danger: true,
    })) return;
    setWorking("install");
    toast.info(`Sending ${version} to ${name}`);
    tabletWork(apiService.installTabletImage(device, file, downgrade))
      .then(read)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const reboot = async () => {
    const version = versionOf(slots.other);
    if (!await confirm({
      title: `Reboot ${name} now?`,
      text: `The tablet checks slot ${letter(slots.other)} once more (the last install's result, its filesystem, its version and its boot partition, as seen working), then restarts now and boots ${version ? `${version} from slot ${letter(slots.other)}` : `slot ${letter(slots.other)}, whose version is not read here`}. Writing that is not saved yet in an open document may be lost. If it does not start: ${slots.pending ? `after an install, the tablet's own emergency service switches back to slot ${letter(slots.running)} and restarts when the interface fails (read from its scripts).` : `this is a switch by hand, so the tablet's own return to slot ${letter(slots.running)} after an install does not apply; only its bootloader's boot count could bring it back, and that is not verified.`} A slot whose system does not start at all reaches neither; then reMarkable's support restores the tablet. ${AFTER}`,
      action: "Reboot",
      danger: true,
    })) return;
    setWorking("reboot");
    tabletWork(apiService.rebootTablet(device, slots.other))
      .then(() => { toast.success(`${name} restarts`); setSlots(null); setOffer(null); })
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };

  const progress = installing && (job && !job.ended
    ? (job.steps === 3
      ? [`Step ${job.step} of 3: ${job.step === 1 ? `downloading from reMarkable, ${Math.floor(100 * share(job) * 2)}%` : `sending to the tablet, ${Math.floor(100 * (share(job) - 0.5) * 2)}%`} of ${mb(job.total || 0)}`, share(job)]
      : [`Sending the image: ${Math.floor(100 * share(job))}% of ${mb(job.total || 0)}`, share(job)])
    : [`Step 3 of 3: the tablet's updater writes slot ${letter(other)}. Leave the tablet charging and awake.`, 1]);
  const lastFailed = !installing && job && (job.ended === "failed" ? `The last install did not finish: ${job.error}` : job.ended === "cancelled" ? "The last install was cancelled before the tablet had the image." : "");
  return (
    <>
      <StateRow name="Slots" desc={`Runs ${slots.os} from slot ${letter(slots.running)}.${slots.switch === "unsupported" ? " Switching slots is not supported on this model." : waiting || installing ? "" : " Choose the slot that is not next boot to boot it next."}`}>
        <span className="slot-cards">
          {[2, 3].map((slot) => {
            const run = slot === slots.running, next = slot === slots.next;
            const version = versionOf(slot);
            // switching waits while an installed update waits for its restart and while an install runs; going back
            // to the running slot after a switch stays possible
            const can = !next && slots.switch !== "unsupported" && free && !slots.pending;
            return (
              <button type="button" key={slot} className={`slot-card${run ? " running" : ""}`} disabled={!can} onClick={() => chooseSlot(slot)}
                aria-label={`Slot ${letter(slot)}: ${version || "version not read"}, ${run && next ? "running, next boot" : run ? "running" : next ? "next boot" : "standby"}`}>
                <strong>Slot {letter(slot)} · {version || (working === "check" && slot === other ? "checking…" : "not read")}</strong>
                <span>{run && next ? "Running · Next boot" : run ? "Running" : next ? "Next boot" : "Standby"}{version && compat(version) ? (compat(version).fits ? " · Mods fit" : " · Mods do not fit") : ""}</span>
              </button>
            );
          })}
        </span>
      </StateRow>
      {holder && !installing && (
        <StateRow name="Waiting for the tablet" desc={`${holder[0].toUpperCase()}${holder.slice(1)} runs on this tablet now. Install, Reboot and switching wait until it ends.`} tone="warn" word="Busy" />
      )}
      {installing && (
        <StateRow name={`Installing into slot ${letter(other)}`} desc={progress[0]}>
          <progress className="job-bar" max="1" value={progress[1]} aria-label="Software install progress" />
          {job && !job.ended && job.cancellable && <button className="btn" onClick={cancel}>Cancel</button>}
        </StateRow>
      )}
      {waiting && !installing && (
        <StateRow name={slots.pending ? "Reboot to finish the install" : `Reboot to start slot ${letter(other)}`} desc={`Slot ${letter(other)}${versionOf(other) ? `, ${versionOf(other)},` : ""} boots at the next restart. Reboot checks it once more first.`}>
          <button className="btn" disabled={!!busy || !!working || !!holder} onClick={reboot}>{working === "reboot" ? "Rebooting…" : "Reboot"}</button>
        </StateRow>
      )}
      {shown && !installing && (
        <>
          <StateRow name="Software versions" desc={lastFailed || `reMarkable's versions for this tablet, newer than 3.22, newest first. Install writes slot ${letter(other)}; slot ${letter(slots.running)} stays.${power ? ` ${power}` : ""}`}>
            <button className="btn" disabled={!free} onClick={() => chooser.current.click()}>From a file</button>
            <input ref={chooser} type="file" accept=".swu" hidden aria-label="Software image" onChange={(e) => { installFile(e.target.files[0]); e.target.value = ""; }} />
          </StateRow>
          {!offer && <p className="muted">Reading reMarkable's versions…</p>}
          {offer?.error && <p className="muted">reMarkable's list could not be read: {offer.error}</p>}
          {offer && !offer.error && (offer.images.length === 0 ? <p className="muted">reMarkable offers no version for this model that this server can install.</p> : (
            <div className="choices os-versions">
              {offer.images.map((i, n) => {
                const fit = compat(i.version);
                const misfit = fit && !fit.fits;
                return (
                  <button type="button" key={i.version} disabled={!free} onClick={() => install(i)}>
                    <strong>{misfit ? "Install anyway" : "Install"} {i.version}{n === 0 ? " · Newest" : ""}{i.version === slots.os ? " · Runs now" : ""}</strong>
                    <span>{mb(i.size)} from {offer.host}{i.older ? ". Older than what runs now" : ""}{fit ? (fit.fits ? ". The installed mods fit it" : `. Mods that do not fit it: ${fit.packages.join(", ")}`) : ""}</span>
                  </button>
                );
              })}
            </div>
          ))}
        </>
      )}
    </>
  );
}
