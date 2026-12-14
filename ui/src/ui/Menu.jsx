import { useEffect, useRef, useState } from "react";

// A button that opens a small list of actions. `items`: [{ label, onClick, danger }] or "-" for a divider.
// `floating` places the list over the page, for a button inside a box that scrolls and would cut the list off; it
// opens upwards when there is no room below, and follows its button when the page scrolls.
export default function Menu({ button, label, className = "btn quiet icon", items, up, floating }) {
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState(null);
  const wrap = useRef(null);
  const btn = useRef(null);
  const n = items.filter(Boolean).length;
  const measure = () => {
    const r = btn.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom > 40 + 36 * n;
    setPlace({ position: "fixed", right: window.innerWidth - r.right, ...(below ? { top: r.bottom + 4 } : { top: "auto", bottom: window.innerHeight - r.top + 4 }) });
  };
  useEffect(() => {
    if (!open) return;
    const away = (e) => { if (!wrap.current || !wrap.current.contains(e.target)) setOpen(false); };
    const key = (e) => { if (e.key === "Escape") setOpen(false); };
    const scrolled = () => measure();
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", key);
    if (floating) window.addEventListener("scroll", scrolled, true);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", key);
      window.removeEventListener("scroll", scrolled, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, floating]);
  const toggle = (e) => {
    e.stopPropagation();
    if (!open && floating) measure();
    setOpen(!open);
  };
  return (
    <span className="menu-wrap" ref={wrap}>
      <button ref={btn} type="button" className={className} aria-label={label} aria-haspopup="menu" aria-expanded={open}
        onClick={toggle}>{button}</button>
      {open && (
        <div className={`menu ${up ? "up" : ""}`} role="menu" style={floating ? place : undefined}>
          {items.filter(Boolean).map((it, i) => it === "-" ? <hr key={i} /> : (
            <button key={i} type="button" role="menuitem" className={it.danger ? "danger" : ""}
              onClick={(e) => { e.stopPropagation(); setOpen(false); it.onClick(); }}>{it.label}</button>
          ))}
        </div>
      )}
    </span>
  );
}
