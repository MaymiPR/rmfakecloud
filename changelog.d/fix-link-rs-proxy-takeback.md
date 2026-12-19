### Fixed

- **Pair** and **Re-apply** over rmfakecloud-proxy-rs: when its install fails midway, the cloud proxy's address
  before is put back by the same install, so the tablet keeps reaching the cloud it reached. The dispatcher is version
  70: link the tablet again to get it.
- A short Tailscale name is taken only when Tailscale's resolver names the address it resolves to, or this server is
  on the tailnet; a full `.ts.net` name as before.

### Improved

- `deploy/env.example` sets `RM_HOME_NETWORKS` to a placeholder to change: in a container the server cannot see its
  own network, so without it any private address is taken as home.
