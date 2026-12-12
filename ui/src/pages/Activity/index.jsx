import { useCallback, useEffect, useState } from "react";
import { Button, Container, Tab, Table, Tabs } from "react-bootstrap";
import moment from "moment";
import { toast } from "react-toastify";
import apiservice from "../../services/api.service";
import { useLiveReload } from "../../components/LiveEvents";

const when = (t) => (t ? <span title={t}>{moment(t).fromNow()}</span> : "before tracking started");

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

export default function Activity() {
  const [events, setEvents] = useState([]);
  const [emails, setEmails] = useState([]);
  const [shares, setShares] = useState([]);
  const [devices, setDevices] = useState([]);
  const load = useCallback(() => {
    const fail = (e) => toast.error(String(e));
    apiservice.listEvents().then(setEvents).catch(fail);
    apiservice.listEmails().then(setEmails).catch(fail);
    apiservice.listShares().then(setShares).catch(fail);
    apiservice.listDevices().then(setDevices).catch(fail);
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);

  const unpair = async (d) => {
    if (!window.confirm(`Unpair ${d.description || d.id}? It has to be paired again with a new code.`)) return;
    try {
      await apiservice.removeDevice(d.id);
    } catch (e) {
      toast.error(`Could not unpair: ${e.message || e}`);
    }
    load();
  };

  return (
    <Container style={{ paddingTop: 25, height: "100%", overflow: "auto" }}>
      <Tabs defaultActiveKey="activity" className="mb-3">
        <Tab eventKey="activity" title="Activity">
          {events.length === 0 && <p>Nothing has happened yet.</p>}
          <Table size="sm"><tbody>
            {events.map((e) => (<tr key={e.id}><td style={{ width: "12em" }}>{when(e.at)}</td><td>{describe(e)}</td></tr>))}
          </tbody></Table>
        </Tab>
        <Tab eventKey="emails" title="Sent emails">
          {emails.length === 0 && <p>No emails were sent from your tablet yet.</p>}
          {emails.length > 0 && (
            <Table size="sm">
              <thead><tr><th>When</th><th>To</th><th>Subject</th><th>Attachments</th><th>Result</th></tr></thead>
              <tbody>
                {emails.map((m) => (
                  <tr key={m.id}>
                    <td>{when(m.at)}</td><td>{m.to.join(", ")}</td><td>{m.subject}</td><td>{m.attachments.join(", ")}</td>
                    <td className={m.ok ? "" : "text-danger"}>{m.ok ? "sent" : `failed: ${m.error}`}</td>
                  </tr>
                ))}
              </tbody>
            </Table>
          )}
        </Tab>
        <Tab eventKey="shares" title="Shares">
          {shares.length === 0 && <p>Nothing shared yet. Select a document in Documents and press Share.</p>}
          {shares.length > 0 && (
            <Table size="sm">
              <thead><tr><th>When</th><th>Document</th><th>From</th><th>To</th></tr></thead>
              <tbody>
                {shares.map((s, i) => (<tr key={i}><td>{when(s.at)}</td><td>{s.name}</td><td>{s.from}</td><td>{s.to}</td></tr>))}
              </tbody>
            </Table>
          )}
        </Tab>
        <Tab eventKey="devices" title="Devices">
          {devices.length === 0 && <p>No paired devices seen yet.</p>}
          {devices.length > 0 && (
            <Table size="sm">
              <thead><tr><th>Device</th><th>Id</th><th>Paired</th><th>Last seen</th><th></th></tr></thead>
              <tbody>
                {devices.map((d) => (
                  <tr key={d.id}>
                    <td>{d.description}</td><td><code>{d.id}</code></td><td>{when(d.pairedAt)}</td><td>{when(d.lastSeen)}</td>
                    <td style={{ textAlign: "right" }}><Button size="sm" variant="outline-danger" onClick={() => unpair(d)}>Unpair</Button></td>
                  </tr>
                ))}
              </tbody>
            </Table>
          )}
        </Tab>
      </Tabs>
    </Container>
  );
}
