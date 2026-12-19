import { useCallback, useEffect, useState } from "react";
import apiService from "../../services/api.service";
import { confirm } from "../../ui/Dialog";
import { toast, reason } from "../../ui/toast";
import { useLiveReload } from "../../ui/live";
import { Button, Notice } from "../../ui/kit";

// A device sent a library that would take away nearly every document. The server holds it back until the owner says
// which one counts: nothing changes before that, and the devices keep the library as it was.
export default function HeldLibrary({ onChanged }) {
  const [held, setHeld] = useState(null);
  const load = useCallback(() => {
    apiService.heldLibrary().then((r) => setHeld(r.held)).catch(() => {});
  }, []);
  useEffect(load, [load]);
  useLiveReload(load);
  if (!held) return null;
  const docs = (n) => `${n} ${n === 1 ? "document" : "documents"}`;
  const done = (said) => () => { toast.success(said); load(); onChanged(); };
  const take = async () => {
    if (!await confirm({
      title: "Take the smaller library?",
      text: `The library goes from ${docs(held.before)} to ${held.after}, here and on every device. The others are gone.`,
      action: "Take it",
      danger: true,
    })) return;
    apiService.takeHeldLibrary().then(done("Took the library the device sent")).catch((e) => toast.error(reason(e)));
  };
  const keep = () => apiService.keepHeldLibrary().then(done("Kept the library")).catch((e) => toast.error(reason(e)));
  return (
    <div className="held-library" role="alert">
      <Notice kind="warn" action={<span className="held-acts"><Button small onClick={take}>Take</Button><Button small variant="primary" onClick={keep}>Keep</Button></span>}>
        A device sent a library with {held.after} of {docs(held.before)}. Take it, or keep the library?
      </Notice>
    </div>
  );
}
