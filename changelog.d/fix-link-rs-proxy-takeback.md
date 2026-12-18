### Fixed

- **Pair** and **Re-apply** over rmfakecloud-proxy-rs: when its install fails midway, the cloud proxy's address
  before is put back by the same install, so the tablet keeps reaching the cloud it reached. The dispatcher is version
  67: link the tablet again to get it.
