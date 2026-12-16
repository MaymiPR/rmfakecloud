import { useEffect, useRef, useState } from "react";
import Icon from "./Icon";

// The web ui's own dropdown, in place of the browser's <select>: a button that shows the chosen option and opens a
// list styled as the app's menus. `options`: [{ value, label }]. `onChange` gets the chosen value. The keyboard works
// as in a select: arrows move, Enter or Space chooses, Escape closes, Home and End jump, a letter finds an option.
export default function Select({ value, options, onChange, name, label, className = "" }) {
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(0);
  const [place, setPlace] = useState(null);
  const wrap = useRef(null);
  const btn = useRef(null);
  const list = useRef(null);
  const chosen = options.find((o) => o.value === value) || options[0];
  const index = Math.max(0, options.findIndex((o) => o.value === value));
  // the list floats over the page, so a dialog or a box that scrolls does not cut it off; it opens upwards when
  // there is no room below
  const measure = () => {
    if (!btn.current) return;
    const r = btn.current.getBoundingClientRect();
    const room = Math.min(288, 8 + 36 * options.length);
    const below = window.innerHeight - r.bottom > room || r.top < room;
    setPlace({ left: r.left, width: r.width, ...(below ? { top: r.bottom + 4, bottom: "auto" } : { top: "auto", bottom: window.innerHeight - r.top + 4 }) });
  };
  useEffect(() => {
    if (!open) return;
    const away = (e) => { if (!wrap.current || !wrap.current.contains(e.target)) setOpen(false); };
    const moved = (e) => { if (!list.current || !list.current.contains(e.target)) measure(); };
    document.addEventListener("mousedown", away);
    window.addEventListener("scroll", moved, true);
    window.addEventListener("resize", measure);
    return () => {
      document.removeEventListener("mousedown", away);
      window.removeEventListener("scroll", moved, true);
      window.removeEventListener("resize", measure);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);
  useEffect(() => {
    if (open) list.current?.children[at]?.scrollIntoView({ block: "nearest" });
  }, [open, at]);
  const choose = (i) => {
    setOpen(false);
    btn.current?.focus();
    if (options[i] && options[i].value !== value) onChange(options[i].value);
  };
  const openAt = (i) => {
    measure();
    setAt(i);
    setOpen(true);
  };
  const key = (e) => {
    const last = options.length - 1;
    const move = { ArrowDown: Math.min(at + 1, last), ArrowUp: Math.max(at - 1, 0), Home: 0, End: last };
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        openAt(index);
      }
      return;
    }
    if (e.key in move) {
      e.preventDefault();
      setAt(move[e.key]);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      choose(at);
    } else if (e.key === "Escape" || e.key === "Tab") {
      // Escape closes the list, not the dialog it is in
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
      }
      setOpen(false);
    } else if (e.key.length === 1) {
      const i = options.findIndex((o, j) => j > at && o.label.toLowerCase().startsWith(e.key.toLowerCase()));
      const first = options.findIndex((o) => o.label.toLowerCase().startsWith(e.key.toLowerCase()));
      if (i >= 0 || first >= 0) setAt(i >= 0 ? i : first);
    }
  };
  return (
    <span className={`select-wrap ${className}`} ref={wrap}>
      <button ref={btn} type="button" name={name} className="select" aria-haspopup="listbox" aria-expanded={open}
        aria-label={label ? `${label}: ${chosen?.label || ""}` : undefined} onClick={() => (open ? setOpen(false) : openAt(index))} onKeyDown={key}>
        <span className="select-value">{chosen?.label}</span>
        <Icon name="down" />
      </button>
      {open && (
        <div className="menu select-list" role="listbox" ref={list} aria-label={label} onKeyDown={key} style={{ position: "fixed", ...place }}>
          {options.map((o, i) => (
            <button key={o.value} type="button" role="option" aria-selected={o.value === value} tabIndex={-1}
              className={`${i === at ? "at" : ""} ${o.value === value ? "chosen" : ""}`}
              onMouseEnter={() => setAt(i)} onMouseDown={(e) => e.preventDefault()} onClick={() => choose(i)}>
              <span>{o.label}</span>{o.value === value && <Icon name="check" />}
            </button>
          ))}
        </div>
      )}
    </span>
  );
}
