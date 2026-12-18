import { useCallback, useRef, useState } from "react";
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
const AFTER = "After that restart, link the tablet again and re-apply the cloud proxy, the mods and triple-tap.";

// The OS rows for the tablet's two system slots: the other slot checked, the next boot switched, and an OS image
// installed into the other slot by the tablet's own updater. Each change names what it does and asks first; none
// restarts the tablet.
export default function TabletSlots({ device, name, busy }) {
  const [slots, setSlots] = useState(null);
  const [checked, setChecked] = useState(null);
  const [working, setWorking] = useState("");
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

  const ready = !busy && !working && !installing;
  const slotsDesc = `Runs ${slots.os} from slot ${slots.running}. ${slots.next === slots.running ? "The next restart boots the same." : `The next restart boots slot ${slots.next}.`}`
    + (checked ? ` Slot ${other}: ${checked.version || "no version"}, ${checked.sound ? "sound" : `filesystem ${checked.fsck}`}.` : "");
  const installDesc = installing
    ? (slots.job && !slots.job.ended ? "Sending the image…" : `Installing into slot ${other}. Leave the tablet charging and awake.`)
    : `A reMarkable image for this tablet, written into slot ${other} by the tablet's own updater.`;
  // the other slot only once it is checked, and only when it ran before or its last install ended well
  const canSwitch = slots.switch !== "unsupported" && (target === slots.running || (checked?.sound && checked.version && (slots.bootable || []).includes(target)));
  return (
    <>
      <StateRow name="Slots" desc={slotsDesc}>
        {target === other && <button className="btn" disabled={!ready || slots.pending} onClick={check}>{working === "check" ? "Checking…" : `Check slot ${other}`}</button>}
        {canSwitch && <button className="btn" disabled={!ready || slots.pending} onClick={switchTo}>{`Boot slot ${target} next`}</button>}
        {slots.switch === "unsupported" && <small>Switching slots is not supported on this model</small>}
      </StateRow>
      <StateRow name="Install OS image" desc={installDesc}>
        <button className="btn" disabled={!ready || slots.pending || slots.next !== slots.running} onClick={() => chooser.current.click()}>Choose image</button>
        <input ref={chooser} type="file" accept=".swu" hidden aria-label="OS image" onChange={(e) => { install(e.target.files[0]); e.target.value = ""; }} />
      </StateRow>
    </>
  );
}
