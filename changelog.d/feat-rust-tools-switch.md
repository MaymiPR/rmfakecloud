### Improved

- **The cloud proxy and triple-tap:** the tablet link installs the owner's Rust tools in place of the Go proxy and
  the shell triple-tap: rmfakecloud-proxy-rs and xovi-tripletap-rs 1.0.0, downloaded from their releases and checked
  against pinned sums, each running its own install, repair and uninstall. A tablet with the originals is upgraded in
  place, and a newer Rust tool is never taken back. Triple-tap gets a Remove (dispatcher 59).
