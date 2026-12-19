import TabletBackups from "../../ui/TabletBackups";
import { Group } from "../../ui/integration";

// The Backups tab: the tablet's backups kept on this server.
export function Backups({ device, link, busy, name }) {
  return (
      <Group>
        {link.current ? <TabletBackups device={device.id} name={name} busy={busy} canRestore={link.tested !== false} />
          : <TabletBackups device={device.id} name={name} busy={busy} unlinked />}
      </Group>
  );
}
