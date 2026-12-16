import { useCallback, useEffect, useState } from "react";
import Tip from "../ui/Tip";
import apiService from "../services/api.service";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate } from "../ui/time";

const When = ({ t }) => <td className="num tight"><Tip text={fullDate(t)}><span>{ago(t)}</span></Tip></td>;

// One line of plain language per event kind.
const describe = (e) => {
  const d = e.data || {};
  switch (e.kind) {
    case "doc.uploaded": return `Uploaded "${d.name}"`;
    case "doc.changed": return `Renamed or moved "${d.name}"`;
    case "doc.deleted": return "Deleted a document";
    case "doc.archived": return `Archived "${d.name}"`;
    case "doc.restored": return `Restored "${d.name}"`;
    case "doc.archive_deleted": return "Deleted an archived document";
    case "doc.shared": return `Shared "${d.name}" with ${d.to}`;
    case "doc.received": return `${d.from} shared "${d.name}" with you`;
    case "folder.created": return `Created folder "${d.name}"`;
    case "email.sent": return `Sent email "${d.subject}"`;
    case "email.failed": return `Email "${d.subject}" could not be sent`;
    case "device.paired": return `Paired ${d.description || d.device}`;
    case "device.unpaired": return "Unpaired a device";
    default: return e.kind;
  }
};

const tabs = [["history", "History"], ["emails", "Sent emails"], ["shares", "Shares"]];

export default function Activity() {
  const [tab, setTab] = useState("history");
  const [events, setEvents] = useState(null);
  const [emails, setEmails] = useState(null);
  const [shares, setShares] = useState(null);
  const load = useCallback(() => {
    const fail = (e) => toast.error(`Could not load the activity: ${reason(e)}`);
    apiService.listEvents().then(setEvents).catch(fail);
    apiService.listEmails().then(setEmails).catch(fail);
    apiService.listShares().then(setShares).catch(fail);
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);

  return (
    <div className="page">
      <div className="page-head"><div><h1>Activity</h1></div></div>
      <div className="tabs" role="tablist">
        {tabs.map(([id, label]) => (
          <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{label}</button>
        ))}
      </div>

      {tab === "history" && events && (events.length === 0
        ? <div className="empty"><strong>Nothing has happened yet</strong>Uploads, changes and syncs from your tablet are listed here.</div>
        : (
          <table className="ruled"><tbody>
            {events.map((e) => (<tr key={e.id}><td>{describe(e)}</td><When t={e.at} /></tr>))}
          </tbody></table>
        ))}

      {tab === "emails" && emails && (emails.length === 0
        ? <div className="empty"><strong>No emails sent yet</strong>Documents you send by email from the tablet are listed here.</div>
        : (
          <table className="ruled">
            <thead><tr><th>Subject</th><th>To</th><th className="hide-small">Attached</th><th>Result</th><th /></tr></thead>
            <tbody>
              {emails.map((m) => (
                <tr key={m.id}>
                  <td>{m.subject}</td>
                  <td>{m.to.join(", ")}</td>
                  <td className="hide-small">{m.attachments.join(", ")}</td>
                  <td className={m.ok ? "" : "danger-text"}>{m.ok ? "Sent" : `Not sent: ${m.error}`}</td>
                  <When t={m.at} />
                </tr>
              ))}
            </tbody>
          </table>
        ))}

      {tab === "shares" && shares && (shares.length === 0
        ? <div className="empty"><strong>Nothing shared yet</strong>To share a document, open its menu in My files and choose Share a copy.</div>
        : (
          <table className="ruled">
            <thead><tr><th>Document</th><th>From</th><th>To</th><th /></tr></thead>
            <tbody>
              {shares.map((s, i) => (<tr key={i}><td>{s.name}</td><td>{s.from}</td><td>{s.to}</td><When t={s.at} /></tr>))}
            </tbody>
          </table>
        ))}
    </div>
  );
}
