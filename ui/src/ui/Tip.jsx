import { cloneElement, isValidElement, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

// The web ui's own tooltip, in place of the browser's: `text` shows in a small sheet above what it wraps (below when
// there is no room) while the pointer rests on it or it has the keyboard focus. Escape hides it. What it wraps keeps
// its own accessible name; the tip is tied to it with aria-describedby.
export default function Tip({ text, children, className = "" }) {
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState(null);
  const id = useId();
  const wrap = useRef(null);
  const timer = useRef(null);
  const show = () => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      if (!wrap.current) return;
      const r = wrap.current.getBoundingClientRect();
      const above = r.top > 48;
      setPlace({ left: Math.max(8, Math.min(r.left + r.width / 2, window.innerWidth - 8)), top: above ? r.top - 6 : r.bottom + 6, above });
      setOpen(true);
    }, 250);
  };
  const hide = () => {
    clearTimeout(timer.current);
    setOpen(false);
  };
  useEffect(() => {
    if (!open) return;
    const key = (e) => { if (e.key === "Escape") hide(); };
    document.addEventListener("keydown", key);
    window.addEventListener("scroll", hide, true);
    return () => {
      document.removeEventListener("keydown", key);
      window.removeEventListener("scroll", hide, true);
    };
  }, [open]);
  useEffect(() => () => clearTimeout(timer.current), []);
  if (!text) return children;
  const inner = isValidElement(children) ? cloneElement(children, { "aria-describedby": open ? id : undefined }) : children;
  return (
    <span className={`tip-wrap ${className}`} ref={wrap} onMouseEnter={show} onMouseLeave={hide} onFocus={show} onBlur={hide}>
      {inner}
      {open && place && createPortal(
        <span id={id} role="tooltip" className={`tip ${place.above ? "above" : "below"}`} style={{ left: place.left, top: place.top }}>{text}</span>,
        // an open dialog is drawn above the page: a tip in one stays in it
        wrap.current?.closest("dialog[open]") || document.body,
      )}
    </span>
  );
}
