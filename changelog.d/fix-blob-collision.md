### Fixed

- Two documents whose files are byte for byte the same (a copy, or an archive imported twice) each keep an index of
  their own, so the first no longer lists the copy's files. A stored blob is never replaced by other bytes under its
  name; such an upload is refused and logged.
