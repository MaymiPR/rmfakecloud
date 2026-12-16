import { useCallback, useEffect, useState } from "react";
import apiService from "../services/api.service";
import Tip from "../ui/Tip";
import Icon from "../ui/Icon";
import { confirm } from "../ui/Dialog";
import { toast, reason } from "../ui/toast";
import { useLiveReload } from "../ui/live";
import { ago, fullDate } from "../ui/time";

// Archived documents live on the server only: they are off the tablet until restored.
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
    <div className="page">
      <div className="page-head">
        <div>
          <h1>Archive</h1>
          <p>Documents kept on this server, off your tablet. Restore puts one back.</p>
        </div>
      </div>
      {items && items.length === 0 && (
        <div className="empty">
          <strong>Nothing is archived</strong>
          To archive a document, open its menu in My files and choose Archive.
        </div>
      )}
      {items && items.length > 0 && (
        <table className="ruled">
          <thead><tr><th>Name</th><th className="hide-small">Archived</th><th /></tr></thead>
          <tbody>
            {items.map((i) => (
              <tr key={i.id}>
                <td><span className="name-cell"><Icon name={i.type === "notebook" ? "notebook" : "doc"} /><span>{i.name}</span></span></td>
                <td className="num hide-small"><Tip text={fullDate(i.archivedAt)}><span>{ago(i.archivedAt)}</span></Tip></td>
                <td className="row-actions">
                  <button className="btn small" onClick={() => restore(i)}>Restore</button>
                  <button className="btn small danger" onClick={() => remove(i)}>Delete forever</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
