import { useEffect, useId, useRef, useState } from "react";
import { Link } from "react-router-dom";
import Icon from "./Icon";
import { copy } from "./clientFiles";

// The parts every integration's own page is made of, in the order a page shows them: how it is doing (StatusCard),
// the few settings most people change (Group with Row, Toggle, Choice), a setup guide that closes itself once its
// steps are seen to be done (Guide, Step), and what is rarely needed (Advanced). A setting says itself in one line;
// a longer explanation waits behind More.

// A longer explanation, closed until asked for.
export { Hint };

export function More({ label = "More", children }) {
  return (
    <details className="ig-more">
      <summary>{label}</summary>
      <div>{children}</div>
    </details>
  );
}

// Several More links side by side.
export function Mores({ children }) {
  return <div className="ig-mores">{children}</div>;
}

// How an integration is doing, as one dot before its name: filled when it runs, a ring when it is paused, a square
// when something needs a look, hollow and grey while it starts or is off. The words are in its title and its label,
// so the dot never says it by colour alone. `state` is { mood, title } (see integrationStates.js), or { mood: "off" }.
const DOT = { ok: "on", paused: "paused", warn: "error", off: "off", "": "off" };
export function StatusDot({ state, className = "" }) {
  const kind = DOT[state?.mood || ""] || "off";
  const label = `Status: ${state?.title || "off"}`;
  return <span className={`ig-dot ${kind} ${className}`} role="img" aria-label={label} title={label} />;
}

// The page of an integration: where it is, its name with how it is doing, and what can be done with all of it.
// `trail` is the way back: [{ to, label }, ...], the last one being this page.
export function IntegrationPage({ title, status, trail, onBack, actions, children }) {
  return (
    <div className="page ob">
      <nav className="crumbs" aria-label="You are here">
        <Link to="/integrations">Integrations</Link>
        {trail.map((t, i) => (
          <span key={t.label} className="ig-crumb">
            <Icon name="right" />
            {i < trail.length - 1 && t.to ? <Link to={t.to}>{t.label}</Link> : <span aria-current="page">{t.label}</span>}
          </span>
        ))}
      </nav>
      <div className="page-head">
        <div>
          {onBack && <button type="button" className="btn quiet ob-back" onClick={onBack}><Icon name="left" />Back</button>}
          <h1>{status && <StatusDot state={status} />}{title}</h1>
        </div>
        {actions && <div className="actions">{actions}</div>}
      </div>
      {children}
    </div>
  );
}

// An integration that is not connected has no page yet.
export function NotConnected({ title, heading, text }) {
  return (
    <div className="page narrow">
      <p className="crumbs"><Link to="/integrations">Integrations</Link></p>
      <h1>{title}</h1>
      <div className="empty">
        <strong>{heading}</strong>
        {text}
        <div className="ig-empty-action"><Link className="btn primary" to="/integrations">Go to Integrations</Link></div>
      </div>
    </div>
  );
}

// What the integration last did, in one line, and a few counts. How it is doing is the dot before the page's title;
// `mood` ("ok", "warn", "paused" or "" while starting) only marks the card. chips: [[count, text], ...].
export function StatusCard({ mood = "", line, error, chips = [], children }) {
  return (
    <div className={`ob-status ${mood}`} role="status">
      {line && <div className="ob-status-line muted">{line}</div>}
      {error && <div className="notice error">{error}</div>}
      {chips.length > 0 && (
        <ul className="ob-chips">
          {chips.map(([n, text]) => <li key={text}><b>{n}</b> {text}</li>)}
        </ul>
      )}
      {children && <Mores>{children}</Mores>}
    </div>
  );
}

// A titled card of rows.
export function Group({ heading, children }) {
  return (
    <section className="ob-group">
      {heading && <h2>{heading}</h2>}
      <div className="ob-group-rows">{children}</div>
    </section>
  );
}

// The one line under a name, and behind More the longer explanation.
function Hint({ desc, more }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  if (!desc && !more) return null;
  return (
    <>
      <small>
        {desc}
        {more && <>{desc && " "}<button type="button" className="ig-more-button" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>{open ? "Less" : "More"}</button></>}
      </small>
      {more && open && <div className="ig-more-text" id={id}>{more}</div>}
    </>
  );
}

function RowText({ name, htmlFor, desc, more }) {
  return (
    <span className="ob-row-text">
      {htmlFor ? <label htmlFor={htmlFor}><strong>{name}</strong></label> : <strong>{name}</strong>}
      <Hint desc={desc} more={more} />
    </span>
  );
}

// One setting or fact: its name, one line about it, and its control on the right.
export function Row({ name, desc, more, children }) {
  return (
    <div className="ob-row">
      <RowText name={name} desc={desc} more={more} />
      {children && <span className="ob-row-control">{children}</span>}
    </div>
  );
}

// A row whose content takes the whole width under its name: a form, a block of commands.
export function BlockRow({ name, desc, more, children }) {
  return (
    <div className="ob-row ob-row-block">
      {name && <RowText name={name} desc={desc} more={more} />}
      {children}
    </div>
  );
}

export function Toggle({ label, help, more, checked, onChange, disabled }) {
  const id = useId();
  // shown at once; the page's next load confirms it
  const [on, setOn] = useState(!!checked);
  useEffect(() => setOn(!!checked), [checked]);
  return (
    <div className="ob-row">
      <RowText name={label} htmlFor={id} desc={help} more={more} />
      <input id={id} type="checkbox" className="ob-switch" role="switch" checked={on} disabled={disabled} onChange={(e) => { setOn(e.target.checked); onChange(e.target.checked); }} />
    </div>
  );
}

// Every choice shown at once, the picked one marked: one segmented pill, or with `stacked` a list of radio rows for
// longer texts, or with `chips` separate pills that wrap, for many choices. It is a radio group: the arrow keys move the choice. `options` is { value: text or element };
// `order` names the values in the order to show them, when that is not the object's.
export function Options({ label, labelledBy, value, options, order, stacked, chips, onChange }) {
  const keys = order || Object.keys(options);
  const refs = useRef({});
  const known = keys.some((k) => String(k) === String(value));
  const move = (e, i) => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!d) return;
    e.preventDefault();
    const k = keys[(i + d + keys.length) % keys.length];
    onChange(k);
    refs.current[k]?.focus();
  };
  return (
    <span role="radiogroup" aria-label={label} aria-labelledby={labelledBy} className={`ig-options${stacked ? " stacked" : chips ? " chips" : ""}`}>
      {keys.map((k, i) => {
        const on = String(k) === String(value);
        return (
          <button key={k} type="button" role="radio" aria-checked={on} tabIndex={on || (!known && i === 0) ? 0 : -1} className={on ? "is-on" : ""}
            ref={(el) => { refs.current[k] = el; }} onClick={() => { if (!on) onChange(k); }} onKeyDown={(e) => move(e, i)}>
            {options[k]}
          </button>
        );
      })}
    </span>
  );
}

// A setting with a few values. Short texts sit beside the name as pills; long ones go below it as radio rows.
export function Choice({ label, help, more, value, options, order, onChange }) {
  const id = useId();
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const keys = order || Object.keys(options);
  const stacked = keys.some((k) => String(options[k]).length > 16);
  return (
    <div className={stacked ? "ob-row ob-row-stacked" : "ob-row"}>
      <span className="ob-row-text">
        <strong id={id}>{label}</strong>
        <Hint desc={help} more={more} />
      </span>
      <Options labelledBy={id} value={v} options={options} order={keys} stacked={stacked} onChange={(k) => { setV(k); onChange(k); }} />
    </div>
  );
}

// A row that opens a page of its own, like the settings of a phone.
export function NavRow({ icon, name, desc, onOpen }) {
  return (
    <button type="button" className="ob-row ob-nav" onClick={onOpen}>
      <Icon name={icon} />
      <span className="ob-row-text"><strong>{name}</strong>{desc && <small>{desc}</small>}</span>
      <Icon name="right" />
    </button>
  );
}

// A section that starts closed and says in its heading how it stands. It opens itself when `open` turns true and
// closes itself when it turns false; in between it is the reader's.
function Fold({ className, heading, state, mark, done, open, children }) {
  const [isOpen, setOpen] = useState(!!open);
  useEffect(() => setOpen(!!open), [open]);
  return (
    <details className={`ig-fold ${className}${done ? " is-done" : ""}`} open={isOpen} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>
        {mark && <span className="ig-fold-mark">{done && <Icon name="check" label="Done" />}</span>}
        <span className="ig-fold-head"><strong>{heading}</strong>{state && <small>{state}</small>}</span>
        <span className="ig-fold-arrow"><Icon name="down" /></span>
      </summary>
      <div className="ig-fold-body">{children}</div>
    </details>
  );
}

// A short numbered guide. It is open while there is something left to do and `open` says so, and closed, with a
// mark, once every step is seen to be done.
export function Guide({ heading, state, done, open, intro, children }) {
  return (
    <Fold className="ig-guide" mark heading={heading} state={state} done={done} open={open && !done}>
      {intro && <div className="ig-guide-intro">{intro}</div>}
      <ol className="ig-steps">{children}</ol>
    </Fold>
  );
}

export function Step({ n, name, desc, more, done, children }) {
  return (
    <li className={`ig-step${done ? " is-done" : ""}`}>
      <span className="ig-step-mark">{done ? <Icon name="check" label="Done" /> : <span aria-hidden="true">{n}</span>}</span>
      <div className="ig-step-body">
        <strong>{name}</strong>
        <Hint desc={desc} more={more} />
        {children && <div className="ig-step-control">{children}</div>}
      </div>
    </li>
  );
}

// What is rarely needed, closed until asked for.
export function Advanced({ state, open, children }) {
  return (
    <Fold className="ig-advanced" heading="Advanced" state={state} open={open}>
      <div className="ob-group-rows">{children}</div>
    </Fold>
  );
}

// Lines for a terminal, with a button that copies them, under one line that says where to run them.
export function Commands({ text, label = "Commands", where = TERMINAL_WHERE }) {
  return (
    <>
    {where && <small className="ig-commands-where">{where}</small>}
    <div className="copy-line">
      <pre aria-label={label}>{text}</pre>
      <button type="button" className="btn" onClick={() => copy(text)}>Copy</button>
    </div>
    </>
  );
}

// The reMarkable's address, as the commands use it.
export function TabletField({ value, onChange }) {
  return (
    <label className="ig-inline-field">
      <span>The reMarkable's address</span>
      <input type="text" className="ob-tablet" value={value} onChange={(e) => onChange(e.target.value)} spellCheck="false" autoComplete="off" />
    </label>
  );
}

export const TABLET_HELP = "10.11.99.1 over the USB cable. On Wi-Fi, the address under Settings, Help, About, Copyrights and licenses on the reMarkable. The SSH password is shown there too.";
export const TERMINAL_HELP = "Each command asks for the reMarkable's SSH password. On Windows, use PowerShell.";
// Said once above the commands: where to run them.
export const TERMINAL_WHERE = "Open a terminal in the folder the downloaded files are in, then run:";

// A setting that is one line of text, saved with its button: its name, one line about it, the box.
export function TextSetting({ label, desc, more, value, onSave, type = "text", name, placeholder }) {
  const id = useId();
  const [text, setText] = useState(value || "");
  useEffect(() => setText(value || ""), [value]);
  return (
    <div className="ob-row ob-row-block">
      <RowText name={label} htmlFor={id} desc={desc} more={more} />
      <form className="ig-inline-form" onSubmit={(e) => { e.preventDefault(); onSave(text.trim()); }}>
        <input id={id} type={type} name={name} value={text} onChange={(e) => setText(e.target.value)} placeholder={placeholder} spellCheck="false" autoComplete="off" />
        <button type="submit" className="btn">Save</button>
      </form>
    </div>
  );
}

// An address called after every good pass, for a monitor that warns when the calls stop.
export function Monitor({ label, more, value, onSave }) {
  return <TextSetting label={label} desc="Empty: no address is called." more={more} value={value} onSave={onSave} type="url" placeholder="https://status.example.com/api/push/CHANGE_ME?status=up&msg=OK" />;
}

// An integration with a page of its own, as a row of the Integrations list, its dot before its name.
export function IntegrationRow({ to, icon, name, kind, state, className = "", onOpen }) {
  return (
    <tr className={`ob-open ${className}`} onClick={onOpen}>
      <td>
        <Link className="name-cell" to={to} onClick={(e) => e.stopPropagation()}>
          <StatusDot state={state} /><Icon name={icon} /><span>{name}</span>
        </Link>
      </td>
      <td className="num">{kind}</td>
      <td className="row-actions"><Icon name="right" /></td>
    </tr>
  );
}
