import { useMemo, useState } from "react";
import Icon from "../../ui/Icon";
import Menu from "../../ui/Menu";
import { More } from "../../ui/integration";

// The notes sent to the reMarkable, made for many: a search box, a filter by form, and one compact row per note with
// its name and folder, the form it has on the reMarkable as a two-state control (click the other side to switch),
// and a quiet menu for the rest. The list scrolls within a fixed height and shows a page at a time.
//
// sent: [{ note, path, notebook, kept }] as /ui/api/obsidian sends it. pending: { [note]: "switch" | "archive" }.
// onSwitch(note, to) with to "pdf" or "notebook"; onArchive(note). `extra(note)` adds marks after a note's name and
// `actions(note)` adds entries to its menu, for what other parts of the page know about a note.

const PAGE = 50;
const FORMS = { all: "All", pdf: "PDF", notebook: "Notebook" };

const nameOf = (note) => note.split("/").pop().replace(/\.md$/, "");
const folderOf = (note) => (note.includes("/") ? note.slice(0, note.lastIndexOf("/")) : "");

// The two forms of a note, one of them pressed. The pressed one is where the note is; the other switches it.
function FormSwitch({ name, notebook, busy, disabled, onSwitch }) {
  const side = (to, label) => {
    const on = (to === "notebook") === notebook;
    return (
      <button type="button" className={on ? "is-on" : ""} aria-pressed={on} disabled={disabled || busy || on}
        title={on ? `${name} is a ${label.toLowerCase()} on the reMarkable` : `Switch ${name} to a ${label.toLowerCase()}`}
        onClick={() => onSwitch(to)}>{label}</button>
    );
  };
  return (
    <span className={`sn-form${busy ? " is-busy" : ""}`} role="group" aria-label={`Form of ${name} on the reMarkable`}>
      {side("pdf", "PDF")}
      {side("notebook", "Notebook")}
    </span>
  );
}

export default function SentNotes({ sent, paused, pending, onSwitch, onArchive, extra, actions }) {
  const [query, setQuery] = useState("");
  const [form, setForm] = useState("all");
  const [shown, setShown] = useState(PAGE);
  const counts = useMemo(() => ({
    all: sent.length,
    pdf: sent.filter((n) => !n.notebook).length,
    notebook: sent.filter((n) => n.notebook).length,
  }), [sent]);
  // by name, then by folder; a search matches the name and the folder
  const rows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return sent
      .filter((n) => form === "all" || (form === "notebook") === !!n.notebook)
      .filter((n) => !q || n.note.toLowerCase().includes(q))
      .sort((a, b) => nameOf(a.note).localeCompare(nameOf(b.note), undefined, { sensitivity: "base", numeric: true })
        || folderOf(a.note).localeCompare(folderOf(b.note), undefined, { sensitivity: "base" }));
  }, [sent, query, form]);
  const visible = rows.slice(0, shown);
  const filtered = rows.length !== sent.length;

  return (
    <section className="ob-group sn" aria-label="Sent notes">
      <div className="sn-head">
        <h2>Sent notes</h2>
        <More label="How it works">
          <p>Each note is on the reMarkable as a PDF or as a notebook you can type in. Click the other form to switch: what you type in the notebook goes into the note. Tables, images and code show as a one-line stand-in and stay as they are.</p>
          <p>Archive, in a note's menu, takes its copy off the reMarkable into this server's Archive. The note stays in the vault.</p>
          <p>A note marked "+ notebook" or "+ PDF" has its other form kept on this server: a switch took it off the reMarkable with everything written on it. Versions, in its menu, lists what is kept, to download or to move into Archive.</p>
        </More>
      </div>
      {paused && <p className="sn-paused muted">Everything is paused: turn Pause everything off to switch a note.</p>}
      <div className="sn-tools">
        <input type="search" className="ob-search sn-search" placeholder="Find a note" aria-label="Find a note" value={query}
          onChange={(e) => { setQuery(e.target.value); setShown(PAGE); }} />
        <span className="sn-filter" role="radiogroup" aria-label="Show">
          {Object.entries(FORMS).map(([k, label]) => (
            <button key={k} type="button" role="radio" aria-checked={form === k} className={form === k ? "is-on" : ""}
              onClick={() => { setForm(k); setShown(PAGE); }}>{label} <span className="sn-count">{counts[k]}</span></button>
          ))}
        </span>
      </div>
      {rows.length === 0 ? (
        <p className="sn-empty muted">{query.trim() ? `No sent note matches "${query.trim()}".` : `No note is a ${FORMS[form].toLowerCase()} now.`}</p>
      ) : (
        <ul className="sn-list">
          {visible.map((n) => {
            const name = nameOf(n.note);
            const folder = folderOf(n.note);
            const busy = pending[n.note];
            const more = busy ? [{ label: busy === "archive" ? "Archiving..." : "Switching...", onClick: () => {} }] : [
              ...(actions ? actions(n) || [] : []),
              { label: "Archive", onClick: () => onArchive(n.note) },
            ];
            return (
              <li key={n.note} className={busy ? "is-busy" : ""}>
                <span className="sn-name">
                  <strong title={n.note}>{name}</strong>
                  {extra && extra(n)}
                  {folder && <small>{folder}</small>}
                </span>
                {busy && <span className="sn-busy muted" role="status">{busy === "archive" ? "Archiving..." : "Switching..."}</span>}
                <FormSwitch name={name} notebook={!!n.notebook} busy={!!busy} disabled={paused}
                  onSwitch={(to) => onSwitch(n.note, to)} />
                <Menu floating label={`More for ${name}`} button={<Icon name="more" />} items={more} />
              </li>
            );
          })}
        </ul>
      )}
      <div className="sn-foot muted">
        <span>{filtered ? `${rows.length} of ${sent.length} notes` : `${sent.length} ${sent.length === 1 ? "note" : "notes"}`}</span>
        {rows.length > shown && <button type="button" className="btn small" onClick={() => setShown(shown + PAGE)}>Show {Math.min(PAGE, rows.length - shown)} more</button>}
      </div>
    </section>
  );
}
