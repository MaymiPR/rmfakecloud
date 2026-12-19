import { useCallback, useState } from "react";
import { useHistory } from "react-router-dom";
import apiService from "../../services/api.service";
import Icon from "../../ui/Icon";
import { confirm } from "../../ui/Dialog";
import { toast } from "../../ui/toast";
import TabletBackups from "../../ui/TabletBackups";
import { useTabletBusy } from "../../ui/tabletBusy";
import { NavRow, StateRow } from "../../ui/integration";
import useWhileVisible from "../../ui/useWhileVisible";
import { BackLink, PageHead } from "../../ui/kit";
import PieceRow from "../../ui/PieceRow";
import { SLUG_OF, tabletPath } from "../../routes";
import { folderMarks, linkMark, nameOf, SECTIONS, status, tabletView } from "./shared";
import { LinkDialog } from "./AddTablet";
import NeedsYou from "./NeedsYou";
import WhatHappened from "./WhatHappened";
import UpdateEverything from "./UpdateEverything";
import { Backups } from "./Backups";
import { Manage } from "./Manage";
import { Software } from "./Software";
import { Cloud, Interface, Tools } from "./Tools";

// A device's own page: what it is, and its folders, each opening a page of its own; for an admin, the tablet link.
export default function TabletPage({ device, admin, link, section, onLinks, onChanged, onUnpaired }) {
  const history = useHistory();
  const [linking, setLinking] = useState(false);
  const busy = useTabletBusy();
  const name = nameOf(device);
  const state = status(device);
  const base = tabletPath(device.id);
  const go = (s) => { history.push(tabletPath(device.id, SLUG_OF[s] || s)); window.scrollTo(0, 0); };
  // Link again for a linked tablet: its own key, no password; the password form when that does not work
  const relink = () => {
    if (!link?.linked) return setLinking(true);
    toast.info("Linking again with this server's key");
    return apiService.relinkTablet(device.id)
      .then((info) => { toast.success(`Linked, software ${info.version}`); onLinks(); })
      .catch((e) => {
        if (e.reach === "changed") toast.error(e.message);
        else { toast.error(e.message); setLinking(true); }
      });
  };

  // the tablet is read as its page opens and every 15 seconds while it is in view, so what it shows is today's (a
  // switch changed on the tablet, the mods stopped); the server reads the tablet itself at most every 20 seconds, less
  // often while it does not answer, and never while an action holds it
  const linked = admin && !!link;
  const id = device.id;
  useWhileVisible(useCallback(() => { apiService.readTablet(id).catch(() => {}).finally(onLinks); }, [id, onLinks]), 15000, linked);
  const readNow = () => apiService.checkTablet(device.id).catch(() => {}).finally(onLinks);
  // another host key answered: only this deliberate step links the tablet from the start
  const forget = async () => {
    if (!await confirm({ title: `Forget ${name}?`, text: "Another device may be answering at its address. Forget it only if this tablet was reset or replaced; then link it again.", action: "Forget", danger: true })) return;
    apiService.unlinkTablet(device.id)
      .then(() => toast.success("Forgotten here. Link it again to use it"))
      .catch((e) => toast.error(e.message))
      .finally(onLinks);
  };

  const v = tabletView(link, state);
  const { sync, updates } = v;
  // the header: the link's state once linked, else whether it syncs; its button reads the tablet now, or links again
  let head = sync;
  let headAction = null;
  if (admin && link) {
    head = linkMark(link);
    headAction = link.reach === "relink"
      ? <button className="btn" disabled={busy} onClick={relink}>Link again</button>
      : link.reach === "changed"
      ? <button className="btn" disabled={busy} onClick={forget}>Forget this tablet</button>
      : <button className="btn small quiet icon" aria-label="Read the tablet now" title="Read the tablet now" disabled={busy} onClick={readNow}><Icon name="refresh" /></button>;
  }
  const marks = folderMarks(link, v, updates?.off);
  const shown = admin && link ? Object.keys(SECTIONS) : ["manage"];
  const open = shown.includes(section) || (section === "backups" && admin && link) ? section : null;

  // the sections that are tabs of their own (Software, Tools, Backups), besides the Overview
  const TABS = ["os", "tools", "backups"];
  const openName = open ? (SECTIONS[open] || { name: "Backups" }).name : "";

  const props = { device, admin, link, busy, name, state, onLinks, onChanged, onUnpaired };
  const pages = admin && link ? {
    cloud: <Cloud {...props} />,
    interface: <Interface {...props} />,
    os: <Software {...props} />,
    tools: <Tools {...props} />,
    backups: <Backups {...props} />,
  } : {};
  pages.manage = <Manage {...props} />;

  return (
    <div className="page ob">
      {/* no trail: under the tablet's tabs the tab says where you are; a folder that opens as a page of its own has a way
          back to the tablet and its name, and a device with no tabs a way back to the list. The header names the tablet. */}
      {admin && link && (!open || TABS.includes(open)) ? <h1 className="sr-only">{open ? `${name}: ${openName}` : name}</h1>
        : open ? <><BackLink to={base}>{name}</BackLink><PageHead title={openName} /></>
          : <><BackLink to="/settings/devices">Devices and apps</BackLink><h1 className="sr-only">{name}</h1></>}

      {!open && (
        <>
          <div className="ob-group tablet-page">
            <div className="ob-group-rows">
              <StateRow name={name} desc={link ? [device.product, link.version].filter(Boolean).join(", ") : state.title} tone={head[0]} word={head[1]}>
                {headAction}
              </StateRow>
              {admin && !link && (
                <StateRow name="Tablet link" desc="Lets this server set up and read the tablet." tone="unknown" word="Not linked">
                  <button className="btn primary" disabled={busy} onClick={() => setLinking(true)}>Link</button>
                </StateRow>
              )}
              {admin && !link?.current && <TabletBackups device={device.id} name={name} busy={busy} unlinked />}
              {admin && link && !link.current && (
                <PieceRow name="Link software" piece={link.pieces?.dispatcher || { state: "update", pinned: "" }} extra="Then everything below installs from here." busy={busy} onRun={relink} />
              )}
            </div>
          </div>
          <NeedsYou device={device} link={link} admin={admin} sync={state}
            onGo={(s) => (s === "mods" ? history.push(tabletPath(device.id, "mods")) : s ? go(s) : window.scrollTo(0, 0))} />
          <div className="ob-group tablet-page">
            <div className="ob-group-rows">
              {shown.map((s) => (
                <NavRow key={s} icon={SECTIONS[s].icon} name={SECTIONS[s].name} desc={s === "manage" && !(admin && link) ? "Rename, unpair" : SECTIONS[s].desc}
                  tone={marks[s]?.[0]} word={marks[s]?.[1] || ""} onOpen={() => go(s)} />
              ))}
            </div>
          </div>
          <WhatHappened device={device} />
          {admin && link && <UpdateEverything device={device} name={name} />}
        </>
      )}
      {open && <div className="tablet-page tablet-section" data-section={open}>{pages[open]}</div>}

      {linking && <LinkDialog device={device} onClose={() => setLinking(false)} onLinked={() => { setLinking(false); onLinks(); }} />}
    </div>
  );
}
