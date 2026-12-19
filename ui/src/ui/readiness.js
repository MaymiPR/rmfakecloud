// Whether a tablet can take a change now, read once for every part of the page that asks: the tablet's head line and
// each action's dialog share one read every 30 seconds while the page is in view, and again on a server event.
import { useEffect, useState } from "react";
import { readiness as readReadiness } from "../services/tablet.api";

const EVERY = 30000;
const kept = new Map(); // device -> { value, listeners: Set, timer, asking }

function ask(device) {
  const k = kept.get(device);
  if (!k || k.asking || document.visibilityState !== "visible") return;
  k.asking = true;
  readReadiness(device)
    .then((r) => { k.value = r && typeof r.reason === "string" ? r : null; })
    .catch(() => { k.value = null; })
    .finally(() => { k.asking = false; k.listeners.forEach((f) => f(k.value)); });
}

// the readiness of `device`, or null while it is not known; nothing is read when `device` is empty
export function useReadiness(device) {
  const [value, setValue] = useState(() => (device && kept.get(device)?.value) || null);
  useEffect(() => {
    if (!device) { setValue(null); return undefined; }
    let k = kept.get(device);
    if (!k) {
      k = { value: null, listeners: new Set(), timer: null, asking: false };
      kept.set(device, k);
    }
    const first = k.listeners.size === 0;
    k.listeners.add(setValue);
    setValue(k.value);
    const again = () => ask(device);
    if (first) {
      k.timer = setInterval(again, EVERY);
      document.addEventListener("visibilitychange", again);
      window.addEventListener("rmfakecloud:changed", again);
      k.stop = () => {
        clearInterval(k.timer);
        document.removeEventListener("visibilitychange", again);
        window.removeEventListener("rmfakecloud:changed", again);
      };
      ask(device);
    }
    return () => {
      k.listeners.delete(setValue);
      if (k.listeners.size === 0) { k.stop(); kept.delete(device); }
    };
  }, [device]);
  return value;
}
