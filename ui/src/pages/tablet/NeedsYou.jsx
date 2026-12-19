// A tablet's Overview tab (docs/design/spec.html, Tablet): what needs you on this tablet, each with its fix, then four
// tiles that say how it is: Sync, Backup, Software and Mods. It reads only what the server already holds.
import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import apiService from "../../services/api.service";
import { needs as readNeeds, sitePath } from "../../services/tablet.api";
import { Group, Label, Row, Tile, Tiles } from "../../ui/kit";
import { ago } from "../../ui/time";

// a backup's name is its time: 20261217T180000Z.tar
const backupTime = (name) => {
  const m = /^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})Z/.exec(name || "");
  return m ? new Date(Date.UTC(+m[1], m[2] - 1, +m[3], +m[4], +m[5], +m[6])).toISOString() : "";
};

// a time at the start of a tile, as the start of a sentence: "Yesterday", "2 min ago"
const Ago = (t) => { const a = ago(t); return a ? a[0].toUpperCase() + a.slice(1) : ""; };

// Where a fix that changes the tablet is pressed: on the page that asks for it, never from here without its dialog.
const FIX_PLACE = { reapply: "cloud", relink: "", "repair-config": "cloud", backup: "backups" };

// What needs this tablet when the server has no Needs you route yet: the same items, from what the page has.
function fromLink(device, link) {
  const out = [];
  if (link?.softwareChanged) {
    out.push({ id: `software:${device}`, kind: "software", title: "Stopped syncing after its software update",
      why: `Its update to ${link.softwareChanged.to || link.version} removed the link to this server. Reconnect sets it up again.`,
      fix: { action: "reapply", label: "Reconnect" } });
  }
  return out;
}

// `own`: items the page adds, each { id, title, why, button }; `onRelink` presses Link again for the server's item.
export default function NeedsYou({ device, link, admin, sync, onGo, own = [], onRelink }) {
  const id = device.id;
  const [items, setItems] = useState(null);
  const [backups, setBackups] = useState(null);
  const [mods, setMods] = useState(null);

  const load = useCallback(() => {
    readNeeds()
      .then((all) => setItems((all || []).filter((n) => n.tabletId === id)))
      .catch(() => setItems(fromLink(id, link)));
  }, [id, link]);
  useEffect(() => {
    load();
    const changed = () => load();
    window.addEventListener("rmfakecloud:changed", changed);
    return () => window.removeEventListener("rmfakecloud:changed", changed);
  }, [load]);
  useEffect(() => {
    if (!admin || !link) return;
    apiService.tabletBackups(id).then(setBackups).catch(() => setBackups({ backups: [], job: null, failed: true }));
    apiService.mods().then((o) => setMods(o?.added ? (o.tablets || []).find((t) => t.device === id) || { none: true } : { off: true })).catch(() => setMods({ off: true }));
  }, [id, admin, link]);

  const fix = (n) => {
    const f = n.fix || {};
    if (f.action === "relink" && onRelink) return <button type="button" className="btn small" onClick={onRelink}>{f.label}</button>;
    if (f.href && sitePath(f.href)) return <Link className="btn small" to={f.href}>{f.label}</Link>;
    if (f.action && Object.hasOwn(FIX_PLACE, f.action)) return <button type="button" className="btn small" onClick={() => onGo(FIX_PLACE[f.action])}>{f.label}</button>;
    return null;
  };

  const newest = backups?.backups?.[0];
  const job = backups?.job;
  const backupTile = !backups ? { value: "Reading" }
    : job && !job.ended ? { mood: "busy", value: job.kind === "restore" ? "Putting back" : "Backing up", sub: job.stepName || "" }
      : job && job.ended === "failed" && job.kind === "backup" ? { mood: "bad", value: "Did not finish", sub: newest ? `The one before: ${ago(backupTime(newest.name))}` : "" }
        : newest ? { mood: "ok", value: Ago(backupTime(newest.name)), sub: `${backups.backups.length} kept on this server` }
          : { mood: "warn", value: "None yet", sub: "Back up before anything big." };
  const modsTile = !mods ? { value: "Reading" }
    : mods.off ? { value: "Not added", sub: "Add mods under Connections." }
      : mods.none ? { value: "Not read yet", sub: "Open Mods to read the tablet." }
        : mods.upgrades ? { mood: "warn", value: `${mods.upgrades} ${mods.upgrades === 1 ? "update" : "updates"}`, sub: "Waiting to install" }
          : { mood: "ok", value: "Up to date", sub: mods.readAt ? `Read ${ago(mods.readAt)}` : "" };

  return (
    <div className="tablet-overview">
      {(own.length > 0 || (items && items.length > 0)) && (
        <>
          <Label>Needs you</Label>
          <Group>
            {own.map((n) => <Row key={n.id} icon="alert" title={n.title} sub={n.why} keep data-need={n.id}>{n.button}</Row>)}
            {(items || []).filter((n) => !own.some((o) => o.id === n.kind)).map((n) => (
              <Row key={n.id} icon="alert" title={n.title} sub={n.why} keep>{fix(n)}</Row>
            ))}
          </Group>
        </>
      )}
      {admin && link && (
        <Tiles>
          <Tile name="Sync" icon="sync" mood={link.softwareChanged ? "bad" : sync.mood === "ok" ? "ok" : undefined} value={sync.title} sub={link.softwareChanged ? "Reconnect to sync again." : ""} />
          <Tile name="Backup" icon="disk" mood={backupTile.mood} value={backupTile.value} sub={backupTile.sub}>
            <button type="button" className="btn small quiet" onClick={() => onGo("backups")}>Backups</button>
          </Tile>
          <Tile name="Software" icon="tablet" mood={link.tested === false ? "warn" : "ok"} value={link.version || "Not read yet"}
            sub={link.tested === false ? "Not tested with this server" : "Tested with this server"}>
            <button type="button" className="btn small quiet" onClick={() => onGo("os")}>Software</button>
          </Tile>
          <Tile name="Mods" icon="box" mood={modsTile.mood} value={modsTile.value} sub={modsTile.sub}>
            <button type="button" className="btn small quiet" onClick={() => onGo("mods")}>Mods</button>
          </Tile>
        </Tiles>
      )}
    </div>
  );
}
