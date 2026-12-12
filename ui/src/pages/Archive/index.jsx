import { useCallback, useEffect, useState } from "react";
import { Button, Container, Table } from "react-bootstrap";
import moment from "moment";
import { toast } from "react-toastify";
import apiservice from "../../services/api.service";
import { useLiveReload } from "../../components/LiveEvents";

// Archived documents live on the server only: they are off the tablet until restored.
export default function Archive() {
  const [items, setItems] = useState(null);
  const load = useCallback(() => {
    apiservice.listArchive().then(setItems).catch((e) => toast.error(String(e)));
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);

  const restore = async (item) => {
    try {
      await apiservice.restoreDocument(item.id);
      toast.success(`Restored ${item.name}`);
    } catch (e) {
      toast.error(`Could not restore ${item.name}: ${e.message || e}`);
    }
    load();
  };
  const remove = async (item) => {
    if (!window.confirm(`Delete "${item.name}" for good? This can not be undone.`)) return;
    try {
      await apiservice.deleteArchived(item.id);
    } catch (e) {
      toast.error(`Could not delete ${item.name}: ${e.message || e}`);
    }
    load();
  };

  return (
    <Container style={{ paddingTop: 25, height: "100%", overflow: "auto" }}>
      <h4>Archive</h4>
      <p className="text-muted">
        Archived documents are kept on the server and removed from your tablet. Restore one to get it back on the tablet.
      </p>
      {items && items.length === 0 && <p>Nothing archived. Select documents in Documents and press Archive.</p>}
      {items && items.length > 0 && (
        <Table hover size="sm">
          <thead>
            <tr><th>Name</th><th>Type</th><th>Archived</th><th></th></tr>
          </thead>
          <tbody>
            {items.map((i) => (
              <tr key={i.id}>
                <td>{i.name}</td>
                <td>{i.type}</td>
                <td title={i.archivedAt}>{moment(i.archivedAt).fromNow()}</td>
                <td style={{ textAlign: "right" }}>
                  <Button size="sm" onClick={() => restore(i)}>Restore</Button>{" "}
                  <Button size="sm" variant="outline-danger" onClick={() => remove(i)}>Delete</Button>
                </td>
              </tr>
            ))}
          </tbody>
        </Table>
      )}
    </Container>
  );
}
