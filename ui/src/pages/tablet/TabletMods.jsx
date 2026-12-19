// A tablet's Mods tab: the tablet's head and tabs over the mod list for it.
import { useParams } from "react-router-dom";
import TabletFrame from "../../ui/TabletSwitcher";
import { useAuthState } from "../../common/useAuthContext";
import Mods from "./Mods";

export default function TabletMods() {
  const { deviceId } = useParams();
  const { state: { user } } = useAuthState();
  // the readiness of a tablet is for an admin, who alone can change it
  const admin = !!user && !!user.Roles && user.Roles[0] === "Admin";
  return <><TabletFrame device={deviceId} section="mods" hint={admin} /><Mods /></>;
}
