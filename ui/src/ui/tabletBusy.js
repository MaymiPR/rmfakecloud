import { useEffect, useState } from "react";

// Whether an action of the tablet link runs now: the server runs one at a time on a tablet, so every button of the
// link waits while one runs, not only the one pressed.
let running = 0;
const EVENT = "rmfakecloud:tablet-busy";

export function tabletWork(promise) {
  running += 1;
  window.dispatchEvent(new CustomEvent(EVENT));
  return promise.finally(() => {
    running -= 1;
    window.dispatchEvent(new CustomEvent(EVENT));
  });
}

export function useTabletBusy() {
  const [busy, setBusy] = useState(running > 0);
  useEffect(() => {
    const on = () => setBusy(running > 0);
    window.addEventListener(EVENT, on);
    return () => window.removeEventListener(EVENT, on);
  }, []);
  return busy;
}
