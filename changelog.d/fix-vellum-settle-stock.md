### Fixed

- Package manager: installing a mod while the tablet's interface runs without mods (for example right after xovi's
  extensions were removed) is no longer taken back. The interface keeps running, and the mods load at its next
  start. This needs the tablet's link updated (dispatcher 73).
- Package manager: an install, removal or upgrade the tablet took back says why (for example "the tablet's interface
  did not keep running with it") instead of only Vellum's exit code.
