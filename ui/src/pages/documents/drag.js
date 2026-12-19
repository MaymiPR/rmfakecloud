// Moving rows by dragging them, with a mouse, a finger or a pen.
//
// Press and hold a row (or, with a mouse, press and move) and it lifts: a card with its icon and name follows the
// pointer, and the rows that come along fade. Folder rows and breadcrumbs marked with `data-drop` take it. Holding
// it over a folder row opens that folder, so it can go deeper; near the top or bottom of the window the page
// scrolls. Letting go anywhere else, or Escape, sends the card back. A short press is still a click, and on a touch
// screen moving before the hold scrolls the page as usual.
//
// Files dragged in from the computer use the browser's own drag and drop, which this does not touch.

const HOLD_MS = 380; // a hold this long lifts the row
const SLOP_PX = 8; // movement allowed during the hold; with a mouse, moving further lifts at once
const OPEN_MS = 900; // hovering over a folder row this long opens it
const EDGE_PX = 64; // scroll zone at the top and bottom of the window

// true while a row is lifted; guardTouch() reads it
let active = false;

/** Install on the list once: a finger that holds a lifted row moves it instead of the page. Browsers only let a
 *  page stop scrolling from a touch listener that was there before the finger came down. */
export function guardTouch(el) {
  const block = (e) => { if (active && e.cancelable) e.preventDefault(); };
  el.addEventListener("touchmove", block, { passive: false });
  return () => el.removeEventListener("touchmove", block);
}

const reduced = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

function makeGhost(row, count) {
  const ghost = document.createElement("div");
  ghost.className = "drag-ghost";
  ghost.setAttribute("aria-hidden", "true");
  const icon = row.querySelector(".icon-svg");
  if (icon) ghost.appendChild(icon.cloneNode(true));
  const name = document.createElement("span");
  name.textContent = row.querySelector(".name-cell span")?.textContent || "";
  ghost.appendChild(name);
  if (count > 1) {
    const more = document.createElement("b");
    more.textContent = `+${count - 1}`;
    ghost.appendChild(more);
  }
  document.body.appendChild(ghost);
  return ghost;
}

// A click right after a drag is the end of the drag, not a click on what is under the pointer.
// A new press is a new gesture, so its click goes through.
function swallowNextClick() {
  const stop = (e) => { e.preventDefault(); e.stopPropagation(); done(); };
  const done = () => {
    window.removeEventListener("click", stop, { capture: true });
    window.removeEventListener("pointerdown", done, { capture: true });
  };
  window.addEventListener("click", stop, { capture: true });
  window.addEventListener("pointerdown", done, { capture: true });
  setTimeout(done, 400);
}

/**
 * Starts watching a press on a row. `opts`:
 *   items: what moves (the row, or every ticked row when this one is ticked)
 *   canDrop(id): whether a target takes these items
 *   onOver(id | null, items): the target under the pointer changed
 *   onDrop(id, items): let go over a target
 *   onOpen(id): hovered over a folder row long enough
 *   onLift(items) / onEnd(): the drag starts / is over, dropped or not
 */
export function pressRow(event, row, opts) {
  if (event.button !== 0 || !event.isPrimary) return;
  // the check box, the menu and other controls in a row keep their own behaviour
  if (event.target.closest("input, button, select, textarea, [role=menu], [role=menuitem]")) return;

  const touchLike = event.pointerType !== "mouse";
  const start = { x: event.clientX, y: event.clientY };
  let at = { ...start };
  let lifted = false;
  let ghost = null;
  let over = null;
  let openTimer = 0;
  let scrollFrame = 0;
  const origin = row.getBoundingClientRect();
  const sources = () => opts.items.map((i) => document.querySelector(`[data-row="${CSS.escape(i.id)}"]`)).filter(Boolean);

  const place = () => {
    if (ghost) ghost.style.transform = `translate(${at.x + 14}px, ${at.y + 14}px)`;
  };

  const setOver = (id) => {
    if (id === over) return;
    over = id;
    clearTimeout(openTimer);
    opts.onOver(id, opts.items);
    if (id !== null && opts.onOpen && document.querySelector(`[data-row][data-drop="${CSS.escape(id)}"]`)) {
      openTimer = setTimeout(() => { if (over === id) { over = null; opts.onOver(null, opts.items); opts.onOpen(id); } }, OPEN_MS);
    }
  };

  const hitTest = () => {
    const el = document.elementFromPoint(at.x, at.y);
    const target = el?.closest("[data-drop]");
    const id = target ? target.getAttribute("data-drop") : null;
    setOver(id !== null && opts.canDrop(id) ? id : null);
  };

  const edgeScroll = () => {
    cancelAnimationFrame(scrollFrame);
    const dy = at.y < EDGE_PX ? -(EDGE_PX - at.y) / 4 : at.y > window.innerHeight - EDGE_PX ? (at.y - (window.innerHeight - EDGE_PX)) / 4 : 0;
    if (dy && lifted) {
      window.scrollBy(0, dy);
      hitTest();
      scrollFrame = requestAnimationFrame(edgeScroll);
    }
  };

  const lift = () => {
    if (lifted) return;
    lifted = true;
    active = true;
    clearTimeout(holdTimer);
    window.getSelection?.()?.removeAllRanges();
    ghost = makeGhost(row, opts.items.length);
    ghost.classList.add("lifting");
    place();
    requestAnimationFrame(() => ghost?.classList.remove("lifting"));
    for (const s of sources()) s.classList.add("carried");
    document.documentElement.classList.add("moving-rows");
    if (touchLike) navigator.vibrate?.(12);
    opts.onLift?.(opts.items);
    hitTest();
  };

  const cleanup = () => {
    active = false;
    clearTimeout(holdTimer);
    clearTimeout(openTimer);
    cancelAnimationFrame(scrollFrame);
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("keydown", key, true);
    window.removeEventListener("contextmenu", blockMenu, true);
    for (const s of sources()) s.classList.remove("carried");
    document.documentElement.classList.remove("moving-rows");
  };

  const finish = (dropped) => {
    const g = ghost;
    ghost = null;
    if (g) {
      if (reduced()) {
        g.remove();
      } else if (dropped) {
        g.classList.add("dropped");
        setTimeout(() => g.remove(), 160);
      } else {
        // back to where it came from
        g.classList.add("returning");
        g.style.transform = `translate(${origin.left + 14}px, ${origin.top + origin.height / 2 - 18}px)`;
        setTimeout(() => g.remove(), 220);
      }
    }
    opts.onOver(null, opts.items);
    opts.onEnd?.();
  };

  const move = (e) => {
    if (e.pointerId !== event.pointerId) return;
    at = { x: e.clientX, y: e.clientY };
    if (!lifted) {
      const far = Math.hypot(at.x - start.x, at.y - start.y) > SLOP_PX;
      if (far && touchLike) { cleanup(); return; } // a scroll, not a hold
      if (far) lift(); else return;
    }
    e.preventDefault();
    place();
    hitTest();
    edgeScroll();
  };

  const up = (e) => {
    if (e.pointerId !== event.pointerId) return;
    cleanup();
    if (!lifted) return; // a click
    swallowNextClick();
    const target = over;
    finish(target !== null);
    if (target !== null) opts.onDrop(target, opts.items);
  };

  const cancel = () => {
    cleanup();
    if (lifted) finish(false);
  };

  const key = (e) => {
    if (e.key === "Escape" && lifted) {
      e.preventDefault();
      e.stopPropagation();
      cancel();
    }
  };

  // a long press must not open the browser's menu for the link under it
  const blockMenu = (e) => e.preventDefault();

  const holdTimer = setTimeout(lift, HOLD_MS);
  window.addEventListener("pointermove", move, { passive: false });
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("keydown", key, true);
  window.addEventListener("contextmenu", blockMenu, true);
}
