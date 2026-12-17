import { useEffect, useState } from "react";
import apiService from "../services/api.service";
import { Dialog, confirm } from "./Dialog";
import { tabletWork } from "./tabletBusy";
import { toast, reason } from "./toast";

// a copy's name, xochitl.conf.20261217T165439Z.92184, as the time it was kept
const copyTime = (name) => {
  const m = /^xochitl\.conf\.(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})Z/.exec(name);
  return m ? new Date(Date.UTC(+m[1], m[2] - 1, +m[3], +m[4], +m[5], +m[6])).toLocaleString() : name;
};

// The tablet's settings (xochitl.conf): one changed at a time, or all put back from a copy kept before a change.
// Secrets (tokens, passwords, e-mail addresses) are never shown or changed.
export default function TabletConfig({ device, name, onClose, onDone }) {
  const [conf, setConf] = useState(null);
  const [error, setError] = useState(null);
  const [pick, setPick] = useState("");
  const [value, setValue] = useState("");
  const [copy, setCopy] = useState("");
  const [working, setWorking] = useState(false);

  const load = () => apiService.tabletConfig(device)
    .then((c) => { setConf(c); setCopy(c.copies[0] || ""); })
    .catch((e) => setError(reason(e)));
  useEffect(() => { load(); }, [device]); // eslint-disable-line react-hooks/exhaustive-deps

  const settings = (conf?.sections || []).flatMap((s) => s.settings.map((t) => ({ ...t, section: s.name, id: `${s.name}/${t.key}` })));
  const chosen = settings.find((s) => s.id === pick);
  const choose = (id) => { setPick(id); setValue(settings.find((s) => s.id === id)?.value ?? ""); };
  const changed = chosen && !chosen.hidden && value !== chosen.value;

  const run = (promise, done) => {
    setWorking(true);
    tabletWork(promise)
      .then((r) => { toast.success(r.mods === false ? `${done}; the mods did not load` : done); onDone(); return load(); })
      .catch((e) => toast.error(`Could not change the settings: ${reason(e)}`))
      .finally(() => setWorking(false));
  };
  const save = async () => {
    if (!changed) return;
    if (!await confirm({ title: `Set ${chosen.key}?`, text: `Restarts ${name}'s interface to read it. A copy of the settings is kept first.`, action: "Set and restart" })) return;
    run(apiService.setTabletConfig(device, chosen.section, chosen.key, value), `${chosen.key} set`);
  };
  const putBack = async () => {
    if (!copy) return;
    if (!await confirm({ title: "Put back these settings?", text: `Replaces all of ${name}'s settings with the copy from ${copyTime(copy)} and restarts its interface. The settings as they are now are kept as a copy first.`, action: "Put back and restart", danger: true })) return;
    run(apiService.restoreTabletConfig(device, copy), "Settings put back");
  };

  return (
    <Dialog title="Settings" onClose={onClose} onSubmit={save}
      footer={<><button type="button" className="btn" onClick={onClose}>Close</button>
        <button type="submit" className="btn primary" disabled={!changed || working}>Set</button></>}>
      {error && <p className="sheet-text">{error}</p>}
      {!conf && !error && <p className="sheet-text">Reading the tablet's settings…</p>}
      {conf && (
        <>
          <label className="field">
            <span>Setting</span>
            <select aria-label="Setting" value={pick} onChange={(e) => choose(e.target.value)} disabled={working}>
              <option value="">Choose a setting</option>
              {conf.sections.map((s) => (
                <optgroup key={s.name} label={s.name}>
                  {s.settings.map((t) => (
                    <option key={t.key} value={`${s.name}/${t.key}`} disabled={t.hidden}>{t.hidden ? `${t.key} (hidden)` : t.key}</option>
                  ))}
                </optgroup>
              ))}
            </select>
          </label>
          {chosen && (
            <label className="field">
              <span>Value</span>
              <input type="text" value={value} onChange={(e) => setValue(e.target.value)} maxLength={300} spellCheck="false" autoComplete="off" disabled={working} />
            </label>
          )}
          {conf.copies.length > 0 && (
            <label className="field">
              <span>Earlier settings</span>
              <span className="ig-inline-form">
                <select aria-label="Earlier settings" value={copy} onChange={(e) => setCopy(e.target.value)} disabled={working}>
                  {conf.copies.map((c) => <option key={c} value={c}>{copyTime(c)}</option>)}
                </select>
                <button type="button" className="btn" disabled={working} onClick={putBack}>Put back</button>
              </span>
            </label>
          )}
        </>
      )}
    </Dialog>
  );
}
