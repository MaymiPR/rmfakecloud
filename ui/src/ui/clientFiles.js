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
// held switch (GET /api/switch/<request>), sends documents to the vault (vaultAddress), and works on several selected
// documents, asking for one after the other.
// scripts/check_client_pins.sh checks the file's sha256 and that it reads every property config.qml holds.
export const RMOBSIDIAN = {
  ref: "7e2981fb9cc8286002ec7bd998ae78100d5fdea79406e75dd147849977f2cc43",
  sha256: "e1c9774bea71aa751358326edf520e18b5465a3f244544755395adf0d02dda27",
  file: "rmobsidian-3.29.qmd",
  software: "3.29.1",
  page: "https://github.com/MaymiPR/rMObsidian",
};
RMOBSIDIAN.url = `https://raw.githubusercontent.com/MaymiPR/rMObsidian/${RMOBSIDIAN.ref}/remarkable/${RMOBSIDIAN.file}`;

// The rMPaprika app: the release of MaymiPR/rMPaprika whose app speaks this server's /paprika/api.
export const RMPAPRIKA = {
  version: "1.0.0-rc.1",
};
RMPAPRIKA.file = `rmpaprika-${RMPAPRIKA.version}-remarkable.zip`;
RMPAPRIKA.page = `https://github.com/MaymiPR/rMPaprika/releases/tag/${RMPAPRIKA.version}`;
RMPAPRIKA.url = `https://github.com/MaymiPR/rMPaprika/releases/download/${RMPAPRIKA.version}/${RMPAPRIKA.file}`;

export const copy = (text) => navigator.clipboard.writeText(text)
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
