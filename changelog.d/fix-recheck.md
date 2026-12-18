### Fixed

- A device's root that would take away nearly every document is compared with the roots of the last day (and at
  least the last 20), so a library emptied in steps, or moved to the trash and emptied, waits for the owner too.
- The tablet's report of a search page it could not take needs its token and is at most 64 KB.
- An FTP session connects to the address its check found.
- An IPv6 address that carries an IPv4 address (IPv4-compatible, NAT64, 6to4) is judged by that IPv4 address when
  an integration connects.
- `pages::decode_image` decodes an image from outside within limits.
