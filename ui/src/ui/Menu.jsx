import { useEffect, useRef, useState } from "react";

// A button that opens a small list of actions. `items`: [{ label, onClick, danger }] or "-" for a divider.
export default function Menu({ button, label, className = "btn quiet icon", items, up }) {
  const [open, setOpen] = useState(false);
  const wrap = useRef(null);
  useEffect(() => {
    if (!open) return;
    const away = (e) => { if (!wrap.current || !wrap.current.contains(e.target)) setOpen(false); };
    const key = (e) => { if (e.key === "Escape") setOpen(false); };
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", key);
    return () => { document.removeEventListener("mousedown", away); document.removeEventListener("keydown", key); };
  }, [open]);
  return (
    <span className="menu-wrap" ref={wrap}>
      <button type="button" className={className} aria-label={label} aria-haspopup="menu" aria-expanded={open}
        onClick={(e) => { e.stopPropagation(); setOpen(!open); }}>{button}</button>
      {open && (
        <div className={`menu ${up ? "up" : ""}`} role="menu">
          {items.filter(Boolean).map((it, i) => it === "-" ? <hr key={i} /> : (
            <button key={i} type="button" role="menuitem" className={it.danger ? "danger" : ""}
              onClick={(e) => { e.stopPropagation(); setOpen(false); it.onClick(); }}>{it.label}</button>
          ))}
        </div>
      )}
    </span>
  );
}
