### Improved

- **Server:** HTTP/2 connections are pinged every 60 seconds and closed when no answer comes within 20, take 128
  requests at once and at most 64 KB of headers; `RM_MAX_CONNECTIONS` (1024 by default) caps the connections open at
  once. A request's body, a download and a live update still have no time limit.
- **Web ui:** a forwarded host counts toward a change from the server's own page only when the request comes from
  a trusted proxy (`RM_TRUST_PROXY`, `RM_TRUSTED_PROXIES`).
