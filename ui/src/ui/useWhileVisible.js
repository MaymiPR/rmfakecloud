import { useEffect, useRef } from "react";

// Runs `fn` now, every `ms` while the page is in view, and again as it comes back into view: what a page shows stays
// today's without a refresh, and a page in a background tab asks nothing.
export default function useWhileVisible(fn, ms, on = true) {
  const latest = useRef(fn);
  useEffect(() => { latest.current = fn; }, [fn]);
  useEffect(() => {
    if (!on) return undefined;
    const run = () => { if (document.visibilityState === "visible") latest.current(); };
    run();
    const id = setInterval(run, ms);
    document.addEventListener("visibilitychange", run);
    return () => {
      clearInterval(id);
      document.removeEventListener("visibilitychange", run);
    };
  }, [ms, on]);
}
