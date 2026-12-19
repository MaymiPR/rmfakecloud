// A tablet's Mods tab: the tablet's head and tabs over the mod list for it.
import { useParams } from "react-router-dom";
import TabletFrame from "../../ui/TabletSwitcher";
import Mods from "../Mods";

export default function TabletMods() {
  const { deviceId } = useParams();
  return <><TabletFrame device={deviceId} section="mods" /><Mods /></>;
}
