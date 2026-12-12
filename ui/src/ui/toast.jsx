import { useEffect, useState } from "react";

// Short messages in the corner. `toast.success("Renamed")`, `toast.error("...")`.
let listeners = [];
let items = [];
let next = 1;

function push(text, kind) {
  const item = { id: next++, text: String(text), kind };
  items = [...items, item].slice(-4);
  listeners.forEach((l) => l(items));
  setTimeout(() => {
    items = items.filter((i) => i !== item);
    listeners.forEach((l) => l(items));
  }, kind === "error" ? 7000 : 3500);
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
      {list.map((t) => (<div key={t.id} className={`toast ${t.kind}`}>{t.text}</div>))}
    </div>
  );
}
