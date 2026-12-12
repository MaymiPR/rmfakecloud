import { useEffect } from "react";
import { toast } from "react-toastify";
import constants from "../common/constants";
import { useAuthState } from "../common/useAuthContext";

// What to tell the user for each kind of event. Kinds not listed only refresh the open page.
const messages = {
  "doc.received": (d) => `${d.from} shared "${d.name}" with you`,
  "doc.shared": (d) => `Shared "${d.name}" with ${d.to}`,
  "doc.archived": (d) => `Archived "${d.name}"`,
  "doc.restored": (d) => `Restored "${d.name}"`,
  "email.sent": (d) => `Email sent: ${d.subject}`,
  "email.failed": (d) => `Email could not be sent: ${d.subject}`,
  "device.paired": (d) => `Device paired: ${d.description || d.device}`,
  "device.unpaired": () => "A device was unpaired",
};

export const CHANGED_EVENT = "rmfakecloud:changed";

// Keeps one server-sent-events connection open while signed in. Every event is re-dispatched on
// `window` so pages can reload their data; the notable ones are also shown as a toast.
export default function LiveEvents() {
  const { state: { user } } = useAuthState();
  useEffect(() => {
    if (!user || typeof EventSource === "undefined") return;
    const source = new EventSource(`${constants.ROOT_URL}/events/stream`);
    source.onmessage = (m) => {
      let ev;
      try { ev = JSON.parse(m.data); } catch (e) { return; }
      window.dispatchEvent(new CustomEvent(CHANGED_EVENT, { detail: ev }));
      const text = messages[ev.kind];
      if (text) {
        (ev.kind === "email.failed" ? toast.error : toast.info)(text(ev.data || {}));
      }
    };
    return () => source.close();
  }, [user]);
  return null;
}

// Runs `reload` whenever something changed on the server.
export function useLiveReload(reload) {
  useEffect(() => {
    const h = () => reload();
    window.addEventListener(CHANGED_EVENT, h);
    return () => window.removeEventListener(CHANGED_EVENT, h);
  }, [reload]);
}
