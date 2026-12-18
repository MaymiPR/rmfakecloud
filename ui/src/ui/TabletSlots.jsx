import { useCallback, useRef, useState } from "react";
import apiService from "../services/api.service";
import { confirm, Dialog } from "./Dialog";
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
const AFTER = "After that restart, link the tablet again and re-apply the cloud proxy, the mods and triple-tap.";

// The OS rows for the tablet's two system slots: the other slot checked, the next boot switched, and an OS image
// installed into the other slot by the tablet's own updater. Each change names what it does and asks first; none
// restarts the tablet.
export default function TabletSlots({ device, name, busy }) {
  const [slots, setSlots] = useState(null);
  const [checked, setChecked] = useState(null);
  const [working, setWorking] = useState("");
  const [offer, setOffer] = useState(null);
  const chooser = useRef(null);
  const installing = slots && (slots.install === "running" || (slots.job && !slots.job.ended));
  const read = useCallback(() => apiService.tabletSlots(device).then((s) => {
    setSlots(s);
    // an install that ended is read once: how it went, and the image is removed from the tablet
    if (s.install === "done" || s.install === "failed") {
      apiService.tabletSlotsDone(device).then((d) => {
        if (d.worked) toast.success(`Installed. Slot ${s.other} boots at the next restart.`);
        else toast.error(`The install did not finish: ${d.log.slice(-1)[0] || "the updater failed"}. The running slot is untouched.`);
        read();
      }).catch(() => {});
    }
    // a read refused while another action holds the tablet keeps what the rows showed
  }).catch((e) => setSlots((before) => (before && !before.error ? before : { error: reason(e) }))), [device]);
  useWhileVisible(read, installing ? 3000 : 30000);

  // a tablet whose slots are not read (another model, a link to update, not reachable) has no rows here
  if (!slots || slots.error || !slots.running) return null;
  const other = slots.other;
  const check = () => {
    setWorking("check");
    tabletWork(apiService.checkTabletSlot(device, other))
      .then(setChecked)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const target = slots.next === slots.running ? other : slots.running;
  const switchTo = async () => {
    const back = target === slots.running;
    const version = back ? slots.os : checked?.version;
    if (!await confirm({
      title: `Boot slot ${target} at the next restart?`,
      text: back
        ? `The tablet keeps ${slots.os} from slot ${target}. Nothing restarts now.`
        : `The tablet starts ${version} from slot ${target} the next time it restarts.${older(version, slots.os) ? ` That is older than ${slots.os}, which runs now. ${OLDER}` : ""} Nothing restarts now. Until then, Boot slot ${slots.running} next undoes it.`,
      action: "Switch boot slot",
      danger: !back,
    })) return;
    setWorking("switch");
    tabletWork(apiService.switchTabletSlot(device, target))
      .then(() => { toast.success(`Slot ${target} boots at the next restart`); read(); })
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const install = async (file) => {
    if (!file) return;
    const version = imageVersion(file.name);
    if (!version) { toast.error(`${file.name} is not a reMarkable image (remarkable-production-image-<version>-<model>-public.swu)`); return; }
    if (!await confirm({
      title: `Install ${version} into slot ${other}?`,
      text: `Writes slot ${other} of ${name} with the tablet's own updater, which checks reMarkable's signature. It takes about ten minutes and cannot be stopped once it writes. Keep the tablet charging and awake. Slot ${slots.running} stays as it is. Once installed, the new one boots at the next restart, whatever causes it, and that cannot be undone here. ${AFTER}`,
      action: `Install into slot ${other}`,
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

  // an image reMarkable offers for this model, downloaded by the server and checked, then kept ready: installing it is
  // a press of its own, with the same confirmations as a file, an older one named with its version, model and host
  const listImages = () => {
    setWorking("list");
    apiService.tabletImages(device)
      .then(setOffer)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  // the list stays open behind the confirmation, and closes once the download starts
  const download = async (image) => {
    if (!await confirm({
      title: `Download ${image.version}?`,
      text: `Downloads ${image.version} (${mb(image.size)}) from ${offer.host} to this server and checks it against reMarkable's checksum. Nothing is sent to the tablet: once it is ready, Install is a press of its own.`,
      action: "Download",
    })) return;
    setOffer(null);
    setWorking("download");
    apiService.downloadTabletImage(device, image.version)
      .then(read)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const ready = slots?.ready;
  const installReady = async () => {
    if (!await confirm({
      title: `Install ${ready.version} into slot ${other}?`,
      text: `Writes the downloaded ${ready.version} (${mb(ready.size)}) into slot ${other} of ${name} with the tablet's own updater, which checks reMarkable's signature. It takes about ten minutes and cannot be stopped once it writes. Keep the tablet charging and awake. Slot ${slots.running} stays as it is. Once installed, the new one boots at the next restart, whatever causes it, and that cannot be undone here. ${AFTER}`,
      action: `Install into slot ${other}`,
      danger: true,
    })) return;
    if (ready.older && !await confirm({
      title: `Install ${ready.version}, an older version?`,
      text: `${ready.version} is older than what the tablet runs, or that version is not known. ${OLDER}`,
      action: "Install the older version",
      danger: true,
    })) return;
    setWorking("install");
    toast.info(`Sending ${ready.version} to ${name}`);
    tabletWork(apiService.installReadyImage(device, ready.version, ready.older ? ready.confirm : ""))
      .then(read)
      .catch((e) => toast.error(reason(e)))
      .finally(() => setWorking(""));
  };
  const removeReady = () => {
    apiService.removeReadyImage(device)
      .then(read)
      .catch((e) => toast.error(reason(e)));
  };

  const cancelDownload = () => {
    apiService.cancelTabletImageDownload(device)
      .then(read)
      .catch((e) => toast.error(reason(e)));
  };

  const free = !busy && !working && !installing;
  const slotsDesc = `Runs ${slots.os} from slot ${slots.running}. ${slots.next === slots.running ? "The next restart boots the same." : `The next restart boots slot ${slots.next}.`}`
    + (checked ? ` Slot ${other}: ${checked.version || "no version"}, ${checked.sound ? "sound" : `filesystem ${checked.fsck}`}.` : "");
  const installDesc = installing
    ? (slots.job && !slots.job.ended
      ? `${slots.job.kind === "os-download" ? "Downloading" : "Sending"} the image: ${Math.floor((100 * (slots.job.done || 0)) / (slots.job.total || 1))}% of ${mb(slots.job.total || 0)}`
      : `Installing into slot ${other}. Leave the tablet charging and awake.`)
    : ready
      ? `${ready.version} (${mb(ready.size)}) is downloaded from reMarkable and checked, ready to install into slot ${other}.`
      : `reMarkable's image for this tablet, from reMarkable or a file, written into slot ${other} by the tablet's own updater.`;
  // the other slot only once it is checked, and only when it ran before or its last install ended well
  const canSwitch = slots.switch !== "unsupported" && (target === slots.running || (checked?.sound && checked.version && (slots.bootable || []).includes(target)));
  return (
    <>
      <StateRow name="Slots" desc={slotsDesc}>
        {target === other && <button className="btn" disabled={!free || slots.pending} onClick={check}>{working === "check" ? "Checking…" : `Check slot ${other}`}</button>}
        {canSwitch && <button className="btn" disabled={!free || slots.pending} onClick={switchTo}>{`Boot slot ${target} next`}</button>}
        {slots.switch === "unsupported" && <small>Switching slots is not supported on this model</small>}
      </StateRow>
      <StateRow name="Install OS image" desc={installDesc}>
        {ready && <button className="btn" disabled={!free || slots.pending || slots.next !== slots.running} onClick={installReady}>{`Install ${ready.version}`}</button>}
        {ready && <button className="btn" disabled={!free} onClick={removeReady}>Remove</button>}
        <button className="btn" disabled={!free || slots.pending || slots.next !== slots.running} onClick={listImages}>{working === "list" ? "Reading…" : "From reMarkable"}</button>
        <button className="btn" disabled={!free || slots.pending || slots.next !== slots.running} onClick={() => chooser.current.click()}>From a file</button>
        {slots.job?.kind === "os-download" && !slots.job.ended && <button className="btn" onClick={cancelDownload}>Cancel download</button>}
        <input ref={chooser} type="file" accept=".swu" hidden aria-label="OS image" onChange={(e) => { install(e.target.files[0]); e.target.value = ""; }} />
      </StateRow>
      {offer && (
        <Dialog title={`reMarkable's images for ${offer.model}`} onClose={() => setOffer(null)} footer={<button type="button" className="btn" onClick={() => setOffer(null)}>Cancel</button>}>
          {offer.images.length === 0 ? <p>reMarkable offers no image for this model that this server can install.</p> : (
            <div className="choices">
              {offer.images.map((i, n) => (
                <button type="button" key={i.version} onClick={() => download(i)}>
                  <strong>{i.version}{n === 0 ? " · Newest" : ""}{i.version === slots.os ? " · Runs now" : ""}</strong>
                  <span>{mb(i.size)} from {offer.host}{i.older ? ". Older than what runs now" : ""}</span>
                </button>
              ))}
            </div>
          )}
        </Dialog>
      )}
    </>
  );
}
