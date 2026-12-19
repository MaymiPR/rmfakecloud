import { useEffect, useState } from "react";
import { toast } from "./toast";

// What an integration puts on the reMarkable, and where it comes from. The files of the user's own projects are
// fetched from their repositories at the version named here; nothing of them is kept in this repository.
//
// How the version is decided: each pin names the commit or the release of the client that speaks the requests this
// server answers. A change to those requests changes the pin in the same pull request, so a server never offers a
// client it does not understand.

// rMObsidian's menu entry for the reMarkable's software 3.29: the commit of MaymiPR/rMObsidian whose entry names the
// target of a switch ("notebook" or "pdf"), reads the answers "already switched" and "paused", asks what became of a
// held switch (GET /api/switch/<request>), sends documents to the vault (vaultAddress), works on several selected
// documents, asking for one after the other, and leaves Archive to server to this server's Home cloud patch, which it
// needs.
// scripts/check_client_pins.sh checks the file's sha256 and that it reads every property config.qml holds.
export const RMOBSIDIAN = {
  ref: "25641b3d4245e612fd40eea2d378e8ae947efcc90e26c1aef598de460441bede",
  sha256: "9b377eab6e900cc59e131988397dd0858e0bb3088394e82642f8df0bf6a31733",
  file: "rmobsidian-3.29.qmd",
  software: "3.29.1",
  page: "https://github.com/MaymiPR/rMObsidian",
};
RMOBSIDIAN.url = `https://raw.githubusercontent.com/MaymiPR/rMObsidian/${RMOBSIDIAN.ref}/remarkable/${RMOBSIDIAN.file}`;

// The rMPaprika app: the release of MaymiPR/rMPaprika whose app speaks this server's /paprika/api.
export const RMPAPRIKA = {
  version: "1.0.0-rc.1",
  // the release's tag: the bare version for 1.0.0-rc.1, with a leading v after it; the files are named by the version
  tag: "1.0.0-rc.1",
};
RMPAPRIKA.file = `rmpaprika-${RMPAPRIKA.version}-remarkable.zip`;
RMPAPRIKA.page = `https://github.com/MaymiPR/rMPaprika/releases/tag/${RMPAPRIKA.tag}`;
RMPAPRIKA.url = `https://github.com/MaymiPR/rMPaprika/releases/download/${RMPAPRIKA.tag}/${RMPAPRIKA.file}`;

// Puts text on the clipboard. The browser's clipboard API exists only over https and on localhost, so over plain
// http at the server's address the text is copied the older way, from a hidden text field.
export function writeClipboard(text) {
  if (navigator.clipboard?.writeText) return navigator.clipboard.writeText(text);
  return new Promise((resolve, reject) => {
    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.style.cssText = "position:fixed;top:0;left:0;opacity:0";
    document.body.appendChild(field);
    field.focus();
    field.select();
    const ok = document.execCommand("copy");
    field.remove();
    if (ok) resolve(); else reject(new Error("copy refused"));
  });
}

export const copy = (text) => writeClipboard(text)
  .then(() => toast.success("Copied"))
  .catch(() => toast.error("The browser did not allow copying. Select the text and copy it instead."));

// Saves text as a file in the browser's downloads.
export function download(name, text) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

// Several files, one after the other: a browser may hold back downloads started at the same moment.
export function downloadAll(files) {
  Object.entries(files).forEach(([name, text], i) => setTimeout(() => download(name, text), 400 * i));
}

// The reMarkable's address for the commands, remembered in this browser and shared by every integration's page.
export function useTablet() {
  const [tablet, setTablet] = useState(() => { try { return localStorage.getItem("ob-tablet") || "10.11.99.1"; } catch { return "10.11.99.1"; } });
  useEffect(() => { try { localStorage.setItem("ob-tablet", tablet); } catch { /* the address is only a convenience */ } }, [tablet]);
  return [tablet, setTablet, `root@${tablet.trim() || "10.11.99.1"}`];
}
