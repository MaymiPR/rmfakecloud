// Light, dark or the device's own: kept in this browser. Every place that shows or sets it (the top bar's button,
// Your account) hears a change made in another.
import { useEffect, useState } from "react";

export const THEMES = ["auto", "light", "dark"];
const EVENT = "rm-theme";

const read = () => {
  try { return THEMES.includes(localStorage.getItem("theme")) ? localStorage.getItem("theme") : "auto"; } catch { return "auto"; }
};

export function setTheme(next) {
  try {
    if (next === "auto") localStorage.removeItem("theme"); else localStorage.setItem("theme", next);
  } catch { /* private mode: for this page only */ }
  if (next === "auto") delete document.documentElement.dataset.theme; else document.documentElement.dataset.theme = next;
  window.dispatchEvent(new Event(EVENT));
}

export function useTheme() {
  const [theme, set] = useState(read);
  useEffect(() => {
    const hear = () => set(read());
    window.addEventListener(EVENT, hear);
    return () => window.removeEventListener(EVENT, hear);
  }, []);
  return [theme, setTheme];
}
