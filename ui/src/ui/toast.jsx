import { useEffect, useState } from "react";

// Short messages in the corner. `toast.success("Renamed")`, `toast.error("...")`. A message goes after 3.5 seconds; a
// failure stays until it is closed, so it is not missed (docs/design/spec.html, Toast).
let listeners = [];
let items = [];
let next = 1;

function push(text, kind) {
  const item = { id: next++, text: String(text), kind };
  items = [...items, item].slice(-4);
  listeners.forEach((l) => l(items));
  if (kind !== "error") setTimeout(() => close(item.id), 3500);
}

function close(id) {
  items = items.filter((i) => i.id !== id);
  listeners.forEach((l) => l(items));
}

export const toast = {
  success: (t) => push(t, "info"),
  info: (t) => push(t, "info"),
  error: (t) => push(t, "error"),
};

// The text of whatever was thrown: an Error, a string, or a bare http status.
export const reason = (e) => (e && e.message) || (typeof e === "number" ? `the server answered ${e}` : String(e));

export function Toasts() {
  const [list, setList] = useState(items);
  useEffect(() => {
    listeners.push(setList);
    // a message raised while the page was first drawn came before this listened
    setList(items);
    return () => { listeners = listeners.filter((l) => l !== setList); };
  }, []);
  return (
    <div className="toasts" role="status" aria-live="polite">
      {list.map((t) => (
        <div key={t.id} className={`toast ${t.kind}`} role={t.kind === "error" ? "alert" : undefined}>
          <span>{t.text}</span>
          {t.kind === "error" && <button type="button" className="toast-close" onClick={() => close(t.id)}>Close</button>}
        </div>
      ))}
    </div>
  );
}
