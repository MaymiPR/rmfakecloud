import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import { confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate, size } from "../ui/time";
import { Button, Empty, Group, Loading, Row } from "../ui/kit";

// Archived documents live on the server only: they are off the tablet until restored. Each is a document's row, as in
// My files (docs/design/screens-more.js, archive): its tile, its name, when it was archived and its size, with Restore
// and Delete forever on the row. The rows carry My files' class, so the end-to-end helpers find either.
export default function Archive() {
  const [items, setItems] = useState(null);
  const load = useCallback(() => {
    apiService.listArchive().then(setItems).catch((e) => toast.error(`Could not load the archive: ${reason(e)}`));
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);

  const restore = (item) => apiService.restoreDocument(item.id)
    .catch((e) => toast.error(`Could not restore "${item.name}": ${reason(e)}`))
    .finally(load);
  const remove = async (item) => {
    if (!await confirm({ title: `Delete "${item.name}" forever?`, text: "This can not be undone.", action: "Delete forever", danger: true })) return;
    apiService.deleteArchived(item.id)
      .then(() => toast.success(`Deleted "${item.name}"`))
      .catch((e) => toast.error(`Could not delete "${item.name}": ${reason(e)}`))
      .finally(load);
  };

  return (
    <div className="page docs-b">
      <h1 className="sr-only">Archive</h1>
      <p className="docs-lead">Documents kept on this server, off your tablet. Restore puts one back.</p>
      {!items && <Loading rows={3} label="Loading the archive" />}
      {items && items.length === 0 && (
        <Group><Empty icon="archive" title="Nothing is archived">To archive a document, open its menu in My files and choose Archive.</Empty></Group>
      )}
      {items && items.length > 0 && (
        <Group>
          {items.map((i) => (
            <Row key={i.id} className="doc-row" keep thumb="paper" icon={i.type === "notebook" ? "notebook" : "doc"} title={i.name}
              sub={<><span title={fullDate(i.archivedAt)}>Archived {ago(i.archivedAt)}</span>{i.size ? ` · ${size(i.size)}` : ""}</>}>
              <Button small onClick={() => restore(i)}>Restore</Button>
              <Button small variant="danger" onClick={() => remove(i)}>Delete forever</Button>
            </Row>
          ))}
        </Group>
      )}
    </div>
  );
}
